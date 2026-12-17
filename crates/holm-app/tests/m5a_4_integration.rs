//! M5a-4 integration & unit tests covering:
//! - `SettingsWindow` Hub (`Classic` & `Instrument`, 232px sidebar, badges, `Apply`/`Reset`, modals, `trim_memory` + `GifPlayer::release_decoded`)
//! - `"jelly"` secret reveal + `JellyController` (`Spring::Jelly`, `tanh` skew & squash bounds)
//! - All 6 `SettingsGroups` + capability gating (`media_keys`, `location`) + `MutePopOuts` sync + `StartPageSwitches` + `Autostart`
//! - `StartPage` (`HomeLayout` reorder/hide/swap/tools/reset + 236px live notch preview)
//! - `DesignPage` (24 built-in + JSON import, `Classic` & `Instrument`, accent dot + `#RRGGBB` + AI prompt + restart banner)
//! - `UpdatesPage` state machine + `NetworkPage` (`SpeedTest` + `NetworkInfo` click-to-copy) + Social/Account hook routing
//! - `ColorPickerWindow` (capture, loupe `110x110`, 1px/10px arrow nudge, pick -> clipboard & peek, cancel, DesignPage callback)
//! - `StreamViewerWindow` (bounded JPEG pre-alloc guard, single-in-flight `AtomicBool`, `F11`/double-click/`Esc`)
//! - `StreamBadge` (`notch_bottom + 6px` / `40` DIPs positioning, `hide_from_capture`, `Stop` button)
//! - `NotchCommand` alias routing + collapse + live sync
//! - `CpuRenderer` offscreen PNG renders of all 4 M5a-4 surfaces (`HubWindow`, `ColorPickerOverlay`, `StreamViewer`, `StreamBadge`)

use std::collections::HashMap;
use std::future::ready;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, Once};
use std::time::Duration;

use holm_app::assets::{release_island, version_label};
use holm_app::host::headless::HeadlessHostDriver;
use holm_app::host::{
    DragOutcome, FilePickerOptions, HostBackendKind, HostClipboard, HostError, HostEvent,
    HostEventLoop, HostEventLoopDriver, HostSession, HostWaker, HostWindow, HostWindowSpec,
    MenuItemSpec, ScreenMonitorInfo,
};
use holm_app::state::{AccountHooks, SharingHooks, StreamHooks};
use holm_app::windows::notch::notify_center::NotifyAction;
use holm_app::windows::overlays::{
    DEFAULT_MAX_STREAM_PIXELS, MAX_STREAM_SIDE, compute_badge_position, decode_bounded_jpeg,
    format_viewers_text,
};
use holm_app::windows::settings::jelly::JellyController;
use holm_app::windows::settings::switches::{
    SettingKey, build_settings_groups_with_caps, build_start_page_switches,
};
use holm_app::windows::settings::updates_page::UpdatesPageController;
use holm_app::windows::settings::{DialogKind, normalize_hub_page};
use holm_app::windows::{AppUiDispatcher, WindowRegistry};
use holm_core::design::Designs;
use holm_core::layout::HomeLayout;
use holm_core::settings::AppSettings;
use holm_core::spring::Spring;
use holm_core::tools::color_pick::{Area, ColorPick};
use holm_core::updates::pe_check::VersionTuple;
use holm_core::updates::update_service::UpdateRelease;
use holm_gif::GifDecoder;
use holm_platform::{
    ApproximateLocation, AutostartPlatform, BoxFuture, ClipPrivacy, LocationPlatform,
    MediaKey, MediaKeysPlatform, NativeWindow, NotchWindowPlatform, PlatformServices,
    ScreenGrabber, ScreenImage, ScreenPlatform, ShellPlatform, UiDispatcher,
};
use holm_ui::display_list::Brush;
use holm_ui::{
    Color32, CursorKind, GifPlayer, HubTheme, KeyCode, Look, Modifiers, NodeId, NodeKind,
    PointerButton, RenderBackend, Scene, SurfaceRole, UiEngine,
};
use image::{ImageBuffer, Rgb};
use tempfile::TempDir;

// ---------------------------------------------------------------------------
// Test Isolation Guards, Spy Host Driver & Mock Platforms / Hooks
// ---------------------------------------------------------------------------

static INIT_READ_ONLY: Once = Once::new();
static SPRING_TEST_LOCK: Mutex<()> = Mutex::new(());

struct ReadOnlySettingsGuard;

impl ReadOnlySettingsGuard {
    fn new() -> Self {
        INIT_READ_ONLY.call_once(|| {
            AppSettings::set_read_only(true);
        });
        Self
    }
}

#[derive(Default)]
struct SpyHostLog {
    cursors: HashMap<SurfaceRole, CursorKind>,
    fullscreens: HashMap<SurfaceRole, bool>,
    positions: HashMap<SurfaceRole, (i32, i32)>,
    position_set_counts: HashMap<SurfaceRole, usize>,
    sizes: HashMap<SurfaceRole, (u32, u32)>,
}

struct TrackedWindow {
    role: SurfaceRole,
    native: NativeWindow,
    title: String,
    pos: (i32, i32),
    size: (u32, u32),
    scale: f64,
    visible: bool,
    fullscreen: bool,
    cursor: CursorKind,
    allow_drop: bool,
    closed: bool,
    log: Arc<Mutex<SpyHostLog>>,
}

impl HostWindow for TrackedWindow {
    fn role(&self) -> SurfaceRole {
        self.role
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
        self.title = title.to_string();
    }
    fn set_position(&mut self, x: i32, y: i32) {
        self.pos = (x, y);
        let mut l = self.log.lock().unwrap();
        l.positions.insert(self.role, (x, y));
        *l.position_set_counts.entry(self.role).or_insert(0) += 1;
    }
    fn set_size(&mut self, width: u32, height: u32) {
        self.size = (width.max(1), height.max(1));
        self.log.lock().unwrap().sizes.insert(self.role, self.size);
    }
    fn set_visible(&mut self, visible: bool) {
        self.visible = visible;
    }
    fn set_fullscreen(&mut self, fullscreen: bool) {
        self.fullscreen = fullscreen;
        self.log
            .lock()
            .unwrap()
            .fullscreens
            .insert(self.role, fullscreen);
    }
    fn activate(&mut self) {}
    fn begin_move_drag(&mut self) {}
    fn set_cursor(&mut self, cursor: CursorKind) {
        self.cursor = cursor;
        self.log.lock().unwrap().cursors.insert(self.role, cursor);
    }
    fn set_allow_drop(&mut self, allow: bool) {
        self.allow_drop = allow;
    }
    fn start_file_drag(&mut self, _: &[PathBuf]) -> DragOutcome {
        DragOutcome::None
    }
    fn request_redraw(&mut self) {}
    fn close(&mut self) {
        self.closed = true;
    }
}

struct TrackedHostDriver {
    inner: HeadlessHostDriver,
    session_wrap: TrackedSessionWrap,
}

struct TrackedSessionWrap {
    waker: HostWaker,
    monitors: Vec<ScreenMonitorInfo>,
    windows: HashMap<SurfaceRole, TrackedWindow>,
    clip: Arc<HeadlessClipWrap>,
    log: Arc<Mutex<SpyHostLog>>,
    quit: bool,
}

#[derive(Default)]
struct HeadlessClipWrap {
    text: Mutex<Option<String>>,
}

impl HostClipboard for HeadlessClipWrap {
    fn read_text(&self) -> Option<String> {
        self.text.lock().unwrap().clone()
    }
    fn set_text(&self, text: &str) -> bool {
        *self.text.lock().unwrap() = Some(text.to_string());
        true
    }
    fn clear(&self) -> bool {
        *self.text.lock().unwrap() = None;
        true
    }
    fn read_privacy(&self) -> ClipPrivacy {
        ClipPrivacy::Keep
    }
    fn read_image_bgra(&self) -> Option<ScreenImage> {
        None
    }
    fn set_image_bgra(&self, _: &ScreenImage) -> bool {
        false
    }
}

impl HostSession for TrackedSessionWrap {
    fn waker(&self) -> HostWaker {
        self.waker.clone()
    }
    fn monitors(&self) -> Vec<ScreenMonitorInfo> {
        self.monitors.clone()
    }
    fn create_window(&mut self, spec: HostWindowSpec) -> Result<NativeWindow, HostError> {
        let role = spec.role;
        let pos = spec.position.unwrap_or((0, 0));
        let size = (spec.width.max(1), spec.height.max(1));
        {
            let mut l = self.log.lock().unwrap();
            l.sizes.insert(role, size);
            l.positions.insert(role, pos);
            l.fullscreens.insert(role, spec.fullscreen);
            l.cursors.insert(role, CursorKind::Default);
        }
        let win_scale = self.monitors.first().map(|m| m.scale).unwrap_or(1.0);
        self.windows.insert(
            role,
            TrackedWindow {
                role,
                native: NativeWindow::Headless,
                title: spec.title,
                pos,
                size,
                scale: win_scale,
                visible: true,
                fullscreen: spec.fullscreen,
                cursor: CursorKind::Default,
                allow_drop: spec.allow_drop,
                closed: false,
                log: Arc::clone(&self.log),
            },
        );
        Ok(NativeWindow::Headless)
    }
    fn window(&self, role: SurfaceRole) -> Option<&dyn HostWindow> {
        self.windows.get(&role).map(|w| w as &dyn HostWindow)
    }
    fn window_mut(&mut self, role: SurfaceRole) -> Option<&mut dyn HostWindow> {
        self.windows.get_mut(&role).map(|w| w as &mut dyn HostWindow)
    }
    fn clipboard(&self) -> &dyn HostClipboard {
        &*self.clip
    }
    fn show_context_menu(&mut self, _: SurfaceRole, _: f64, _: f64, _: &[MenuItemSpec]) -> bool {
        false
    }
    fn close_window(&mut self, role: SurfaceRole) {
        if let Some(w) = self.windows.get_mut(&role) {
            w.close();
        }
    }
    fn open_files(&mut self, _: Option<SurfaceRole>, _: &FilePickerOptions, _: u64) {
        // No picker here: a test that picks files sends `HostEvent::FilesPicked` itself.
    }
    fn quit(&mut self) {
        self.quit = true;
    }
}

impl HostEventLoopDriver for TrackedHostDriver {
    fn backend_kind(&self) -> HostBackendKind {
        HostBackendKind::Headless
    }
    fn session(&self) -> &dyn HostSession {
        &self.session_wrap
    }
    fn session_mut(&mut self) -> &mut dyn HostSession {
        &mut self.session_wrap
    }
    fn waker(&self) -> HostWaker {
        self.inner.waker()
    }
    fn wait_and_drain(&mut self, timeout: Option<Duration>, out: &mut Vec<HostEvent>) {
        self.inner.wait_and_drain(timeout, out);
    }
    fn should_quit(&self) -> bool {
        self.session_wrap.quit
    }
}

type TrackedEnv = (
    HostEventLoop,
    WindowRegistry,
    Arc<Mutex<SpyHostLog>>,
    Arc<Mutex<Vec<PathBuf>>>,
);

fn make_tracked_env(settings: AppSettings, platform: PlatformServices) -> TrackedEnv {
    make_tracked_env_with_scale(settings, platform, 1.0)
}

fn make_tracked_env_with_scale(
    settings: AppSettings,
    platform: PlatformServices,
    scale: f64,
) -> TrackedEnv {
    let base = HeadlessHostDriver::new();
    let waker = base.waker();
    let mut monitors = base.session().monitors();
    for mon in &mut monitors {
        mon.scale = scale;
    }
    let log = Arc::new(Mutex::new(SpyHostLog::default()));
    let picked = Arc::new(Mutex::new(Vec::new()));
    let driver = TrackedHostDriver {
        inner: base,
        session_wrap: TrackedSessionWrap {
            waker,
            monitors,
            windows: HashMap::new(),
            clip: Arc::new(HeadlessClipWrap::default()),
            log: Arc::clone(&log),
            quit: false,
        },
    };
    let mut ev_loop = HostEventLoop::new(Box::new(driver));
    let dispatcher = Arc::new(AppUiDispatcher::new(
        std::thread::current().id(),
        ev_loop.wake_queue(),
        ev_loop.waker(),
    ));
    let mut reg = WindowRegistry::new(
        RenderBackend::ForceCpu,
        platform,
        dispatcher,
        settings,
        0,
    );
    reg.open_notch(ev_loop.session_mut()).expect("open_notch");
    (ev_loop, reg, log, picked)
}

fn make_tiny_gif_player() -> GifPlayer {
    let gif_bytes: &[u8] = &[
        b'G', b'I', b'F', b'8', b'9', b'a', // header
        1, 0, 1, 0, // 1x1
        0x80, 0, 0, // GCT 2 colors
        0xFF, 0x00, 0x00, // color 0
        0x00, 0x00, 0x00, // color 1
        0x2C, 0, 0, 0, 0, 1, 0, 1, 0, 0, // image desc
        2, 2, 0x44, 0x01, 0, // LZW data
        0x3B, // trailer
    ];
    let anim = GifDecoder::decode(gif_bytes, 64, 16).expect("valid tiny gif");
    let p = GifPlayer::new(24.0, 24.0, 4.0, Color32::BLACK, Color32::WHITE);
    p.set_animation(Some(Arc::new(anim)), 0);
    p
}

struct MockSharingHooks {
    unread: usize,
    incoming: usize,
    active_share: bool,
    closed_count: Arc<AtomicUsize>,
    pages_shown: Arc<Mutex<Vec<String>>>,
    players: Vec<GifPlayer>,
}

impl SharingHooks for MockSharingHooks {
    fn unread_chat_count(&self) -> usize {
        self.unread
    }
    fn incoming_friend_requests(&self) -> usize {
        self.incoming
    }
    fn has_active_share(&self) -> bool {
        self.active_share
    }
    fn active_gif_players(&self) -> Vec<GifPlayer> {
        self.players.clone()
    }
    fn on_hub_page_shown(&mut self, key: &str) {
        self.pages_shown.lock().unwrap().push(key.to_string());
    }
    fn on_hub_closed(&mut self) {
        self.closed_count.fetch_add(1, Ordering::SeqCst);
    }
}

struct MockAccountHooks {
    email: Option<String>,
    signed_out_count: Arc<AtomicUsize>,
    deleted_count: Arc<AtomicUsize>,
}

impl AccountHooks for MockAccountHooks {
    fn account_email(&self) -> Option<String> {
        self.email.clone()
    }
    fn sign_out(&mut self) {
        self.signed_out_count.fetch_add(1, Ordering::SeqCst);
    }
    fn delete_account(&mut self) {
        self.deleted_count.fetch_add(1, Ordering::SeqCst);
    }
}

struct MockAutostart {
    enabled: AtomicBool,
    calls: Mutex<Vec<bool>>,
}

impl MockAutostart {
    fn new(initial: bool) -> Self {
        Self {
            enabled: AtomicBool::new(initial),
            calls: Mutex::new(Vec::new()),
        }
    }
}

impl AutostartPlatform for MockAutostart {
    fn can_change(&self) -> bool {
        true
    }
    fn is_enabled(&self) -> bool {
        self.enabled.load(Ordering::SeqCst)
    }
    fn set(&self, enabled: bool) {
        self.enabled.store(enabled, Ordering::SeqCst);
        self.calls.lock().unwrap().push(enabled);
    }
}

struct MockNotchWindowPlatform {
    trimmed: AtomicUsize,
    rounded: Mutex<Vec<i32>>,
}

impl MockNotchWindowPlatform {
    fn new() -> Self {
        Self {
            trimmed: AtomicUsize::new(0),
            rounded: Mutex::new(Vec::new()),
        }
    }
}

impl NotchWindowPlatform for MockNotchWindowPlatform {
    fn make_overlay(&self, _: NativeWindow) {}
    fn set_hit_region(&self, _: NativeWindow, _: i32, _: i32, _: i32, _: i32) {}
    fn set_rounded_window_region(&self, _: NativeWindow, radius: i32) {
        self.rounded.lock().unwrap().push(radius);
    }
    fn set_keyboard(&self, _: NativeWindow, _: bool) {}
    fn trim_memory(&self) {
        self.trimmed.fetch_add(1, Ordering::SeqCst);
    }
}

struct CapMediaKeys(bool);
impl MediaKeysPlatform for CapMediaKeys {
    fn is_supported(&self) -> bool {
        self.0
    }
    fn start(
        &self,
        _: Arc<dyn Fn(MediaKey) -> bool + Send + Sync>,
        _: Arc<dyn Fn(MediaKey) + Send + Sync>,
    ) -> bool {
        self.0
    }
    fn stop(&self) {}
}

struct CapLocation(bool);
impl LocationPlatform for CapLocation {
    fn is_supported(&self) -> bool {
        self.0
    }
    fn try_get_approximate_async(&self) -> BoxFuture<'_, Option<ApproximateLocation>> {
        Box::pin(ready(Some(ApproximateLocation {
            label: "London".to_string(),
            latitude: 51.5,
            longitude: -0.1,
        })))
    }
}

struct MockShell {
    opened: Mutex<Vec<String>>,
}

impl MockShell {
    fn new() -> Self {
        Self {
            opened: Mutex::new(Vec::new()),
        }
    }
}

impl ShellPlatform for MockShell {
    fn downloads_folder(&self) -> PathBuf {
        PathBuf::from("/tmp")
    }
    fn open(&self, path: &Path) {
        self.opened
            .lock()
            .unwrap()
            .push(path.to_string_lossy().into_owned());
    }
    fn open_app(&self, _: &str) -> bool {
        true
    }
    fn reveal(&self, _: &Path) {}
    fn system_drive(&self) -> String {
        "/".to_string()
    }
    fn open_storage(&self) {}
    fn screenshots_folder(&self) -> Option<PathBuf> {
        None
    }
    fn is_screenshot(&self, _: &Path) -> bool {
        false
    }
}

struct MockScreen {
    capture: Mutex<Option<ScreenImage>>,
    hide_calls: Mutex<Vec<(NativeWindow, bool)>>,
}

impl MockScreen {
    fn new(shot: Option<ScreenImage>) -> Self {
        Self {
            capture: Mutex::new(shot),
            hide_calls: Mutex::new(Vec::new()),
        }
    }
}

impl ScreenPlatform for MockScreen {
    fn capture_async(&self, _: i32, _: i32, _: i32, _: i32) -> BoxFuture<'_, Option<ScreenImage>> {
        let shot = self.capture.lock().unwrap().clone();
        Box::pin(ready(shot))
    }
    fn can_read_text(&self) -> bool {
        false
    }
    fn read_text_async(&self, _: &Path) -> BoxFuture<'_, Option<String>> {
        Box::pin(ready(None))
    }
    fn open_grabber(
        &self,
        _: i32,
        _: i32,
        _: i32,
        _: i32,
        _: i32,
        _: i32,
    ) -> Option<Box<dyn ScreenGrabber>> {
        None
    }
    fn hide_from_capture(&self, window: NativeWindow, hide: bool) -> bool {
        self.hide_calls.lock().unwrap().push((window, hide));
        true
    }
}

struct MockStreamHooks {
    viewers: Mutex<Vec<String>>,
    badge_dirty: AtomicBool,
    pending_frames: Mutex<Vec<Vec<u8>>>,
    ended_reason: Mutex<Option<String>>,
    stop_calls: Arc<AtomicUsize>,
    viewer_closed_calls: Arc<AtomicUsize>,
}

impl MockStreamHooks {
    fn new(stop_calls: Arc<AtomicUsize>, viewer_closed_calls: Arc<AtomicUsize>) -> Self {
        Self {
            viewers: Mutex::new(Vec::new()),
            badge_dirty: AtomicBool::new(false),
            pending_frames: Mutex::new(Vec::new()),
            ended_reason: Mutex::new(None),
            stop_calls,
            viewer_closed_calls,
        }
    }
}

impl StreamHooks for MockStreamHooks {
    fn is_streaming(&self) -> bool {
        true
    }
    fn stop_stream(&mut self) {
        self.stop_calls.fetch_add(1, Ordering::SeqCst);
    }
    fn viewer_names(&self) -> Vec<String> {
        self.viewers.lock().unwrap().clone()
    }
    fn poll_badge_dirty(&mut self) -> bool {
        self.badge_dirty.swap(false, Ordering::SeqCst)
    }
    fn drain_viewer_frames(&mut self) -> Vec<Vec<u8>> {
        std::mem::take(&mut *self.pending_frames.lock().unwrap())
    }
    fn take_viewer_ended(&mut self) -> Option<String> {
        self.ended_reason.lock().unwrap().take()
    }
    fn on_viewer_closed(&mut self) {
        self.viewer_closed_calls.fetch_add(1, Ordering::SeqCst);
    }
}

fn encode_test_jpeg(w: u32, h: u32, rgb: [u8; 3]) -> Vec<u8> {
    let img = ImageBuffer::from_pixel(w, h, Rgb(rgb));
    let mut out = Cursor::new(Vec::new());
    img.write_to(&mut out, image::ImageFormat::Jpeg)
        .expect("encode jpeg");
    out.into_inner()
}

fn make_capture_shot(w: u32, h: u32, pixels: &[(u32, u32, [u8; 3])]) -> ScreenImage {
    let mut bgra = vec![0u8; (w * h * 4) as usize];
    for (x, y, [r, g, b]) in pixels {
        let idx = ((*y * w + *x) * 4) as usize;
        bgra[idx] = *b;
        bgra[idx + 1] = *g;
        bgra[idx + 2] = *r;
        bgra[idx + 3] = 255;
    }
    ScreenImage {
        width: w as i32,
        height: h as i32,
        bgra,
    }
}

fn render_role_png(reg: &mut WindowRegistry, role: SurfaceRole, w: u32, h: u32) -> Vec<u8> {
    let mut scene = {
        let sc = reg.engine.scene_mut(role).expect("surface scene missing");
        std::mem::replace(sc, Scene::new())
    };
    let res = reg.engine.render_offscreen_png(&mut scene, w, h, 1.0);
    if let Some(sc) = reg.engine.scene_mut(role) {
        *sc = scene;
    }
    res.expect("render_offscreen_png")
}

/// Depth-first search for first visible `Text` node matching `substr` inside `root` subtree.
fn find_text_node_in(scene: &Scene, root: NodeId, substr: &str) -> Option<NodeId> {
    let node = scene.nodes.get(root)?;
    if !node.visible {
        return None;
    }
    if let NodeKind::Text(ref td) = node.kind
        && td.text.contains(substr)
    {
        return Some(root);
    }
    for &ch in &node.children {
        if let Some(found) = find_text_node_in(scene, ch, substr) {
            return Some(found);
        }
    }
    None
}

/// Clicks the nearest clickable ancestor (or self) at its rendered `window_rect` center,
/// scrolling any ancestor `ScrollView` first if the node sits outside its viewport.
fn click_node(
    reg: &mut WindowRegistry,
    session: &mut dyn HostSession,
    role: SurfaceRole,
    target: NodeId,
    now_s: f64,
) {
    let _ = reg.engine.render_surface(role);
    let scroll_fix = {
        let scene = reg.engine.scene(role).expect("scene exists");
        let target_rect = scene.nodes.get(target).expect("node exists").window_rect;
        let mut cur = scene.nodes.get(target).and_then(|n| n.parent);
        let mut found = None;
        while let Some(id) = cur {
            if let Some(n) = scene.nodes.get(id) {
                if let NodeKind::ScrollView(ref sv) = n.kind {
                    let top = n.window_rect.y;
                    let bot = n.window_rect.bottom();
                    if target_rect.y < top || target_rect.bottom() > bot {
                        let new_y = (sv.offset_y + (target_rect.y - top) - 40.0).max(0.0);
                        found = Some((id, sv.offset_x, new_y));
                    }
                    break;
                }
                cur = n.parent;
            } else {
                break;
            }
        }
        found
    };
    if let Some((sv_id, ox, oy)) = scroll_fix {
        if let Some(scene) = reg.engine.scene_mut(role) {
            scene.set_scroll_offset(sv_id, ox, oy);
        }
        let _ = reg.engine.render_surface(role);
    }
    let (cx, cy) = {
        let scene = reg.engine.scene(role).expect("scene exists");
        let mut cur = Some(target);
        let mut clickable = None;
        while let Some(id) = cur {
            if let Some(n) = scene.nodes.get(id) {
                if n.handlers.on_click.is_some() {
                    clickable = Some(id);
                    break;
                }
                cur = n.parent;
            } else {
                break;
            }
        }
        let nid = clickable.unwrap_or(target);
        let r = scene.nodes.get(nid).expect("node exists").window_rect;
        (f64::from(r.x + r.width * 0.5), f64::from(r.y + r.height * 0.5))
    };
    reg.handle_event(
        session,
        HostEvent::PointerDown {
            role,
            x: cx,
            y: cy,
            button: PointerButton::Left,
            click_count: 1,
        },
        now_s,
    );
    reg.handle_event(
        session,
        HostEvent::PointerUp {
            role,
            x: cx,
            y: cy,
            button: PointerButton::Left,
        },
        now_s + 0.01,
    );
}

// ---------------------------------------------------------------------------
// 1. Hub Navigation, Badges, Apply/Reset, Modals, Gif Release & trim_memory
// ---------------------------------------------------------------------------

#[test]
fn hub_shell_navigation_badges_apply_reset_modals_and_close_cleanup() {
    let _ro = ReadOnlySettingsGuard::new();
    let _spring_guard = SPRING_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let notch_plat = Arc::new(MockNotchWindowPlatform::new());
    let mut platform = PlatformServices::none();
    platform.notch_window = Arc::clone(&notch_plat) as Arc<dyn NotchWindowPlatform>;

    let (mut ev_loop, mut reg, log, _) = make_tracked_env(AppSettings::default(), platform);

    let player = make_tiny_gif_player();
    assert!(player.upload_current_frame(&mut reg.engine.textures).is_some());
    assert_eq!(player.uploaded_frame_count(), 1);
    let closed_count = Arc::new(AtomicUsize::new(0));
    let pages_shown = Arc::new(Mutex::new(Vec::new()));

    reg.sharing = Box::new(MockSharingHooks {
        unread: 3,
        incoming: 2,
        active_share: false,
        closed_count: Arc::clone(&closed_count),
        pages_shown: Arc::clone(&pages_shown),
        players: vec![player.clone()],
    });
    let signed_out = Arc::new(AtomicUsize::new(0));
    let deleted = Arc::new(AtomicUsize::new(0));
    reg.account = Box::new(MockAccountHooks {
        email: Some("m5a4@holm.app".to_string()),
        signed_out_count: Arc::clone(&signed_out),
        deleted_count: Arc::clone(&deleted),
    });

    reg.open_settings(ev_loop.session_mut(), Some("chat"))
        .expect("open_settings");
    let expected_geom =
        HubTheme::from_look(Look::from_settings(&reg.state.settings)).settings_shell_geometry(1040.0);
    assert_eq!(expected_geom.sidebar_width, 232.0);
    assert_eq!(
        log.lock().unwrap().sizes.get(&SurfaceRole::HubWindow).copied(),
        Some((
            expected_geom.width.round() as u32,
            expected_geom.height.round() as u32
        ))
    );
    assert!(version_label().contains(release_island()));

    // Verify sidebar shows unread ("3") and incoming ("2") badges, and social pages_shown recorded "chat"
    {
        let hub_scene = reg.engine.scene(SurfaceRole::HubWindow).unwrap();
        assert!(find_text_node_in(hub_scene, hub_scene.root, "3").is_some());
        assert!(find_text_node_in(hub_scene, hub_scene.root, "2").is_some());
        assert_eq!(reg.hub.as_ref().unwrap().current_page, "chat");
        assert_eq!(reg.hub.as_ref().unwrap().dialog_open, None);
        assert!(pages_shown.lock().unwrap().contains(&"chat".to_string()));
    }

    // Reopen on another social page ("activity") then general navigates in place without destroying surface
    reg.open_settings(ev_loop.session_mut(), Some("activity"))
        .expect("navigate to activity");
    assert_eq!(reg.hub.as_ref().unwrap().current_page, "activity");
    assert!(pages_shown.lock().unwrap().contains(&"activity".to_string()));

    reg.open_settings(ev_loop.session_mut(), Some("general"))
        .expect("navigate to general");
    assert_eq!(reg.hub.as_ref().unwrap().current_page, "general");

    // Dirty tracking + Unapplied changes modal on CloseRequested
    let t = 1.0;
    {
        let hub = reg.hub.as_mut().unwrap();
        assert!(!hub.has_unsaved_changes(&reg.state.settings, &reg.platform));
        hub.switches.toggle_key(SettingKey::Bounce, true, t);
        assert!(hub.has_unsaved_changes(&reg.state.settings, &reg.platform));
    }

    reg.handle_event(
        ev_loop.session_mut(),
        HostEvent::CloseRequested(SurfaceRole::HubWindow),
        t + 0.1,
    );
    assert!(reg.hub.is_some(), "dirty Hub should prompt before closing");
    assert_eq!(
        reg.hub.as_ref().unwrap().dialog_open,
        Some(DialogKind::UnappliedClose)
    );

    // Esc closes the modal dialog first, NOT the Hub window
    reg.handle_event(
        ev_loop.session_mut(),
        HostEvent::KeyDown {
            role: SurfaceRole::HubWindow,
            key: KeyCode::Escape,
            modifiers: Modifiers::default(),
        },
        t + 0.2,
    );
    assert!(reg.hub.is_some());
    assert_eq!(reg.hub.as_ref().unwrap().dialog_open, None);

    // Apply saves changes and clears dirty flag
    {
        let mut hub = reg.hub.take().unwrap();
        let before = reg.state.settings.bounce;
        hub.apply_changes(
            &mut reg.engine,
            &mut reg.state.settings,
            &reg.platform,
            t + 0.3,
        );
        assert_eq!(reg.state.settings.bounce, !before);
        assert!(!hub.has_unsaved_changes(&reg.state.settings, &reg.platform));
        reg.hub = Some(hub);
    }

    // Modal constructors for ResetDefaults, SignOut, DeleteAccount, WhichFriendCode
    {
        let mut hub = reg.hub.take().unwrap();
        hub.show_reset_dialog(&mut reg.engine);
        assert_eq!(hub.dialog_open, Some(DialogKind::ResetDefaults));
        hub.show_sign_out_dialog(&mut reg.engine);
        assert_eq!(hub.dialog_open, Some(DialogKind::SignOut));
        hub.show_delete_account_dialog(&mut reg.engine);
        assert_eq!(hub.dialog_open, Some(DialogKind::DeleteAccount));
        hub.show_which_friend_code_dialog(&mut reg.engine);
        assert_eq!(hub.dialog_open, Some(DialogKind::WhichFriendCode));
        hub.hide_dialog(&mut reg.engine);
        assert_eq!(hub.dialog_open, None);
        reg.hub = Some(hub);
    }

    // Esc when clean closes Hub, trims memory, and calls SharingHooks::on_hub_closed
    reg.handle_event(
        ev_loop.session_mut(),
        HostEvent::KeyDown {
            role: SurfaceRole::HubWindow,
            key: KeyCode::Escape,
            modifiers: Modifiers::default(),
        },
        t + 0.4,
    );
    assert!(reg.hub.is_none());
    assert_eq!(closed_count.load(Ordering::SeqCst), 1);
    assert_eq!(
        player.uploaded_frame_count(),
        0,
        "closing Hub must call GifPlayer::release_decoded"
    );
    // Memory goes back after a minute's rest, not at once.
    reg.step_frame_with_session(Some(ev_loop.session_mut()), t + 61.0);
    assert!(
        notch_plat.trimmed.load(Ordering::SeqCst) >= 1,
        "a minute after the Hub closed, engine.trim_memory() runs"
    );

    // Verify Prism ("liquid") design triggers set_rounded_window_region scaled by HiDPI scale
    let prism_settings = AppSettings {
        design: "liquid".to_string(),
        ..Default::default()
    };
    let prism_look = Look::from_settings(&prism_settings);
    assert!(prism_look.prism, "design 'liquid' must enable Look.prism");

    let mut plat2 = PlatformServices::none();
    let np2 = Arc::new(MockNotchWindowPlatform::new());
    plat2.notch_window = Arc::clone(&np2) as Arc<dyn NotchWindowPlatform>;
    let (mut ev2, mut reg2, _, _) = make_tracked_env_with_scale(prism_settings, plat2, 2.0);
    reg2.open_settings(ev2.session_mut(), Some("general")).unwrap();

    let mon2 = ev2.session().primary_monitor().unwrap();
    let work_h2 = (f64::from(mon2.work_area_px.height) / mon2.scale.max(0.5)).floor() as f32;
    let prism_geom = HubTheme::from_look(prism_look.clone()).settings_shell_geometry(work_h2);
    let expected_build_radius = (f64::from(prism_geom.corners) * 2.0).round() as i32;
    assert_eq!(
        np2.rounded.lock().unwrap().as_slice(),
        &[expected_build_radius],
        "SettingsWindow::build must pass physical corners * scale to set_rounded_window_region"
    );

    reg2.handle_event(
        ev2.session_mut(),
        HostEvent::Resized {
            role: SurfaceRole::HubWindow,
            width: 980,
            height: 600,
            scale: 2.0,
        },
        2.0,
    );
    let resized_geom = HubTheme::from_look(prism_look).settings_shell_geometry(624.0);
    let expected_resized_radius = (f64::from(resized_geom.corners) * 2.0).round() as i32;
    assert_eq!(
        np2.rounded.lock().unwrap().last().copied(),
        Some(expected_resized_radius),
        "SettingsWindow::on_resized must pass physical corners * scale to set_rounded_window_region"
    );
}

// ---------------------------------------------------------------------------
// 2. Secret "jelly" Keyword Reveal & JellyController Spring Wobble Bounds
// ---------------------------------------------------------------------------

#[test]
fn jelly_secret_reveal_and_tanh_skew_squash_bounds() {
    let _ro = ReadOnlySettingsGuard::new();
    let (mut ev_loop, mut reg, _, _) =
        make_tracked_env(AppSettings::default(), PlatformServices::none());
    reg.open_settings(ev_loop.session_mut(), Some("general"))
        .expect("open_settings");

    {
        let sc = reg.engine.scene(SurfaceRole::HubWindow).unwrap();
        assert!(find_text_node_in(sc, sc.root, "shi lwk jelly").is_none());
    }

    // Type noise + "jelly" while on "general"
    for ch in ["x", "z", "j", "e", "l", "l", "y"] {
        reg.handle_event(
            ev_loop.session_mut(),
            HostEvent::TextInput {
                role: SurfaceRole::HubWindow,
                text: ch.to_string(),
            },
            1.0,
        );
    }
    {
        let sc = reg.engine.scene(SurfaceRole::HubWindow).unwrap();
        assert!(
            find_text_node_in(sc, sc.root, "shi lwk jelly").is_some(),
            "typing 'jelly' on general must reveal the secret jelly row"
        );
    }

    // Enable jelly wobble & test JellyController bounds
    let settings = AppSettings {
        jelly: true,
        animations: true,
        bounce_level: 6.0,
        ..Default::default()
    };

    let mut engine = UiEngine::new_headless(RenderBackend::ForceCpu);
    JellyController::init_springs(&mut engine.motion);
    let mut jelly = JellyController::new();
    jelly.on_pointer_release(&mut engine.motion, &settings, false, true, 900.0, 980.0);
    jelly.on_window_moved(&mut engine.motion, &settings, false, true, true, 100, 100, 1.0);
    jelly.on_window_moved(&mut engine.motion, &settings, false, true, true, 220, 140, 1.0);
    jelly.on_navigate(&mut engine.motion, &settings, false, true);
    jelly.on_apply(&mut engine.motion, &settings, false, true);

    let mut max_abs_skew_x = 0.0_f32;
    for step_idx in 1..=20 {
        engine.motion.step(1.0 / 60.0, f64::from(step_idx) / 60.0);
        let tr = JellyController::compute_transform(
            engine.motion.jelly_lean.value,
            engine.motion.jelly_squash.value,
            980.0,
            716.0,
        );
        max_abs_skew_x = max_abs_skew_x.max(tr.skew_x_deg.abs());
        assert!(tr.skew_x_deg.abs() <= 9.0 + 1e-4);
        assert!(tr.scale[0] > 0.0 && tr.scale[0] <= 1.0001);
        assert!(tr.scale[1] >= 0.84 && tr.scale[1] <= 1.16);
        let skew_width = 716.0 * tr.skew_x_deg.abs().to_radians().tan();
        assert!(tr.scale[0] * (980.0 + skew_width) <= 980.5);
    }
    assert!(max_abs_skew_x > 0.01, "jelly wobble should deform non-trivially");

    // Verify large lean/squash values are tanh-clamped
    let extreme = JellyController::compute_transform(1000.0, 1000.0, 980.0, 716.0);
    assert!((extreme.skew_x_deg - 9.0).abs() < 0.01);
    assert!((extreme.scale[1] - 0.85).abs() < 0.01);
}

// ---------------------------------------------------------------------------
// 3. All 6 SettingsGroups, Capability Gating, MutePopOuts, Autostart & ResetPos
// ---------------------------------------------------------------------------

#[test]
fn settings_groups_capability_gating_mute_sync_autostart_and_reset_position() {
    let _ro = ReadOnlySettingsGuard::new();
    let _spring_guard = SPRING_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());

    let groups_unsup = build_settings_groups_with_caps(true, false, false);
    assert_eq!(groups_unsup.len(), 7);
    assert_eq!(groups_unsup[1].id, "winter");
    let popouts_unsup = groups_unsup
        .iter()
        .find(|g| g.id == "popouts")
        .expect("popouts group");
    assert!(
        !popouts_unsup
            .switches
            .iter()
            .any(|r| r.key == SettingKey::NotchOnlyPopups),
        "NotchOnlyPopups must be hidden when media_keys unsupported"
    );
    let weather_unsup = groups_unsup
        .iter()
        .find(|g| g.id == "weather")
        .expect("weather group");
    assert!(
        !weather_unsup
            .switches
            .iter()
            .any(|r| r.key == SettingKey::WeatherAutoLocation),
        "WeatherAutoLocation must be hidden when location unsupported"
    );

    let groups_sup = build_settings_groups_with_caps(true, true, true);
    let popouts_sup = groups_sup
        .iter()
        .find(|g| g.id == "popouts")
        .expect("popouts group");
    assert!(popouts_sup
        .switches
        .iter()
        .any(|r| r.key == SettingKey::NotchOnlyPopups));
    let weather_sup = groups_sup
        .iter()
        .find(|g| g.id == "weather")
        .expect("weather group");
    assert!(weather_sup
        .switches
        .iter()
        .any(|r| r.key == SettingKey::WeatherAutoLocation));
    assert_eq!(build_start_page_switches().len(), 5);

    // Live sync with NotchWindow + Autostart + ResetPosition
    let autostart = Arc::new(MockAutostart::new(false));
    let mut platform = PlatformServices::none();
    platform.autostart = Arc::clone(&autostart) as Arc<dyn AutostartPlatform>;
    platform.media_keys = Arc::new(CapMediaKeys(true));
    platform.location = Arc::new(CapLocation(true));

    let initial = AppSettings {
        notch_position: Some(0.25),
        ..Default::default()
    };
    let (mut ev_loop, mut reg, _, _) = make_tracked_env(initial, platform);
    reg.open_settings(ev_loop.session_mut(), Some("popouts"))
        .expect("open_settings");

    // Toggle MutePopOuts + Autostart and Apply
    {
        let mut hub = reg.hub.take().unwrap();
        assert!(!reg.state.settings.mute_pop_outs);
        hub.switches.toggle_key(SettingKey::MutePopOuts, true, 1.0);
        hub.switches.toggle_key(SettingKey::Autostart, true, 1.0);
        hub.apply_changes(
            &mut reg.engine,
            &mut reg.state.settings,
            &reg.platform,
            1.1,
        );
        reg.hub = Some(hub);
    }
    reg.step_frame_with_session(Some(ev_loop.session_mut()), 1.2);
    assert!(reg.state.settings.mute_pop_outs);
    assert!(
        reg.notch.as_ref().unwrap().popups_muted,
        "MutePopOuts must sync into NotchWindow.popups_muted"
    );
    assert_eq!(
        *autostart.calls.lock().unwrap(),
        vec![true],
        "Autostart toggle must call AutostartPlatform::set"
    );

    // Clicking "Reset Position" on general clears notch_position
    reg.open_settings(ev_loop.session_mut(), Some("general")).unwrap();
    let reset_pos_node = {
        let sc = reg.engine.scene(SurfaceRole::HubWindow).unwrap();
        find_text_node_in(sc, sc.root, "Reset Position").expect("Reset Position button")
    };
    click_node(
        &mut reg,
        ev_loop.session_mut(),
        SurfaceRole::HubWindow,
        reset_pos_node,
        1.3,
    );
    assert_eq!(reg.state.settings.notch_position, None);
}

// ---------------------------------------------------------------------------
// 4. StartPage: Section Reorder / Hide / Swap / Tools / Reset + Live Preview
// ---------------------------------------------------------------------------

#[test]
fn start_page_reorder_hide_swap_tools_reset_and_live_preview() {
    let _ro = ReadOnlySettingsGuard::new();
    let _spring_guard = SPRING_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut ev_loop, mut reg, _, _) =
        make_tracked_env(AppSettings::default(), PlatformServices::none());

    // Verify HomeLayout core operations + StartPage Reset button click & preview nodes
    let mut custom = HomeLayout::read(&reg.state.settings);
    let orig_first = custom.sections[0].clone();
    custom = custom.move_section(&orig_first, 2);
    assert_ne!(custom.sections[0], orig_first);
    custom = custom.hide(HomeLayout::TODAY, true);
    assert!(custom.is_hidden(HomeLayout::TODAY));
    custom = custom.swap(HomeLayout::TODAY, true);
    assert!(custom.is_swapped(HomeLayout::TODAY));
    let tool0 = custom.tool_order[0].clone();
    custom = custom.move_tool(&tool0, 1).hide_tool(&tool0, true);
    assert_eq!(custom.tool_order[1], tool0);
    assert!(custom.is_tool_hidden(&tool0));
    custom.write(&mut reg.state.settings);

    reg.open_settings(ev_loop.session_mut(), Some("start"))
        .expect("open_settings(start)");

    // Live preview contains classic time/weather chips and 236px container
    let (preview_has_time, reset_node) = {
        let sp = reg.hub.as_ref().unwrap().start_page.as_ref().unwrap();
        let sc = reg.engine.scene(SurfaceRole::HubWindow).unwrap();
        (
            find_text_node_in(sc, sp.root, "09:41").is_some(),
            find_text_node_in(sc, sp.root, "Reset to default").expect("Reset to default btn"),
        )
    };
    assert!(preview_has_time);

    // Click "Reset to default" -> restores HomeLayout::usual() & updates NotchWindow immediately
    click_node(
        &mut reg,
        ev_loop.session_mut(),
        SurfaceRole::HubWindow,
        reset_node,
        1.5,
    );
    let usual = HomeLayout::usual();
    let restored = HomeLayout::read(&reg.state.settings);
    assert_eq!(restored.sections, usual.sections);
    assert_eq!(restored.tool_order, usual.tool_order);
    assert_eq!(
        reg.notch.as_ref().unwrap().home.home_layout.sections,
        usual.sections
    );
}

// ---------------------------------------------------------------------------
// 5. DesignPage: 24 Built-in + Imported JSON Tiles, Accent, Custom #RRGGBB, AI Prompt
// ---------------------------------------------------------------------------

#[test]
fn design_page_24_designs_import_json_accent_custom_hex_and_ai_prompt() {
    let _ro = ReadOnlySettingsGuard::new();
    assert_eq!(Designs::built_in().len(), 25, "must cover all 25 built-in designs");

    let (mut ev_loop, mut reg, _, _) =
        make_tracked_env(AppSettings::default(), PlatformServices::none());
    reg.open_settings(ev_loop.session_mut(), Some("design"))
        .expect("open_settings(design)");

    // Verify all 24 design names appear as tiles (respecting caps) and restart banner shows after picking one
    let aero_tile = {
        let sc = reg.engine.scene(SurfaceRole::HubWindow).unwrap();
        for d in Designs::built_in() {
            let expected = if d.caps {
                d.name.to_uppercase()
            } else {
                d.name.clone()
            };
            assert!(
                find_text_node_in(sc, sc.root, &expected).is_some(),
                "missing design tile for {} ({})",
                d.name,
                expected
            );
        }
        find_text_node_in(sc, sc.root, "Aero").expect("Aero tile")
    };
    assert!(!reg.hub.as_ref().unwrap().design_page.as_ref().unwrap().restart_banner_visible);

    click_node(
        &mut reg,
        ev_loop.session_mut(),
        SurfaceRole::HubWindow,
        aero_tile,
        1.0,
    );
    assert_eq!(reg.state.settings.design, "aero");
    assert!(
        reg.hub
            .as_ref()
            .unwrap()
            .design_page
            .as_ref()
            .unwrap()
            .restart_banner_visible
    );

    // Invalid custom hex is rejected; valid #RRGGBB is accepted
    assert!(!reg.hub.as_mut().unwrap().apply_picked_accent_hex(
        &mut reg.engine,
        &mut reg.state.settings,
        "not-a-color"
    ));
    assert!(reg.hub.as_mut().unwrap().apply_picked_accent_hex(
        &mut reg.engine,
        &mut reg.state.settings,
        "#FF5500"
    ));
    assert_eq!(reg.state.settings.accent_color, "#FF5500");

    // Click "Copy AI prompt" -> copies non-empty AI prompt to clipboard
    let copy_btn = {
        let sc = reg.engine.scene(SurfaceRole::HubWindow).unwrap();
        find_text_node_in(sc, sc.root, "Copy AI prompt").expect("Copy AI prompt btn")
    };
    click_node(
        &mut reg,
        ev_loop.session_mut(),
        SurfaceRole::HubWindow,
        copy_btn,
        1.2,
    );
    let prompt = ev_loop
        .session()
        .clipboard()
        .read_text()
        .expect("AI prompt copied");
    assert!(prompt.len() > 80);

    // Import valid custom JSON design into a temporary directory
    let tmp = TempDir::new().unwrap();
    let json_path = tmp.path().join("custom-m5a4.json");
    let custom_json = serde_json::json!({
        "name": "M5a4 Custom",
        "layout": "classic",
        "panel": "#1C1C1E",
        "ink": "#FFFFFF",
        "accent": "#0A84FF"
    });
    std::fs::write(&json_path, custom_json.to_string()).unwrap();

    {
        let mut hub = reg.hub.take().unwrap();
        let dp = hub.design_page.as_mut().unwrap();
        let scene = reg.engine.scene_mut(SurfaceRole::HubWindow).unwrap();
        let theme = HubTheme::from_look(Look::from_settings(&reg.state.settings));
        let res = dp.import_design_from_path(
            scene,
            &theme,
            &mut reg.state.settings,
            &json_path,
            Some(tmp.path()),
        );
        assert!(res.is_ok(), "custom JSON import failed: {:?}", res);
        assert!(find_text_node_in(scene, scene.root, "M5a4 Custom").is_some());
        reg.hub = Some(hub);
    }
}

// ---------------------------------------------------------------------------
// 6. UpdatesPage State Machine + NetworkPage SpeedTest & Click-to-Copy
// ---------------------------------------------------------------------------

#[test]
fn updates_page_state_machine_and_network_page_copy() {
    let _ro = ReadOnlySettingsGuard::new();
    let shell = Arc::new(MockShell::new());
    let mut platform = PlatformServices::none();
    platform.shell = Arc::clone(&shell) as Arc<dyn ShellPlatform>;

    let (mut ev_loop, mut reg, _, _) = make_tracked_env(AppSettings::default(), platform);
    reg.open_settings(ev_loop.session_mut(), Some("updates"))
        .unwrap();

    let rel = UpdateRelease {
        version: VersionTuple::new(9, 9, 9, 0),
        tag: "v9.9.9".to_string(),
        release_url: "https://github.com/holm/holm/releases/tag/v9.9.9".to_string(),
        download_url: "https://example.invalid/Holm-9.9.9-win-x64.zip".to_string(),
        size: 1024,
        sha256: "0".repeat(64),
    };

    {
        let mut hub = reg.hub.take().unwrap();
        let up = hub.updates_page.as_mut().unwrap();
        assert!(up.begin_check(true));
        assert!(!up.begin_check(true), "cannot double-start check");
        up.apply_check_result(true, Ok(Some(rel.clone())));
        assert_eq!(
            up.available_update.as_ref().map(|r| r.version),
            Some(VersionTuple::new(9, 9, 9, 0))
        );

        let scene = reg.engine.scene_mut(SurfaceRole::HubWindow).unwrap();
        let theme = HubTheme::from_look(Look::from_settings(&reg.state.settings));
        up.refresh_ui(scene, &theme, &reg.state.settings);

        // Linux opens release URL via ShellPlatform::open; Windows guards busy/sharing/task_visible
        let res = up.try_begin_install(true, false, false, &reg.platform);
        if !UpdatesPageController::installs_itself() {
            assert!(res.is_none());
            assert_eq!(shell.opened.lock().unwrap().as_slice(), &[rel.release_url]);
        } else {
            assert!(res.is_none());
            assert!(up.status_message.as_deref().unwrap_or("").contains("Finish"));
        }
        up.apply_install_result(Ok(()));
        assert!(up
            .status_message
            .as_deref()
            .unwrap_or("")
            .contains("Restarting"));
        reg.hub = Some(hub);
    }

    // NetworkPage click-to-copy -> "Copied" then restores after 1.5s
    reg.open_settings(ev_loop.session_mut(), Some("network"))
        .unwrap();
    {
        let hub = reg.hub.as_mut().unwrap();
        let net = hub.network_page.as_mut().unwrap();
        let sc = reg.engine.scene_mut(SurfaceRole::HubWindow).unwrap();
        let theme = HubTheme::from_look(Look::from_settings(&reg.state.settings));
        // Read the connection now so the hub's own (worker) read doesn't replace these rows.
        net.refresh_network_info(sc, &theme, jiff::Timestamp::now());
        net.set_connection_rows(
            sc,
            &theme,
            &[
                ("Local IP".to_string(), "192.168.1.42".to_string()),
                ("Gateway".to_string(), "192.168.1.1".to_string()),
            ],
        );
    }
    let ip_node = {
        let sc = reg.engine.scene(SurfaceRole::HubWindow).unwrap();
        find_text_node_in(sc, sc.root, "192.168.1.42").expect("Local IP row")
    };
    click_node(
        &mut reg,
        ev_loop.session_mut(),
        SurfaceRole::HubWindow,
        ip_node,
        10.0,
    );
    assert_eq!(
        ev_loop.session().clipboard().read_text().as_deref(),
        Some("192.168.1.42")
    );
    {
        let sc = reg.engine.scene(SurfaceRole::HubWindow).unwrap();
        assert!(find_text_node_in(sc, sc.root, "Copied").is_some());
    }
    // Step past 1.5s -> "Copied" restores back to "Local IP"
    reg.step_frame_with_session(Some(ev_loop.session_mut()), 12.0);
    {
        let sc = reg.engine.scene(SurfaceRole::HubWindow).unwrap();
        assert!(find_text_node_in(sc, sc.root, "Copied").is_none());
        assert!(find_text_node_in(sc, sc.root, "Local IP").is_some());
    }
}

// ---------------------------------------------------------------------------
// 7. ColorPickerWindow: Capture, Arrow Nudge, Loupe, Pick & Design Callback
// ---------------------------------------------------------------------------

#[test]
fn color_picker_capture_nudge_pick_cancel_and_design_callback() {
    let _ro = ReadOnlySettingsGuard::new();
    assert_eq!(ColorPick::SPAN, 11);

    let shot = make_capture_shot(1920, 1080, &[(10, 10, [255, 0, 128]), (20, 10, [0, 200, 50])]);
    let screen = Arc::new(MockScreen::new(Some(shot)));
    let mut platform = PlatformServices::none();
    platform.screen = Arc::clone(&screen) as Arc<dyn ScreenPlatform>;

    let (mut ev_loop, mut reg, log, _) = make_tracked_env(AppSettings::default(), platform);

    // Empty capture shows "Can't pick colors right now" peek without opening window
    *screen.capture.lock().unwrap() = None;
    let empty_res = reg
        .trigger_color_picker(ev_loop.session_mut(), false)
        .unwrap();
    assert!(empty_res.is_none());
    assert!(reg.color_picker.is_none());
    assert_eq!(
        reg.notch.as_ref().unwrap().notify.peek.as_ref().map(|p| p.title.as_str()),
        Some("Can't pick colors right now")
    );

    // Restore valid shot & open ColorPicker from Notch
    *screen.capture.lock().unwrap() = Some(make_capture_shot(
        1920,
        1080,
        &[(10, 10, [255, 0, 128]), (20, 10, [0, 200, 50])],
    ));
    let opened = reg
        .trigger_color_picker(ev_loop.session_mut(), false)
        .unwrap();
    assert!(opened.is_some());
    assert_eq!(
        log.lock()
            .unwrap()
            .cursors
            .get(&SurfaceRole::ColorPickerOverlay)
            .copied(),
        Some(CursorKind::Crosshair)
    );

    // Move to (10, 10) -> Shift+Right (+10px -> (20, 10))
    reg.handle_event(
        ev_loop.session_mut(),
        HostEvent::PointerMove {
            role: SurfaceRole::ColorPickerOverlay,
            x: 10.0,
            y: 10.0,
        },
        1.0,
    );
    assert_eq!(
        (reg.color_picker.as_ref().unwrap().x, reg.color_picker.as_ref().unwrap().y),
        (10, 10)
    );

    reg.handle_event(
        ev_loop.session_mut(),
        HostEvent::KeyDown {
            role: SurfaceRole::ColorPickerOverlay,
            key: KeyCode::Right,
            modifiers: Modifiers::SHIFT,
        },
        1.05,
    );
    assert_eq!(
        (reg.color_picker.as_ref().unwrap().x, reg.color_picker.as_ref().unwrap().y),
        (20, 10)
    );

    let (lx, ly) = ColorPick::loupe_at(
        20,
        10,
        110,
        110,
        Area::new(0, 0, 1920, 1080),
        ColorPick::DEFAULT_GAP,
    );
    assert!(lx >= 0 && ly >= 0);

    // Enter picks #00C832 to clipboard, closes picker, and shows NotchWindow peek
    reg.handle_event(
        ev_loop.session_mut(),
        HostEvent::KeyDown {
            role: SurfaceRole::ColorPickerOverlay,
            key: KeyCode::Enter,
            modifiers: Modifiers::default(),
        },
        1.1,
    );
    assert!(reg.color_picker.is_none());
    assert_eq!(
        ev_loop.session().clipboard().read_text().as_deref(),
        Some("#00C832")
    );
    assert!(
        reg.notch
            .as_ref()
            .unwrap()
            .notify
            .peek
            .as_ref()
            .is_some_and(|p| p.title.starts_with('\u{EA3B}'))
    );

    // Esc cancels without overwriting clipboard
    ev_loop.session_mut().clipboard().set_text("#KEEP_ME");
    reg.trigger_color_picker(ev_loop.session_mut(), false).unwrap();
    reg.handle_event(
        ev_loop.session_mut(),
        HostEvent::KeyDown {
            role: SurfaceRole::ColorPickerOverlay,
            key: KeyCode::Escape,
            modifiers: Modifiers::default(),
        },
        1.2,
    );
    assert!(reg.color_picker.is_none());
    assert_eq!(
        ev_loop.session().clipboard().read_text().as_deref(),
        Some("#KEEP_ME")
    );

    // DesignPage callback mode writes #FF0080 back into DesignPage accent
    reg.open_settings(ev_loop.session_mut(), Some("design")).unwrap();
    reg.trigger_color_picker(ev_loop.session_mut(), true).unwrap();
    reg.handle_event(
        ev_loop.session_mut(),
        HostEvent::PointerMove {
            role: SurfaceRole::ColorPickerOverlay,
            x: 10.0,
            y: 10.0,
        },
        1.3,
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
        1.35,
    );
    assert!(reg.color_picker.is_none());
    assert_eq!(reg.state.settings.accent_color, "#FF0080");
}

// ---------------------------------------------------------------------------
// 8. StreamViewerWindow: Bounded JPEG, Single-in-flight, F11 / Double-click / Esc
// ---------------------------------------------------------------------------

#[test]
fn stream_viewer_bounded_jpeg_single_in_flight_and_fullscreen_keys() {
    let _ro = ReadOnlySettingsGuard::new();

    let valid_jpg = encode_test_jpeg(16, 12, [40, 120, 200]);
    let decoded = decode_bounded_jpeg(&valid_jpg).expect("valid JPEG decodes");
    assert_eq!((decoded.width, decoded.height), (16, 12));
    assert_eq!(decoded.rgba_premul.len(), 16 * 12 * 4);

    // Oversized JPEG header (> MAX_STREAM_SIDE = 2560 or > DEFAULT_MAX_STREAM_PIXELS = 4_194_304)
    // Patch a real baseline JPEG's SOF0 (0xFF, 0xC0) height/width fields so the JPEG header parser
    // reads the dimensions cleanly and decode_bounded_jpeg rejects before allocating pixels.
    let patch_sof0_dims = |base: &[u8], w: u16, h: u16| -> Vec<u8> {
        let mut out = base.to_vec();
        let idx = out
            .windows(2)
            .position(|win| win == [0xFF, 0xC0])
            .expect("baseline JPEG has SOF0");
        out[idx + 5] = (h >> 8) as u8;
        out[idx + 6] = (h & 0xFF) as u8;
        out[idx + 7] = (w >> 8) as u8;
        out[idx + 8] = (w & 0xFF) as u8;
        out
    };
    let bad_side_jpg = patch_sof0_dims(&valid_jpg, 9000, 10);
    let err_side = decode_bounded_jpeg(&bad_side_jpg).unwrap_err();
    assert!(err_side.contains("2560") || err_side.contains("too large"), "unexpected err: {err_side}");
    assert_eq!(MAX_STREAM_SIDE, 2560);
    assert_eq!(DEFAULT_MAX_STREAM_PIXELS, 4_194_304);

    let bad_pixels_jpg = patch_sof0_dims(&valid_jpg, 2500, 2500);
    assert!(decode_bounded_jpeg(&bad_pixels_jpg).is_err());

    let stop_calls = Arc::new(AtomicUsize::new(0));
    let viewer_closed = Arc::new(AtomicUsize::new(0));
    let (mut ev_loop, mut reg, log, _) =
        make_tracked_env(AppSettings::default(), PlatformServices::none());
    reg.stream = Box::new(MockStreamHooks::new(
        Arc::clone(&stop_calls),
        Arc::clone(&viewer_closed),
    ));
    reg.open_stream_viewer(ev_loop.session_mut(), "Alice").unwrap();

    // Single-in-flight AtomicBool drops overlapping frame while decoding=true
    {
        let sv = reg.stream_viewer.as_mut().unwrap();
        sv.decoding.store(true, Ordering::SeqCst);
        assert!(sv.submit_frame_sync(&valid_jpg, &mut reg.engine, 1.0).is_err());
        assert_eq!(sv.dropped_frames, 1);
        sv.decoding.store(false, Ordering::SeqCst);
        sv.submit_frame_sync(&valid_jpg, &mut reg.engine, 3.5).unwrap();
        assert!(sv.got_frame);
        assert_eq!(sv.frame_size, Some((16, 12)));
    }

    // F11 toggles fullscreen on, Esc exits fullscreen without closing, double-click toggles on, Esc+Esc closes
    reg.handle_event(
        ev_loop.session_mut(),
        HostEvent::KeyDown {
            role: SurfaceRole::StreamViewer,
            key: KeyCode::F11,
            modifiers: Modifiers::default(),
        },
        4.0,
    );
    assert_eq!(
        log.lock().unwrap().fullscreens.get(&SurfaceRole::StreamViewer).copied(),
        Some(true)
    );

    reg.handle_event(
        ev_loop.session_mut(),
        HostEvent::KeyDown {
            role: SurfaceRole::StreamViewer,
            key: KeyCode::Escape,
            modifiers: Modifiers::default(),
        },
        4.1,
    );
    assert!(reg.stream_viewer.is_some());
    assert_eq!(
        log.lock().unwrap().fullscreens.get(&SurfaceRole::StreamViewer).copied(),
        Some(false)
    );

    // Timestamp-based double-click in content area toggles fullscreen back on
    for click_t in [4.2, 4.4] {
        reg.handle_event(
            ev_loop.session_mut(),
            HostEvent::PointerDown {
                role: SurfaceRole::StreamViewer,
                x: 200.0,
                y: 200.0,
                button: PointerButton::Left,
                click_count: 1,
            },
            click_t,
        );
    }
    assert_eq!(
        log.lock().unwrap().fullscreens.get(&SurfaceRole::StreamViewer).copied(),
        Some(true)
    );

    // Esc exits fullscreen, then second Esc closes StreamViewerWindow & fires on_viewer_closed
    reg.handle_event(
        ev_loop.session_mut(),
        HostEvent::KeyDown {
            role: SurfaceRole::StreamViewer,
            key: KeyCode::Escape,
            modifiers: Modifiers::default(),
        },
        4.5,
    );
    reg.handle_event(
        ev_loop.session_mut(),
        HostEvent::KeyDown {
            role: SurfaceRole::StreamViewer,
            key: KeyCode::Escape,
            modifiers: Modifiers::default(),
        },
        4.6,
    );
    assert!(reg.stream_viewer.is_none());
    assert_eq!(viewer_closed.load(Ordering::SeqCst), 1);
}

// ---------------------------------------------------------------------------
// 9. StreamBadge: Positioning, hide_from_capture, Viewer Formatting, Stop Button
// ---------------------------------------------------------------------------

#[test]
fn stream_badge_positioning_hide_from_capture_and_stop_hook() {
    let _ro = ReadOnlySettingsGuard::new();
    let screen = Arc::new(MockScreen::new(None));
    let mut platform = PlatformServices::none();
    platform.screen = Arc::clone(&screen) as Arc<dyn ScreenPlatform>;

    let stop_calls = Arc::new(AtomicUsize::new(0));
    let viewer_closed = Arc::new(AtomicUsize::new(0));
    let (mut ev_loop, mut reg, _, _) = make_tracked_env(AppSettings::default(), platform);
    reg.stream = Box::new(MockStreamHooks::new(
        Arc::clone(&stop_calls),
        Arc::clone(&viewer_closed),
    ));

    reg.open_stream_badge(ev_loop.session_mut()).unwrap();
    assert!(reg.stream_badge.is_some());
    assert!(
        screen
            .hide_calls
            .lock()
            .unwrap()
            .iter()
            .any(|&(_, hide)| hide),
        "StreamBadge must call ScreenPlatform::hide_from_capture(_, true)"
    );

    // Check badge position under notch: notch_h=34 -> 34+6=40 DIPs below notch top
    let mon = &ev_loop.session().monitors()[0];
    let (bx, by) = compute_badge_position(mon, 960, 34.0, 1.0, 0, 260, 26);
    assert_eq!(bx, 960 - 130);
    assert_eq!(by, 40);

    // Taller notch (e.g. expanded 196 DIPs) pushes badge to notch_h + 6 = 202
    let (_, by_tall) = compute_badge_position(mon, 960, 196.0, 1.0, 0, 260, 26);
    assert_eq!(by_tall, 202);

    assert_eq!(format_viewers_text(&[]), "Waiting for viewers…");
    assert_eq!(format_viewers_text(&["Bob".to_string()]), "Bob is watching");
    assert_eq!(
        format_viewers_text(&["Bob".to_string(), "Sue".to_string()]),
        "2 watching"
    );

    // Clicking "Stop" triggers StreamHooks::stop_stream() and closes badge
    let stop_btn = {
        let sc = reg.engine.scene(SurfaceRole::StreamBadge).unwrap();
        find_text_node_in(sc, sc.root, "Stop").expect("Stop button on StreamBadge")
    };
    click_node(
        &mut reg,
        ev_loop.session_mut(),
        SurfaceRole::StreamBadge,
        stop_btn,
        2.0,
    );
    assert_eq!(stop_calls.load(Ordering::SeqCst), 1);
    assert!(reg.stream_badge.is_none());
}

// ---------------------------------------------------------------------------
// 10. NotchCommand Alias Routing & Collapse
// ---------------------------------------------------------------------------

#[test]
fn notch_command_alias_normalization_and_collapse_routing() {
    let _ro = ReadOnlySettingsGuard::new();
    assert_eq!(normalize_hub_page("settings"), "general");
    assert_eq!(normalize_hub_page("friends"), "chat");
    assert_eq!(normalize_hub_page("messages"), "popouts");
    assert_eq!(normalize_hub_page("quiet"), "privacy");
    assert_eq!(normalize_hub_page("big_clock"), "start");
    assert_eq!(normalize_hub_page("unknown_xyz"), "general");

    let (mut ev_loop, mut reg, _, _) =
        make_tracked_env(AppSettings::default(), PlatformServices::none());
    reg.state.inputs.hovered = true;
    reg.notch.as_mut().unwrap().hovered = true;

    // Context menu selection "custom_quiet" -> NotchCommand::OpenHubPage("quiet") -> "privacy" + collapses notch
    reg.handle_event(
        ev_loop.session_mut(),
        HostEvent::MenuSelected {
            role: SurfaceRole::OverlayNotch,
            id: "custom_quiet".to_string(),
        },
        1.0,
    );
    assert!(!reg.state.inputs.hovered, "OpenHubPage must collapse open notch");
    assert_eq!(reg.hub.as_ref().unwrap().current_page, "privacy");

    // NotifyAction::OpenUpdater -> opens Hub at "updates"
    reg.notch
        .as_mut()
        .unwrap()
        .notify
        .push_action(NotifyAction::OpenUpdater);
    reg.step_frame_with_session(Some(ev_loop.session_mut()), 1.1);
    assert_eq!(reg.hub.as_ref().unwrap().current_page, "updates");

    // MenuSelected("custom_start") -> NotchCommand::OpenHubPage("start") -> collapses notch & navigates existing Hub
    reg.state.inputs.hovered = true;
    reg.notch.as_mut().unwrap().hovered = true;
    reg.handle_event(
        ev_loop.session_mut(),
        HostEvent::MenuSelected {
            role: SurfaceRole::OverlayNotch,
            id: "custom_start".to_string(),
        },
        1.2,
    );
    assert!(!reg.state.inputs.hovered);
    assert_eq!(reg.hub.as_ref().unwrap().current_page, "start");
}

// ---------------------------------------------------------------------------
// 11. CpuRenderer Offscreen PNG Verification Across All 4 M5a-4 Surfaces
// ---------------------------------------------------------------------------

#[test]
fn offscreen_png_render_all_4_m5a4_surfaces() {
    let _ro = ReadOnlySettingsGuard::new();
    let shot = make_capture_shot(64, 64, &[(10, 10, [255, 80, 40])]);
    let screen = Arc::new(MockScreen::new(Some(shot)));
    let mut platform = PlatformServices::none();
    platform.screen = Arc::clone(&screen) as Arc<dyn ScreenPlatform>;

    let (mut ev_loop, mut reg, _, _) = make_tracked_env(AppSettings::default(), platform);
    reg.stream = Box::new(MockStreamHooks::new(
        Arc::new(AtomicUsize::new(0)),
        Arc::new(AtomicUsize::new(0)),
    ));

    reg.open_settings(ev_loop.session_mut(), Some("design"))
        .unwrap();
    reg.trigger_color_picker(ev_loop.session_mut(), false)
        .unwrap();
    reg.open_stream_viewer(ev_loop.session_mut(), "Alice").unwrap();
    reg.open_stream_badge(ev_loop.session_mut()).unwrap();

    let valid_jpg = encode_test_jpeg(32, 24, [30, 180, 90]);
    reg.stream_viewer
        .as_mut()
        .unwrap()
        .submit_frame_sync(&valid_jpg, &mut reg.engine, 2.0)
        .unwrap();

    for (role, w, h) in [
        (SurfaceRole::HubWindow, 980, 716),
        (SurfaceRole::ColorPickerOverlay, 320, 200),
        (SurfaceRole::StreamViewer, 640, 420),
        (SurfaceRole::StreamBadge, 260, 26),
    ] {
        let png_bytes = render_role_png(&mut reg, role, w, h);
        assert!(
            png_bytes.starts_with(b"\x89PNG\r\n\x1a\n"),
            "{role:?} output must be a valid PNG"
        );
        let decoded = image::load_from_memory(&png_bytes).expect("decode rendered PNG");
        assert_eq!((decoded.width(), decoded.height()), (w, h));
        let rgba = decoded.to_rgba8();
        let non_zero_pixels = rgba.as_chunks::<4>().0.iter().filter(|p| p[3] > 0).count();
        assert!(
            non_zero_pixels > 0,
            "{role:?} rendered PNG must not be completely transparent"
        );
    }
}

// ---------------------------------------------------------------------------
// 12. Wave 1 Regression Tests (Major 2-3, Medium 4, Minor 4-7, Challenger Low 1)
// ---------------------------------------------------------------------------

#[test]
fn hub_settings_applied_gates_spring_bounce_on_bounce_flag() {
    let _ro = ReadOnlySettingsGuard::new();
    let _spring_guard = SPRING_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());

    let settings = AppSettings {
        bounce: false,
        bounce_level: 1.5,
        ..Default::default()
    };
    let (mut ev_loop, mut reg, _, _) = make_tracked_env(settings, PlatformServices::none());
    reg.open_settings(ev_loop.session_mut(), Some("popouts"))
        .unwrap();

    // Apply with bounce = false and bounce_level = 1.5 -> Spring::bounce() must be 0.0
    {
        let mut hub = reg.hub.take().unwrap();
        hub.switches.toggle_key(SettingKey::MutePopOuts, true, 1.0);
        hub.apply_changes(
            &mut reg.engine,
            &mut reg.state.settings,
            &reg.platform,
            1.1,
        );
        reg.hub = Some(hub);
    }
    reg.step_frame_with_session(Some(ev_loop.session_mut()), 1.2);
    assert!(!reg.state.settings.bounce);
    assert_eq!(reg.state.settings.bounce_level, 1.5);
    assert_eq!(
        Spring::bounce(),
        0.0,
        "Spring::bounce() must be 0.0 when settings.bounce is false"
    );

    // Enable bounce = true and Apply -> Spring::bounce() must equal bounce_level (1.5)
    reg.open_settings(ev_loop.session_mut(), Some("general"))
        .unwrap();
    {
        let mut hub = reg.hub.take().unwrap();
        hub.switches.toggle_key(SettingKey::Bounce, true, 1.3);
        hub.apply_changes(
            &mut reg.engine,
            &mut reg.state.settings,
            &reg.platform,
            1.4,
        );
        reg.hub = Some(hub);
    }
    reg.step_frame_with_session(Some(ev_loop.session_mut()), 1.5);
    assert!(reg.state.settings.bounce);
    assert_eq!(
        Spring::bounce(),
        1.5,
        "Spring::bounce() must equal bounce_level when settings.bounce is true"
    );

    // Disable bounce again -> returns to 0.0
    {
        let mut hub = reg.hub.take().unwrap();
        hub.switches.toggle_key(SettingKey::Bounce, true, 1.6);
        hub.apply_changes(
            &mut reg.engine,
            &mut reg.state.settings,
            &reg.platform,
            1.7,
        );
        reg.hub = Some(hub);
    }
    reg.step_frame_with_session(Some(ev_loop.session_mut()), 1.8);
    assert!(!reg.state.settings.bounce);
    assert_eq!(Spring::bounce(), 0.0);
}

fn find_text_input_nodes(scene: &Scene) -> Vec<NodeId> {
    scene
        .nodes
        .iter()
        .filter_map(|(id, node)| {
            (node.visible && matches!(node.kind, NodeKind::TextInput(_))).then_some(id)
        })
        .collect()
}

#[test]
fn modal_dialog_blocks_text_key_pointer_and_wheel_while_esc_and_buttons_work() {
    let _ro = ReadOnlySettingsGuard::new();
    let (mut ev_loop, mut reg, _, _) =
        make_tracked_env(AppSettings::default(), PlatformServices::none());
    reg.open_settings(ev_loop.session_mut(), Some("profile"))
        .unwrap();

    // Focus the Name TextInput and type "Alice"
    let name_input = {
        let sc = reg.engine.scene(SurfaceRole::HubWindow).unwrap();
        let inputs = find_text_input_nodes(sc);
        assert!(!inputs.is_empty(), "profile page must have Name TextInput");
        inputs[0]
    };
    let input_rect = reg
        .engine
        .scene(SurfaceRole::HubWindow)
        .unwrap()
        .nodes
        .get(name_input)
        .unwrap()
        .window_rect;
    let ix = f64::from(input_rect.x + input_rect.width * 0.5);
    let iy = f64::from(input_rect.y + input_rect.height * 0.5);

    reg.handle_event(
        ev_loop.session_mut(),
        HostEvent::PointerDown {
            role: SurfaceRole::HubWindow,
            x: ix,
            y: iy,
            button: PointerButton::Left,
            click_count: 1,
        },
        1.0,
    );
    reg.handle_event(
        ev_loop.session_mut(),
        HostEvent::PointerUp {
            role: SurfaceRole::HubWindow,
            x: ix,
            y: iy,
            button: PointerButton::Left,
        },
        1.01,
    );
    assert_eq!(
        reg.engine.scene(SurfaceRole::HubWindow).unwrap().focused_node,
        Some(name_input)
    );
    reg.handle_event(
        ev_loop.session_mut(),
        HostEvent::TextInput {
            role: SurfaceRole::HubWindow,
            text: "Alice".to_string(),
        },
        1.02,
    );
    assert!(reg
        .hub
        .as_ref()
        .unwrap()
        .has_unsaved_changes(&reg.state.settings, &reg.platform));

    // CloseRequested opens UnappliedClose modal and clears focus
    reg.handle_event(
        ev_loop.session_mut(),
        HostEvent::CloseRequested(SurfaceRole::HubWindow),
        1.1,
    );
    assert_eq!(
        reg.hub.as_ref().unwrap().dialog_open,
        Some(DialogKind::UnappliedClose)
    );
    assert_eq!(
        reg.engine.scene(SurfaceRole::HubWindow).unwrap().focused_node,
        None,
        "opening modal dialog must clear Scene focus"
    );

    // Send TextInput, KeyDown (Backspace + Enter), PointerDown/Up on Name input, and Wheel
    reg.handle_event(
        ev_loop.session_mut(),
        HostEvent::TextInput {
            role: SurfaceRole::HubWindow,
            text: "XYZ".to_string(),
        },
        1.11,
    );
    reg.handle_event(
        ev_loop.session_mut(),
        HostEvent::KeyDown {
            role: SurfaceRole::HubWindow,
            key: KeyCode::Backspace,
            modifiers: Modifiers::default(),
        },
        1.12,
    );
    reg.handle_event(
        ev_loop.session_mut(),
        HostEvent::KeyDown {
            role: SurfaceRole::HubWindow,
            key: KeyCode::Enter,
            modifiers: Modifiers::default(),
        },
        1.13,
    );
    reg.handle_event(
        ev_loop.session_mut(),
        HostEvent::PointerDown {
            role: SurfaceRole::HubWindow,
            x: ix,
            y: iy,
            button: PointerButton::Left,
            click_count: 1,
        },
        1.14,
    );
    reg.handle_event(
        ev_loop.session_mut(),
        HostEvent::PointerUp {
            role: SurfaceRole::HubWindow,
            x: ix,
            y: iy,
            button: PointerButton::Left,
        },
        1.15,
    );
    reg.handle_event(
        ev_loop.session_mut(),
        HostEvent::Wheel {
            role: SurfaceRole::HubWindow,
            x: ix,
            y: iy,
            dx: 0.0,
            dy: 40.0,
        },
        1.16,
    );

    {
        let sc = reg.engine.scene(SurfaceRole::HubWindow).unwrap();
        assert_eq!(sc.focused_node, None);
        if let NodeKind::TextInput(ti) = &sc.nodes.get(name_input).unwrap().kind {
            assert_eq!(
                ti.text, "Alice",
                "background TextInput must not be mutated while modal dialog is open"
            );
        } else {
            panic!("expected Name TextInput");
        }
    }
    assert_eq!(
        reg.hub.as_ref().unwrap().dialog_open,
        Some(DialogKind::UnappliedClose)
    );

    // Dialog buttons still work while modal is open ("Keep editing" dismisses dialog)
    let keep_btn = {
        let sc = reg.engine.scene(SurfaceRole::HubWindow).unwrap();
        find_text_node_in(sc, sc.root, "Keep editing").expect("Keep editing button")
    };
    click_node(
        &mut reg,
        ev_loop.session_mut(),
        SurfaceRole::HubWindow,
        keep_btn,
        1.2,
    );
    assert_eq!(reg.hub.as_ref().unwrap().dialog_open, None);
    assert!(reg.hub.is_some());

    // Also test ResetDefaults modal while #RRGGBB TextInput on DesignPage is focused -> Esc closes modal
    reg.open_settings(ev_loop.session_mut(), Some("design"))
        .unwrap();
    let hex_input = {
        let sc = reg.engine.scene(SurfaceRole::HubWindow).unwrap();
        let inputs = find_text_input_nodes(sc);
        assert!(!inputs.is_empty(), "design page must have #RRGGBB TextInput");
        inputs[0]
    };
    {
        let sc = reg.engine.scene_mut(SurfaceRole::HubWindow).unwrap();
        sc.set_focus(Some(hex_input));
    }
    reg.hub
        .as_mut()
        .unwrap()
        .show_reset_dialog(&mut reg.engine);
    assert_eq!(
        reg.hub.as_ref().unwrap().dialog_open,
        Some(DialogKind::ResetDefaults)
    );
    assert_eq!(
        reg.engine.scene(SurfaceRole::HubWindow).unwrap().focused_node,
        None
    );
    reg.handle_event(
        ev_loop.session_mut(),
        HostEvent::TextInput {
            role: SurfaceRole::HubWindow,
            text: "#123456".to_string(),
        },
        1.3,
    );
    reg.handle_event(
        ev_loop.session_mut(),
        HostEvent::KeyDown {
            role: SurfaceRole::HubWindow,
            key: KeyCode::Backspace,
            modifiers: Modifiers::default(),
        },
        1.31,
    );
    if let NodeKind::TextInput(ti) = &reg
        .engine
        .scene(SurfaceRole::HubWindow)
        .unwrap()
        .nodes
        .get(hex_input)
        .unwrap()
        .kind
    {
        assert!(
            ti.text.is_empty(),
            "hidden #RRGGBB input must stay unmodified during ResetDefaults dialog"
        );
    }
    reg.handle_event(
        ev_loop.session_mut(),
        HostEvent::KeyDown {
            role: SurfaceRole::HubWindow,
            key: KeyCode::Escape,
            modifiers: Modifiers::default(),
        },
        1.35,
    );
    assert_eq!(reg.hub.as_ref().unwrap().dialog_open, None);
    assert!(reg.hub.is_some());
}

#[test]
fn host_event_closed_cleans_up_hub_and_overlays_without_close_requested() {
    let _ro = ReadOnlySettingsGuard::new();
    let notch_plat = Arc::new(MockNotchWindowPlatform::new());
    let shot = make_capture_shot(64, 64, &[(1, 1, [255, 0, 0])]);
    let screen = Arc::new(MockScreen::new(Some(shot)));
    let mut platform = PlatformServices::none();
    platform.notch_window = Arc::clone(&notch_plat) as Arc<dyn NotchWindowPlatform>;
    platform.screen = Arc::clone(&screen) as Arc<dyn ScreenPlatform>;

    let (mut ev_loop, mut reg, _, _) = make_tracked_env(AppSettings::default(), platform);
    let player = make_tiny_gif_player();
    assert!(player.upload_current_frame(&mut reg.engine.textures).is_some());
    assert_eq!(player.uploaded_frame_count(), 1);
    let closed_count = Arc::new(AtomicUsize::new(0));
    reg.sharing = Box::new(MockSharingHooks {
        unread: 0,
        incoming: 0,
        active_share: false,
        closed_count: Arc::clone(&closed_count),
        pages_shown: Arc::new(Mutex::new(Vec::new())),
        players: vec![player.clone()],
    });
    let stop_calls = Arc::new(AtomicUsize::new(0));
    let viewer_closed = Arc::new(AtomicUsize::new(0));
    reg.stream = Box::new(MockStreamHooks::new(
        Arc::clone(&stop_calls),
        Arc::clone(&viewer_closed),
    ));

    // 1. Direct HostEvent::Closed(HubWindow) without prior CloseRequested
    reg.open_settings(ev_loop.session_mut(), Some("general"))
        .unwrap();
    // The notch's start-up frame has run (it sets up the memory timer) before the hub closes.
    reg.step_frame_with_session(Some(ev_loop.session_mut()), 0.9);
    let trim_before = notch_plat.trimmed.load(Ordering::SeqCst);
    reg.handle_event(
        ev_loop.session_mut(),
        HostEvent::Closed(SurfaceRole::HubWindow),
        1.0,
    );
    assert!(reg.hub.is_none());
    assert!(!reg.open_surfaces.contains_key(&SurfaceRole::HubWindow));
    assert!(reg.engine.scene(SurfaceRole::HubWindow).is_none());
    reg.step_frame_with_session(Some(ev_loop.session_mut()), 62.0);
    assert!(notch_plat.trimmed.load(Ordering::SeqCst) > trim_before);
    assert_eq!(player.uploaded_frame_count(), 0);
    assert_eq!(closed_count.load(Ordering::SeqCst), 1);

    // Reopening Hub afterward cleanly recreates the surface and controller
    reg.open_settings(ev_loop.session_mut(), Some("general"))
        .unwrap();
    assert!(reg.hub.is_some());
    assert!(reg.open_surfaces.contains_key(&SurfaceRole::HubWindow));

    // 2. Direct HostEvent::Closed(ColorPickerOverlay)
    reg.notch.as_mut().unwrap().tools.picking_color = true;
    reg.open_color_picker(ev_loop.session_mut()).unwrap();
    assert!(reg.color_picker.is_some());
    reg.handle_event(
        ev_loop.session_mut(),
        HostEvent::Closed(SurfaceRole::ColorPickerOverlay),
        1.1,
    );
    assert!(reg.color_picker.is_none());
    assert!(!reg.open_surfaces.contains_key(&SurfaceRole::ColorPickerOverlay));
    assert!(!reg.notch.as_ref().unwrap().tools.picking_color);

    // 3. Direct HostEvent::Closed(StreamViewer) & HostEvent::Closed(StreamBadge)
    reg.open_stream_viewer(ev_loop.session_mut(), "Bob").unwrap();
    reg.open_stream_badge(ev_loop.session_mut()).unwrap();
    assert!(reg.stream_viewer.is_some());
    assert!(reg.stream_badge.is_some());
    reg.handle_event(
        ev_loop.session_mut(),
        HostEvent::Closed(SurfaceRole::StreamViewer),
        1.2,
    );
    reg.handle_event(
        ev_loop.session_mut(),
        HostEvent::Closed(SurfaceRole::StreamBadge),
        1.3,
    );
    assert!(reg.stream_viewer.is_none());
    assert!(!reg.open_surfaces.contains_key(&SurfaceRole::StreamViewer));
    assert_eq!(viewer_closed.load(Ordering::SeqCst), 1);
    assert!(reg.stream_badge.is_none());
    assert!(!reg.open_surfaces.contains_key(&SurfaceRole::StreamBadge));
}

#[test]
fn minor_cleanups_me_card_start_sync_badge_cache_updates_guard_and_isolated_render() {
    let _ro = ReadOnlySettingsGuard::new();
    let _spring_guard = SPRING_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());

    // Minor 4: refresh_me_card updates MeCard avatar background color and initials
    let initial = AppSettings {
        clipboard_history: false,
        beam: false,
        ..Default::default()
    };
    let (mut ev_loop, mut reg, log, _) = make_tracked_env(initial, PlatformServices::none());
    reg.open_settings(ev_loop.session_mut(), Some("profile"))
        .unwrap();
    {
        let sc = reg.engine.scene(SurfaceRole::HubWindow).unwrap();
        assert!(find_text_node_in(sc, sc.root, "JD").is_none());
    }
    reg.state.settings.profile_name = Some("Jane Doe".to_string());
    reg.state.settings.profile_status = Some("Shipping".to_string());
    reg.state.settings.profile_color = Some("#30D158".to_string());
    reg.hub
        .as_mut()
        .unwrap()
        .refresh_me_card(&mut reg.engine, &reg.state.settings);
    {
        let sc = reg.engine.scene(SurfaceRole::HubWindow).unwrap();
        let initials_node = find_text_node_in(sc, sc.root, "JD")
            .expect("refresh_me_card must update MeCard initials to JD");
        let face_id = sc.nodes.get(initials_node).unwrap().parent.unwrap();
        match &sc.nodes.get(face_id).unwrap().kind {
            NodeKind::Container {
                bg: Some(Brush::Solid(c)),
                ..
            } => assert_eq!(*c, Color32(0xFF30_D158)),
            _ => panic!("unexpected MeCard face node"),
        }
    }

    // Minor 5: StartPage enabling Clipboard syncs into SwitchesState if not dirty,
    // while preserving an already-dirty switch draft.
    {
        let hub = reg.hub.as_mut().unwrap();
        // Make BeamInToolbar dirty before visiting StartPage
        hub.switches.toggle_key(SettingKey::BeamInToolbar, false, 1.0);
        assert_eq!(hub.switches.get_draft(SettingKey::ClipboardHistory), Some(false));
    }
    reg.open_settings(ev_loop.session_mut(), Some("start"))
        .unwrap();
    // Select Clipboard tool chip and click "Show Clipboard in tool bar"
    {
        let sp = reg.hub.as_mut().unwrap().start_page.as_mut().unwrap();
        sp.selected_tool = HomeLayout::CLIPBOARD.to_string();
        let sc = reg.engine.scene_mut(SurfaceRole::HubWindow).unwrap();
        let theme = HubTheme::from_look(Look::from_settings(&reg.state.settings));
        sp.refresh(sc, &theme, &reg.state.settings);
    }
    let show_clip_node = {
        let sc = reg.engine.scene(SurfaceRole::HubWindow).unwrap();
        find_text_node_in(sc, sc.root, "Show Clipboard in tool bar")
            .expect("Show Clipboard in tool bar checkbox")
    };
    click_node(
        &mut reg,
        ev_loop.session_mut(),
        SurfaceRole::HubWindow,
        show_clip_node,
        1.5,
    );
    assert!(reg.state.settings.clipboard_history);
    {
        let hub = reg.hub.as_ref().unwrap();
        assert_eq!(
            hub.switches.get_draft(SettingKey::ClipboardHistory),
            Some(true),
            "StartPage enabling clipboard_history must sync clean switch draft"
        );
        // BeamInToolbar was already dirty and untouched by Clipboard toggle, so its dirty draft stays
        assert!(hub.switches.has_changes(&reg.state.settings, false));
    }

    // Minor 7: UpdatesPageController::spawn_check / spawn_install with rt = None do not stick busy
    reg.open_settings(ev_loop.session_mut(), Some("updates"))
        .unwrap();
    {
        let disp = Arc::clone(&reg.dispatcher) as Arc<dyn UiDispatcher>;
        let up = reg.hub.as_mut().unwrap().updates_page.as_mut().unwrap();
        up.spawn_check(None, Arc::clone(&disp));
        assert!(!up.checking, "spawn_check(None) must not stay in checking=true");
        assert!(up.status_message.is_some());

        let rel = UpdateRelease {
            version: VersionTuple::new(9, 9, 9, 0),
            tag: "v9.9.9".to_string(),
            release_url: "https://example.invalid".to_string(),
            download_url: "https://example.invalid/Holm.zip".to_string(),
            size: 100,
            sha256: "0".repeat(64),
        };
        up.installing = true;
        up.spawn_install(rel, None, disp);
        assert!(
            !up.installing,
            "spawn_install(None) must reset installing=false"
        );
        assert!(up.status_message.is_some());
    }

    // Minor 6: reposition_stream_badge caches last_badge_pos and skips redundant set_position calls
    reg.open_stream_badge(ev_loop.session_mut()).unwrap();
    let initial_pos_calls = log
        .lock()
        .unwrap()
        .position_set_counts
        .get(&SurfaceRole::StreamBadge)
        .copied()
        .unwrap_or(0);
    for i in 0..4 {
        reg.step_frame_with_session(Some(ev_loop.session_mut()), 2.0 + f64::from(i) * 0.016);
    }
    let after_idle_calls = log
        .lock()
        .unwrap()
        .position_set_counts
        .get(&SurfaceRole::StreamBadge)
        .copied()
        .unwrap_or(0);
    assert_eq!(
        after_idle_calls, initial_pos_calls,
        "reposition_stream_badge must not call set_position when coordinates are unchanged"
    );
    reg.state.settings.notch_position = Some(0.15);
    reg.step_frame_with_session(Some(ev_loop.session_mut()), 2.2);
    let after_move_calls = log
        .lock()
        .unwrap()
        .position_set_counts
        .get(&SurfaceRole::StreamBadge)
        .copied()
        .unwrap_or(0);
    assert_eq!(
        after_move_calls,
        initial_pos_calls + 1,
        "reposition_stream_badge must call set_position once when notch moves"
    );

    // Challenger Low 1: active OverlayNotch springs do NOT trigger redundant HubWindow renders
    // (outside December: then snow falls in the Holm window too and redraws it, as in C#).
    {
        let winter = &mut reg.notch.as_mut().unwrap().winter;
        winter.self_test_winter_now = Some(jiff::civil::date(2026, 6, 15).at(12, 0, 0, 0));
        winter.shared_scene = Default::default();
    }
    reg.open_settings(ev_loop.session_mut(), Some("general"))
        .unwrap();
    reg.step_frame_with_session(Some(ev_loop.session_mut()), 3.0);
    let hub_renders_before = reg.surface_render_count(SurfaceRole::HubWindow);
    let notch_renders_before = reg.surface_render_count(SurfaceRole::OverlayNotch);
    reg.engine.motion.h.retarget(220.0, 0.35, 0.85);
    for i in 1..=5 {
        reg.step_frame_with_session(Some(ev_loop.session_mut()), 3.0 + f64::from(i) * 0.016);
    }
    assert_eq!(
        reg.surface_render_count(SurfaceRole::HubWindow),
        hub_renders_before,
        "idle HubWindow must not re-render when only OverlayNotch spring is active"
    );
    assert_eq!(
        reg.surface_render_count(SurfaceRole::OverlayNotch),
        notch_renders_before + 5,
        "OverlayNotch must still render on every active notch motion frame"
    );
}

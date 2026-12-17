//! Comprehensive M5b-5 end-to-end cross-window integration & regression suite:
//! - Shared `AchievementBook` across `NotchWindow` (`VerityController::step` pet/feed) & `HubWindow`
//! - Held-back achievement queue while hovered/expanded, replayed & merged on collapse
//! - `HostEvent::ClipboardReady` + `MenuCommand::BeamClipboardText` respecting `ClipPrivacy`
//! - `PhoneShare` / `ShareView` target picking (`take_picked_targets` -> `send_to_share_target`),
//!   `CopyPhoneLink` real URL, `PhoneAnswer(accept)`, and `CancelShare`
//! - `NotifyCenterController` rich Task card: 3-button mapping, deduplication (`420` vs `490` px),
//!   progress bar, `GifPlayer` thumb (`TIMER_GIF_40MS`), `600ms` pointer accept-guard, and `TASK_AUTO_HIDE`
//! - `HubWindow` `Escape` closing `ChatExtras` overlay without closing Hub, then closing Hub on 2nd `Escape`
//! - `StreamViewer` / `StreamBadge` / `UpdateStreamMask` / `set_capture_area` / `configure_capture_exclusion`
//! - All settings saves (`DesignPage`, `UpdatesPage`, `ProfilePage`, Notch notes/reminders/notifications)
//!   preserving `FriendsService` state & notifying `SharingHooks` + `AccountHooks`
//! - Incoming Chat / GIF / Reaction / Wave / Add-back / Friend request / Removed callbacks +
//!   `4s` first-start Account offer & `WhichFriendCode` dialog flow
//! - `HOLM_SELFTEST` offline determinism (`closed.png`, `open.png`, `beam.png`, `account.png`, `hub.png`)

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use holm_core::diag::Diag;
use holm_core::layout::HomeLayout;
use holm_core::notify::ChatMessage;
use holm_core::settings::AppSettings;
use holm_core::sharing::{
    FriendActivity, FriendIdentity, FriendNote, FriendNoteKind, FriendNotes, ShareCode,
};
use holm_core::tools::achievements::AchievementBook;
use holm_core::tools::countdown::Countdown;
use holm_core::updates::{UpdateRelease, VersionTuple};
use holm_gif::GifDecoder;
use jiff::{SignedDuration, Timestamp};
use holm_platform::{
    ClipPrivacy, NativeWindow, NotificationSnapshot, PlatformServices, RemovableDrive, ScreenImage,
    ScreenPlatform, SystemNotification, UnixIdentityPlatform,
};
use holm_ui::{
    Color32, GifPlayer, KeyCode, Modifiers, NodeId, NodeKind, PointerButton, RenderBackend,
    Scene, SurfaceRole, TextStyle, TextTrimming,
};
use image::{ImageBuffer, Rgba};
use tempfile::TempDir;

use holm_app::host::headless::{HeadlessHostDriver, HeadlessSession};
use holm_app::host::{
    FilePickerOptions, HostBackendKind, HostClipboard, HostError, HostEvent, HostEventLoop,
    HostEventLoopDriver, HostSession, HostWaker, HostWindow, HostWindowSpec, MenuItemSpec,
    ScreenMonitorInfo,
};
use holm_app::selftest;
use holm_app::social::{SocialAccountHooks, SocialContext, SocialSharingHooks, SocialStreamHooks};
use holm_app::state::{NotchState, SocialCommand, timers};
use holm_app::windows::notch::notify_center::notify_timers;
use holm_app::windows::settings::DialogKind;
use holm_app::windows::settings::switches::SettingKey;
use holm_app::windows::{AppUiDispatcher, WindowRegistry};

struct EnvLockGuard {
    prev_data: Option<OsString>,
    prev_xdg: Option<OsString>,
    prev_ro: bool,
    _lock: MutexGuard<'static, ()>,
}

impl EnvLockGuard {
    fn set(dir: &Path) -> Self {
        let lock = Diag::test_env_lock()
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let prev_data = std::env::var_os("HOLM_DATA");
        let prev_xdg = std::env::var_os("XDG_RUNTIME_DIR");
        let prev_ro = AppSettings::is_read_only();
        AppSettings::set_read_only(false);

        let xdg_dir = dir.join("xdg_runtime");
        std::fs::create_dir_all(&xdg_dir).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&xdg_dir, std::fs::Permissions::from_mode(0o700)).unwrap();
        }

        unsafe {
            std::env::set_var("HOLM_DATA", dir);
            std::env::set_var("XDG_RUNTIME_DIR", &xdg_dir);
        }
        Self {
            prev_data,
            prev_xdg,
            prev_ro,
            _lock: lock,
        }
    }
}

impl Drop for EnvLockGuard {
    fn drop(&mut self) {
        AppSettings::set_read_only(self.prev_ro);
        unsafe {
            match self.prev_data.take() {
                Some(v) => std::env::set_var("HOLM_DATA", v),
                None => std::env::remove_var("HOLM_DATA"),
            }
            match self.prev_xdg.take() {
                Some(v) => std::env::set_var("XDG_RUNTIME_DIR", v),
                None => std::env::remove_var("XDG_RUNTIME_DIR"),
            }
        }
    }
}

struct CustomClipboard {
    text: Mutex<Option<String>>,
    privacy: Mutex<ClipPrivacy>,
}

impl Default for CustomClipboard {
    fn default() -> Self {
        Self {
            text: Mutex::new(None),
            privacy: Mutex::new(ClipPrivacy::Keep),
        }
    }
}

impl CustomClipboard {
    fn set(&self, text: Option<String>, privacy: ClipPrivacy) {
        *self.text.lock().unwrap() = text;
        *self.privacy.lock().unwrap() = privacy;
    }
}

impl HostClipboard for CustomClipboard {
    fn read_text(&self) -> Option<String> {
        self.text.lock().unwrap().clone()
    }
    fn set_text(&self, text: &str) -> bool {
        *self.text.lock().unwrap() = Some(text.to_string());
        *self.privacy.lock().unwrap() = ClipPrivacy::Keep;
        true
    }
    fn clear(&self) -> bool {
        *self.text.lock().unwrap() = None;
        true
    }
    fn read_privacy(&self) -> ClipPrivacy {
        *self.privacy.lock().unwrap()
    }
    fn read_image_bgra(&self) -> Option<ScreenImage> {
        None
    }
    fn set_image_bgra(&self, _: &ScreenImage) -> bool {
        false
    }
}

struct CustomHostSession {
    inner: HeadlessSession,
    clip: Arc<CustomClipboard>,
}

impl HostSession for CustomHostSession {
    fn waker(&self) -> holm_app::host::HostWaker {
        self.inner.waker()
    }
    fn monitors(&self) -> Vec<ScreenMonitorInfo> {
        self.inner.monitors()
    }
    fn create_window(&mut self, spec: HostWindowSpec) -> Result<NativeWindow, HostError> {
        self.inner.create_window(spec)
    }
    fn window(&self, role: SurfaceRole) -> Option<&dyn HostWindow> {
        self.inner.window(role)
    }
    fn window_mut(&mut self, role: SurfaceRole) -> Option<&mut dyn HostWindow> {
        self.inner.window_mut(role)
    }
    fn close_window(&mut self, role: SurfaceRole) {
        self.inner.close_window(role);
    }
    fn clipboard(&self) -> &dyn HostClipboard {
        &*self.clip
    }
    fn show_context_menu(
        &mut self,
        role: SurfaceRole,
        x: f64,
        y: f64,
        items: &[MenuItemSpec],
    ) -> bool {
        self.inner.show_context_menu(role, x, y, items)
    }
    fn open_files(&mut self, _: Option<SurfaceRole>, _: &FilePickerOptions, _: u64) {
        // The test answers with `HostEvent::FilesPicked`.
    }
    fn quit(&mut self) {
        self.inner.quit();
    }
}

struct CustomDriver {
    inner: HeadlessHostDriver,
    session: CustomHostSession,
}

impl CustomDriver {
    fn new() -> (Self, Arc<CustomClipboard>, Arc<Mutex<Vec<PathBuf>>>) {
        let base = HeadlessHostDriver::new();
        let clip = Arc::new(CustomClipboard::default());
        let picked = Arc::new(Mutex::new(Vec::new()));
        let sess = CustomHostSession {
            inner: HeadlessSession::new(base.waker()),
            clip: Arc::clone(&clip),
        };
        (
            Self {
                inner: base,
                session: sess,
            },
            clip,
            picked,
        )
    }
}

impl HostEventLoopDriver for CustomDriver {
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
        self.inner.waker()
    }
    fn wait_and_drain(&mut self, timeout: Option<Duration>, out: &mut Vec<HostEvent>) {
        self.inner.wait_and_drain(timeout, out);
    }
    fn should_quit(&self) -> bool {
        self.inner.should_quit()
    }
}

fn find_text_node_in(scene: &Scene, id: NodeId, target: &str) -> Option<NodeId> {
    let node = scene.nodes.get(id)?;
    if !node.visible {
        return None;
    }
    if let NodeKind::Text(ref td) = node.kind
        && td.text.contains(target)
    {
        return Some(id);
    }
    for &ch in &node.children {
        if let Some(found) = find_text_node_in(scene, ch, target) {
            return Some(found);
        }
    }
    None
}

fn click_node(
    reg: &mut WindowRegistry,
    session: &mut dyn HostSession,
    role: SurfaceRole,
    node_id: NodeId,
    now_s: f64,
) {
    let _ = reg.engine.render_surface(role);
    let (cx, cy) = {
        let sc = reg.engine.scene(role).expect("scene exists");
        let mut cur = Some(node_id);
        let mut clickable = None;
        while let Some(id) = cur {
            if let Some(n) = sc.nodes.get(id) {
                if n.handlers.on_click.is_some() {
                    clickable = Some(id);
                    break;
                }
                cur = n.parent;
            } else {
                break;
            }
        }
        let target = clickable.unwrap_or(node_id);
        let rect = sc.nodes.get(target).unwrap().window_rect;
        (
            f64::from(rect.x + rect.width * 0.5),
            f64::from(rect.y + rect.height * 0.5),
        )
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

struct LiveHarness {
    rt: tokio::runtime::Runtime,
    ev_loop: HostEventLoop,
    clip: Arc<CustomClipboard>,
    picked_paths: Arc<Mutex<Vec<PathBuf>>>,
    reg: WindowRegistry,
    social: Arc<SocialContext>,
}

fn setup_live_registry(
    dir: &Path,
    settings: AppSettings,
    platform_override: Option<PlatformServices>,
    start_hooks: bool,
) -> LiveHarness {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    let (driver, clip, picked) = CustomDriver::new();
    let mut ev_loop = HostEventLoop::new(Box::new(driver));
    let dispatcher = Arc::new(AppUiDispatcher::new(
        std::thread::current().id(),
        ev_loop.wake_queue(),
        ev_loop.waker(),
    ));
    let mut platform = platform_override.unwrap_or_else(PlatformServices::none);
    platform.identity = Arc::new(UnixIdentityPlatform::new(dir));

    let mut reg = WindowRegistry::new(
        RenderBackend::ForceCpu,
        platform,
        dispatcher,
        settings,
        0,
    );
    reg.set_runtime_handle(rt.handle().clone());
    reg.set_achievements(Arc::new(Mutex::new(AchievementBook::new(Some(
        dir.join("achievements.json"),
    )))));

    let ctx = reg.app_context();
    let social = SocialContext::new_in_folder(&ctx, Some(dir.to_path_buf()));
    reg.install_social_hooks(
        Box::new(SocialSharingHooks(Arc::clone(&social))),
        Box::new(SocialAccountHooks(Arc::clone(&social))),
        Box::new(SocialStreamHooks(Arc::clone(&social))),
        start_hooks,
    );
    reg.open_notch(ev_loop.session_mut()).unwrap();
    reg.step_frame_with_session(Some(ev_loop.session_mut()), 0.0);
    LiveHarness {
        rt,
        ev_loop,
        clip,
        picked_paths: picked,
        reg,
        social,
    }
}

#[test]
fn notch_and_hub_share_single_achievement_book_and_verity_step_saves() {
    let dir = TempDir::new().unwrap();
    let _env = EnvLockGuard::set(dir.path());
    let settings = AppSettings {
        achievement_popups: true,
        ..Default::default()
    };

    let LiveHarness {
        rt: _rt,
        mut ev_loop,
        mut reg,
        social,
        ..
    } = setup_live_registry(dir.path(), settings, None, false);

    // 1. Verify NotchWindow and SocialContext share the exact same AchievementBook Arc
    let notch_book_ptr = Arc::as_ptr(&reg.notch.as_ref().unwrap().achievements);
    let social_book_ptr = Arc::as_ptr(&social.achievements);
    assert_eq!(notch_book_ptr, social_book_ptr);

    // 2. Simulate petting and feeding Verity (VerityController::step resets flags!)
    {
        let notch = reg.notch.as_mut().unwrap();
        notch.verity.petted_flag.store(true, Ordering::Release);
        notch.verity.ate_flag.store(true, Ordering::Release);
    }
    reg.step_frame_with_session(Some(ev_loop.session_mut()), 0.1);

    // Her achievement comes with switching her on, not with each pet (C# `SwitchVerity`)
    assert_eq!(reg.achievements.lock().unwrap().value(AchievementBook::VERITY), 0);
    reg.open_settings(ev_loop.session_mut(), Some("general"))
        .unwrap();
    {
        let hub = reg.hub.as_mut().unwrap();
        hub.switches.toggle_key(SettingKey::ShowVerity, false, 0.105);
        hub.apply_changes(&mut reg.engine, &mut reg.state.settings, &reg.platform, 0.105);
    }
    reg.step_frame_with_session(Some(ev_loop.session_mut()), 0.11);

    // Verity achievement unlocked in shared book AND persisted on disk
    {
        let book = reg.achievements.lock().unwrap();
        assert!(book.value(AchievementBook::VERITY) >= 1);
    }
    let disk_settings = AppSettings::load_in(dir.path());
    assert!(
        disk_settings.verity_fed_at.is_some(),
        "verity.step save_settings must persist verity_fed_at via NotchCommand::SaveSettings"
    );

    // Achievement unlock popup is displayed as a Task banner ("Show" / "OK")
    reg.step_frame_with_session(Some(ev_loop.session_mut()), 0.12);
    let task = reg
        .notch
        .as_ref()
        .unwrap()
        .notify
        .task
        .as_ref()
        .expect("achievement Task banner must appear");
    assert_eq!(task.title, "Achievement unlocked");
    assert_eq!(task.primary_label.as_deref(), Some("Show"));
    assert_eq!(task.secondary_label.as_deref(), Some("OK"));

    // Open Hub Achievements page and confirm Verity achievement is visible as unlocked
    reg.open_settings(ev_loop.session_mut(), Some("achievements"))
        .unwrap();
    reg.step_frame_with_session(Some(ev_loop.session_mut()), 0.2);
    let hub_sc = reg.engine.scene(SurfaceRole::HubWindow).unwrap();
    assert!(
        find_text_node_in(hub_sc, hub_sc.root, "Verity").is_some(),
        "Hub AchievementsPage must display shared unlocked Verity achievement"
    );
}

#[test]
fn notch_collapse_flushes_held_back_achievement_task() {
    let dir = TempDir::new().unwrap();
    let _env = EnvLockGuard::set(dir.path());
    let settings = AppSettings {
        achievement_popups: true,
        ..Default::default()
    };

    let LiveHarness {
        rt: _rt,
        mut ev_loop,
        mut reg,
        social,
        ..
    } = setup_live_registry(dir.path(), settings, None, false);

    // Poll once so ui_attached == true
    reg.step_frame_with_session(Some(ev_loop.session_mut()), 0.05);

    // Hover & expand notch
    let enter_x = reg.notch.as_ref().unwrap().shape.window_width * 0.5;
    reg.handle_event(
        ev_loop.session_mut(),
        HostEvent::PointerEnter {
            role: SurfaceRole::OverlayNotch,
            x: enter_x,
            y: 12.0,
        },
        0.10,
    );
    reg.step_frame_with_session(Some(ev_loop.session_mut()), 0.30);
    assert_eq!(reg.state.notch_state, NotchState::Expanded);

    // Unlock an achievement while hovered/open -> must be held back, NOT popped immediately
    {
        let mut book = social.achievements.lock().unwrap();
        let unlocked = book.add(AchievementBook::COLORS, 10);
        assert!(!unlocked.is_empty());
    }
    reg.step_frame_with_session(Some(ev_loop.session_mut()), 0.35);
    assert!(!reg.notch.as_ref().unwrap().notify.is_task_active());
    assert_eq!(reg.notch.as_ref().unwrap().held_achievements.len(), 1);

    // Collapse notch via PointerLeave + 300ms collapse timer -> held-back achievement replays!
    reg.handle_event(
        ev_loop.session_mut(),
        HostEvent::PointerLeave(SurfaceRole::OverlayNotch),
        0.40,
    );
    reg.step_frame_with_session(Some(ev_loop.session_mut()), 0.80);
    assert_ne!(reg.state.notch_state, NotchState::Expanded);
    assert!(reg.notch.as_ref().unwrap().held_achievements.is_empty());
    assert!(
        reg.notch.as_ref().unwrap().notify.is_task_active(),
        "held-back achievement must show as Task banner upon notch collapse"
    );

    // Wait >= 600ms past accept-guard and settle springs, click "Show" -> opens Hub "achievements"
    for i in 1..=25 {
        reg.step_frame_with_session(Some(ev_loop.session_mut()), 0.80 + f64::from(i) * 0.03);
    }
    let show_btn = reg
        .notch
        .as_ref()
        .unwrap()
        .notify
        .nodes
        .unwrap()
        .task_primary_btn;
    click_node(
        &mut reg,
        ev_loop.session_mut(),
        SurfaceRole::OverlayNotch,
        show_btn,
        1.56,
    );
    reg.step_frame_with_session(Some(ev_loop.session_mut()), 1.60);
    assert_eq!(
        reg.hub.as_ref().map(|h| h.current_page.as_str()),
        Some("achievements")
    );
}

#[test]
fn clipboard_ready_respects_privacy_and_beams_when_allowed() {
    let dir = TempDir::new().unwrap();
    let _env = EnvLockGuard::set(dir.path());
    let settings = AppSettings {
        beam: true,
        beam_text: true,
        clear_passwords: true,
        ..Default::default()
    };

    let LiveHarness {
        rt: _rt,
        mut ev_loop,
        clip,
        mut reg,
        ..
    } = setup_live_registry(dir.path(), settings, None, false);

    let secret = ShareCode::new_secret();
    let code = ShareCode::format(&secret).unwrap();

    // 1. Private clipboard must be ignored for ShareCode detection & arm clipboard wipe
    clip.set(Some(code.clone()), ClipPrivacy::Private);
    reg.handle_event(ev_loop.session_mut(), HostEvent::ClipboardReady, 0.10);
    assert!(!reg.notch.as_ref().unwrap().notify.is_task_active());
    assert!(reg.notch.as_ref().unwrap().notify.clipboard_wipe.armed());

    // MenuCommand::BeamClipboardText with private clipboard must show privacy peek, NOT Share view
    reg.handle_event(
        ev_loop.session_mut(),
        HostEvent::MenuSelected {
            role: SurfaceRole::OverlayNotch,
            id: "beam_text".to_string(),
        },
        0.15,
    );
    assert!(!reg.sharing.has_active_share());
    assert!(reg.notch.as_ref().unwrap().notify.peek.is_some());

    // 2. Keep privacy with ShareCode triggers "Receive files?" Task banner
    clip.set(Some(code), ClipPrivacy::Keep);
    reg.handle_event(ev_loop.session_mut(), HostEvent::ClipboardReady, 0.25);
    assert!(!reg.notch.as_ref().unwrap().notify.clipboard_wipe.armed());
    let task = reg
        .notch
        .as_ref()
        .unwrap()
        .notify
        .task
        .as_ref()
        .expect("Keep ShareCode clipboard must trigger Receive Task");
    assert_eq!(task.title, "Receive files?");

    // 3. MenuCommand::BeamClipboardText with Keep text activates Share view via BeamText
    clip.set(Some("Hello from M5b-5!".to_string()), ClipPrivacy::Keep);
    reg.handle_event(
        ev_loop.session_mut(),
        HostEvent::MenuSelected {
            role: SurfaceRole::OverlayNotch,
            id: "beam_text".to_string(),
        },
        0.40,
    );
    assert!(reg.sharing.has_active_share());
    assert_eq!(
        reg.sharing.share_state().unwrap().title,
        "Send the copied text"
    );
    reg.sharing.cancel_share();
    assert!(!reg.sharing.has_active_share());
}

#[test]
fn beam_phone_share_and_cancel_roundtrip() {
    let dir = TempDir::new().unwrap();
    let _env = EnvLockGuard::set(dir.path());
    let settings = AppSettings {
        beam: true,
        ..Default::default()
    };

    let LiveHarness {
        rt,
        mut ev_loop,
        clip,
        mut reg,
        social,
        ..
    } = setup_live_registry(dir.path(), settings, None, false);

    // 1. Drop a real file -> Share view syncs targets -> picking "shelf" adds to shelf & saves
    let sample = dir.path().join("report.txt");
    std::fs::write(&sample, b"beam content").unwrap();
    reg.handle_event(
        ev_loop.session_mut(),
        HostEvent::Drop {
            role: SurfaceRole::OverlayNotch,
            x: 200.0,
            y: 40.0,
            paths: vec![sample.clone()],
        },
        0.10,
    );
    for i in 1..=25 {
        reg.step_frame_with_session(Some(ev_loop.session_mut()), 0.10 + f64::from(i) * 0.025);
    }
    assert_eq!(reg.state.notch_state, NotchState::Share);

    let shelf_btn = {
        let sc = reg.engine.scene(SurfaceRole::OverlayNotch).unwrap();
        let share_view = reg.notch.as_ref().unwrap().views.extra.unwrap().share_view;
        find_text_node_in(sc, share_view, "Shelf").expect("Shelf chip in ShareView")
    };
    click_node(
        &mut reg,
        ev_loop.session_mut(),
        SurfaceRole::OverlayNotch,
        shelf_btn,
        0.74,
    );
    reg.step_frame_with_session(Some(ev_loop.session_mut()), 0.76);
    assert!(!reg.sharing.has_active_share());
    assert_eq!(
        reg.state.settings.shelf,
        vec![sample.to_string_lossy().into_owned()]
    );
    assert_eq!(
        AppSettings::load_in(dir.path()).shelf,
        vec![sample.to_string_lossy().into_owned()]
    );

    // 2. CancelShare clears dragging_files AND active share
    reg.notch.as_mut().unwrap().dragging_files = true;
    reg.sharing.handle_dropped_paths(&[sample]);
    for i in 1..=25 {
        reg.step_frame_with_session(Some(ev_loop.session_mut()), 0.76 + f64::from(i) * 0.025);
    }
    let cancel_btn = {
        let sc = reg.engine.scene(SurfaceRole::OverlayNotch).unwrap();
        let share_view = reg.notch.as_ref().unwrap().views.extra.unwrap().share_view;
        sc.nodes
            .get(share_view)
            .unwrap()
            .children
            .last()
            .copied()
            .expect("Share Cancel button")
    };
    click_node(
        &mut reg,
        ev_loop.session_mut(),
        SurfaceRole::OverlayNotch,
        cancel_btn,
        1.40,
    );
    reg.step_frame_with_session(Some(ev_loop.session_mut()), 1.42);
    assert!(!reg.notch.as_ref().unwrap().dragging_files);
    assert!(!reg.sharing.has_active_share());

    // 3. PhoneShare: start_phone_receive -> PhoneView shows real URL -> Copy link copies real URL
    {
        let _rt_guard = rt.enter();
        unsafe {
            std::env::set_var("HOLM_DEV_LAN", "127.0.0.1");
        }
        reg.sharing.start_phone_receive();
        unsafe {
            std::env::remove_var("HOLM_DEV_LAN");
        }
    }
    let mut t = 1.44;
    for _ in 0..20 {
        t += 0.025;
        reg.step_frame_with_session(Some(ev_loop.session_mut()), t);
        if reg.sharing.has_pending_phone() {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    for _ in 0..25 {
        t += 0.025;
        reg.step_frame_with_session(Some(ev_loop.session_mut()), t);
    }
    let phone_snap = reg.sharing.phone_state().expect("phone state");
    assert!(phone_snap.visible);
    let expected_url = phone_snap.url.clone().expect("real PhoneShare URL");
    assert_ne!(expected_url, "https://holm.local/beam");
    assert!(expected_url.starts_with("http://127.0.0.1:"));

    let copy_btn = reg
        .notch
        .as_ref()
        .unwrap()
        .views
        .extra
        .unwrap()
        .phone_copy_btn;
    t += 0.02;
    click_node(
        &mut reg,
        ev_loop.session_mut(),
        SurfaceRole::OverlayNotch,
        copy_btn,
        t,
    );
    t += 0.03;
    reg.step_frame_with_session(Some(ev_loop.session_mut()), t);
    assert_eq!(clip.read_text().as_deref(), Some(expected_url.as_str()));

    // Stop phone cleanly
    reg.sharing.stop_phone();
    let _ = social;
}

#[test]
fn task_card_buttons_dedup_progress_gif_and_accept_guard() {
    let dir = TempDir::new().unwrap();
    let _env = EnvLockGuard::set(dir.path());
    let settings = AppSettings {
        chat_popups: true,
        animations: true,
        ..Default::default()
    };

    let LiveHarness {
        rt: _rt,
        mut ev_loop,
        mut reg,
        social,
        ..
    } = setup_live_registry(dir.path(), settings, None, false);

    // 1. Deduplication: primary == extra ("Accept") hides extra_btn & keeps width 420px
    social.push_command(SocialCommand::ShowTask {
        tag: "dedup-1".to_string(),
        title: "Incoming".to_string(),
        detail: "1 file".to_string(),
        extra_label: Some("Accept".to_string()),
        primary_label: Some("Accept".to_string()),
        secondary_label: Some("Decline".to_string()),
        auto_hide_s: None,
    });
    reg.step_frame_with_session(Some(ev_loop.session_mut()), 0.10);
    assert_eq!(reg.state.notch_state, NotchState::Task);
    assert!(!reg.state.inputs.task_extra_visible);
    assert_eq!(reg.notch.as_ref().unwrap().last_resolved.width, 420.0);

    // 2. Progress bar parsing on send-1 ("50%")
    social.push_command(SocialCommand::ShowTask {
        tag: "send-1".to_string(),
        title: "Sending…".to_string(),
        detail: "doc.pdf · 50%".to_string(),
        extra_label: Some("Cancel".to_string()),
        primary_label: None,
        secondary_label: Some("Cancel".to_string()),
        auto_hide_s: None,
    });
    reg.step_frame_with_session(Some(ev_loop.session_mut()), 0.20);
    {
        let notch = reg.notch.as_ref().unwrap();
        let t = notch.notify.task.as_ref().unwrap();
        assert_eq!(t.progress, Some(0.5));
        assert!(t.extra_label.is_none());
        let sc = reg.engine.scene(SurfaceRole::OverlayNotch).unwrap();
        let nodes = notch.notify.nodes.unwrap();
        assert!(sc.nodes.get(nodes.task_progress_track).unwrap().visible);
        assert_eq!(
            sc.nodes.get(nodes.task_progress_fill).unwrap().style.size.width,
            taffy::prelude::length(80.0)
        );
    }

    // 3. 3-button chat task with distinct extra ("Reply" / "👍" / "❤️") -> 490px + 600ms guard
    let mut alice = FriendIdentity::create("Alice", None).unwrap().as_friend();
    alice.key = "k_alice".to_string();
    social.friends.replace_friends(vec![alice]);
    reg.step_frame_with_session(Some(ev_loop.session_mut()), 0.25);
    reg.notch.as_mut().unwrap().notify.hide_task();

    social.push_command(SocialCommand::ShowTask {
        tag: "chat-msg:k_alice:m1".to_string(),
        title: "Alice".to_string(),
        detail: "Hello there!".to_string(),
        extra_label: Some("❤️".to_string()),
        primary_label: Some("Reply".to_string()),
        secondary_label: Some("👍".to_string()),
        auto_hide_s: Some(10.0),
    });
    reg.step_frame_with_session(Some(ev_loop.session_mut()), 1.0);
    assert!(reg.state.inputs.task_extra_visible);
    assert_eq!(reg.notch.as_ref().unwrap().last_resolved.width, 490.0);

    // Click primary ("Reply") BEFORE 600ms (at t=1.2s) -> ignored by pointer accept-guard!
    let primary_btn = reg
        .notch
        .as_ref()
        .unwrap()
        .notify
        .nodes
        .unwrap()
        .task_primary_btn;
    click_node(
        &mut reg,
        ev_loop.session_mut(),
        SurfaceRole::OverlayNotch,
        primary_btn,
        1.2,
    );
    reg.step_frame_with_session(Some(ev_loop.session_mut()), 1.25);
    assert!(reg.hub.is_none(), "click <600ms must be ignored");
    assert!(reg.notch.as_ref().unwrap().notify.is_task_active());

    // Click primary ("Reply") AFTER 600ms (at t=1.7s) -> opens Hub "chat" and hides task!
    click_node(
        &mut reg,
        ev_loop.session_mut(),
        SurfaceRole::OverlayNotch,
        primary_btn,
        1.7,
    );
    reg.step_frame_with_session(Some(ev_loop.session_mut()), 1.75);
    assert_eq!(
        reg.hub.as_ref().map(|h| h.current_page.as_str()),
        Some("chat")
    );
    assert!(!reg.notch.as_ref().unwrap().notify.is_task_active());

    // 4. Task auto-hide expires via TASK_AUTO_HIDE timer (unless hovered)
    social.push_command(SocialCommand::ShowTask {
        tag: "auto-1".to_string(),
        title: "Auto hide".to_string(),
        detail: "Temporary".to_string(),
        extra_label: None,
        primary_label: None,
        secondary_label: Some("OK".to_string()),
        auto_hide_s: Some(2.0),
    });
    reg.step_frame_with_session(Some(ev_loop.session_mut()), 2.0);
    assert!(reg.notch.as_ref().unwrap().notify.is_task_active());
    assert!(
        reg.engine
            .motion
            .timers
            .get(&notify_timers::TASK_AUTO_HIDE)
            .is_some_and(|t| t.enabled)
    );

    reg.step_frame_with_session(Some(ev_loop.session_mut()), 4.5);
    assert!(!reg.notch.as_ref().unwrap().notify.is_task_active());

    // 5. GIF thumb mounts GifPlayer & enables TIMER_GIF_40MS
    let gif_bytes: &[u8] = &[
        b'G', b'I', b'F', b'8', b'9', b'a', 1, 0, 1, 0, 0x80, 0, 0, 0xFF, 0, 0, 0, 0xFF, 0,
        0x21, 0xFF, 0x0B, b'N', b'E', b'T', b'S', b'C', b'A', b'P', b'E', b'2', b'.', b'0', 3, 1,
        0, 0, 0, 0x21, 0xF9, 4, 0x04, 5, 0, 0, 0, 0x2C, 0, 0, 0, 0, 1, 0, 1, 0, 0, 2, 2, 0x44,
        0x01, 0, 0x21, 0xF9, 4, 0x04, 5, 0, 0, 0, 0x2C, 0, 0, 0, 0, 1, 0, 1, 0, 0, 2, 2, 0x4C,
        0x01, 0, 0x3B,
    ];
    let anim = Arc::new(GifDecoder::decode(gif_bytes, 64, 16).unwrap());
    let player = GifPlayer::new(34.0, 34.0, 17.0, Color32::BLACK, Color32::WHITE);
    player.set_animation(Some(anim), 5000);
    reg.notch.as_mut().unwrap().notify.show_task_card(
        "chat-gif:k_alice:m2:https://media.giphy.com/media/abc/giphy.gif",
        "Alice",
        "Sent a GIF",
        Some("Reply"),
        Some("👍"),
        Some("❤️"),
        None,
        Some(player.clone()),
        Some("https://media.giphy.com/media/abc/giphy.gif"),
        Some('\u{E8BD}'),
        Some(10.0),
        5.0,
        &mut reg.engine.motion,
        Arc::new(|_, _| {}),
    );
    reg.apply_notch_state(Some(ev_loop.session_mut()), false, 5.0);
    assert!(reg.notch.as_ref().unwrap().notify.has_task_gif());
    assert!(
        reg.engine
            .motion
            .timers
            .get(&timers::TIMER_GIF_40MS)
            .is_some_and(|t| t.enabled)
    );
    reg.step_frame_with_session(Some(ev_loop.session_mut()), 5.08);
    assert_eq!(player.current_frame_index(), 1);
}

#[test]
fn hub_escape_closes_chat_extras_without_closing_hub() {
    let dir = TempDir::new().unwrap();
    let _env = EnvLockGuard::set(dir.path());
    let LiveHarness {
        rt: _rt,
        mut ev_loop,
        mut reg,
        social,
        ..
    } = setup_live_registry(dir.path(), AppSettings::default(), None, false);

    let mut bob = FriendIdentity::create("Bob", None).unwrap().as_friend();
    bob.key = "k_bob".to_string();
    social.friends.replace_friends(vec![bob.clone()]);

    reg.sharing.open_chat(Some("k_bob"));
    reg.step_frame_with_session(Some(ev_loop.session_mut()), 0.1);

    // Open GifPicker overlay from composer's "GIF" chip
    let gif_chip = {
        let sc = reg.engine.scene(SurfaceRole::HubWindow).unwrap();
        find_text_node_in(sc, sc.root, "GIF").expect("chat composer GIF chip")
    };
    click_node(
        &mut reg,
        ev_loop.session_mut(),
        SurfaceRole::HubWindow,
        gif_chip,
        0.2,
    );
    reg.step_frame_with_session(Some(ev_loop.session_mut()), 0.25);
    assert_eq!(
        social
            .chat_ui
            .lock()
            .unwrap()
            .controller()
            .unwrap()
            .overlay_kind(),
        "gif_picker"
    );

    // First Escape closes ChatExtras overlay ONLY — HubWindow stays open!
    reg.handle_event(
        ev_loop.session_mut(),
        HostEvent::KeyDown {
            role: SurfaceRole::HubWindow,
            key: KeyCode::Escape,
            modifiers: Modifiers::default(),
        },
        0.3,
    );
    reg.step_frame_with_session(Some(ev_loop.session_mut()), 0.35);
    assert!(reg.hub.is_some(), "Escape on ChatExtras must NOT close Hub");
    assert_eq!(
        social
            .chat_ui
            .lock()
            .unwrap()
            .controller()
            .unwrap()
            .overlay_kind(),
        "none"
    );

    // Second Escape closes HubWindow and arms the 60 s TIMER_TRIM_MEM
    reg.handle_event(
        ev_loop.session_mut(),
        HostEvent::KeyDown {
            role: SurfaceRole::HubWindow,
            key: KeyCode::Escape,
            modifiers: Modifiers::default(),
        },
        0.4,
    );
    reg.step_frame_with_session(Some(ev_loop.session_mut()), 0.45);
    assert!(reg.hub.is_none(), "second Escape must close Hub");
    assert!(
        reg.engine
            .motion
            .timers
            .get(&timers::TIMER_TRIM_MEM)
            .is_some_and(|t| t.enabled && (t.interval_s - 60.0).abs() < 1e-6)
    );
}

struct SpyExclusionScreen {
    hide_calls: Mutex<Vec<(NativeWindow, bool)>>,
    exclusion_succeeds: AtomicBool,
}

impl SpyExclusionScreen {
    fn new(exclusion_succeeds: bool) -> Self {
        Self {
            hide_calls: Mutex::new(Vec::new()),
            exclusion_succeeds: AtomicBool::new(exclusion_succeeds),
        }
    }
}

impl ScreenPlatform for SpyExclusionScreen {
    fn capture_async(
        &self,
        _: i32,
        _: i32,
        _: i32,
        _: i32,
    ) -> holm_platform::BoxFuture<'_, Option<ScreenImage>> {
        Box::pin(std::future::ready(None))
    }
    fn can_read_text(&self) -> bool {
        false
    }
    fn read_text_async(&self, _: &Path) -> holm_platform::BoxFuture<'_, Option<String>> {
        Box::pin(std::future::ready(None))
    }
    fn open_grabber(
        &self,
        _: i32,
        _: i32,
        _: i32,
        _: i32,
        _: i32,
        _: i32,
    ) -> Option<Box<dyn holm_platform::ScreenGrabber>> {
        None
    }
    fn hide_from_capture(&self, window: NativeWindow, hide: bool) -> bool {
        self.hide_calls.lock().unwrap().push((window, hide));
        self.exclusion_succeeds.load(Ordering::Acquire)
    }
}

#[test]
fn stream_viewer_badge_mask_and_capture_area() {
    let dir = TempDir::new().unwrap();
    let _env = EnvLockGuard::set(dir.path());
    let spy_screen = Arc::new(SpyExclusionScreen::new(true));
    let mut platform = PlatformServices::none();
    platform.screen = Arc::clone(&spy_screen) as Arc<dyn ScreenPlatform>;

    let LiveHarness {
        rt: _rt,
        mut ev_loop,
        mut reg,
        social,
        ..
    } = setup_live_registry(dir.path(), AppSettings::default(), Some(platform), false);

    // 1. OpenStreamViewer + OpenStreamBadge + UpdateStreamMask + StreamViewerEnded + CloseStreamBadge
    social.push_command(SocialCommand::OpenStreamViewer {
        friend_key: "k1".to_string(),
        friend_name: "Alice".to_string(),
        initials: Some("AL".to_string()),
        color_hex: Some("#30D158".to_string()),
    });
    social.push_command(SocialCommand::OpenStreamBadge);
    social.push_command(SocialCommand::UpdateStreamMask);
    reg.step_frame_with_session(Some(ev_loop.session_mut()), 0.1);
    assert!(reg.stream_viewer.is_some());
    assert!(reg.stream_badge.is_some());
    assert!(
        spy_screen
            .hide_calls
            .lock()
            .unwrap()
            .iter()
            .any(|&(_, hide)| hide)
    );

    // MonitorsChanged updates capture area without panicking
    reg.handle_event(
        ev_loop.session_mut(),
        HostEvent::MonitorsChanged(vec![ScreenMonitorInfo {
            id: "mon-2".to_string(),
            name: "Secondary".to_string(),
            bounds_px: holm_platform::HitRect::new(100, 50, 2560, 1440),
            work_area_px: holm_platform::HitRect::new(100, 50, 2560, 1400),
            scale: 1.0,
            is_primary: true,
        }]),
        0.2,
    );

    social.push_command(SocialCommand::StreamViewerEnded("Stream stopped".to_string()));
    social.push_command(SocialCommand::CloseStreamBadge);
    reg.step_frame_with_session(Some(ev_loop.session_mut()), 0.3);
    assert!(reg.stream_badge.is_none());
    assert!(
        spy_screen
            .hide_calls
            .lock()
            .unwrap()
            .iter()
            .any(|&(_, hide)| !hide)
    );
}

#[test]
fn settings_saves_profile_picture_and_account_dialogs_sync_end_to_end() {
    let dir = TempDir::new().unwrap();
    let _env = EnvLockGuard::set(dir.path());
    let LiveHarness {
        rt: _rt,
        mut ev_loop,
        picked_paths,
        mut reg,
        social,
        ..
    } = setup_live_registry(dir.path(), AppSettings::default(), None, false);

    let alice = FriendIdentity::create("Alice", None).unwrap().as_friend();
    social.friends.replace_friends(vec![alice.clone()]);

    // 1. UpdatesPage AutoUpdatesToggled preserves friends & syncs to SocialContext
    reg.open_settings(ev_loop.session_mut(), Some("updates"))
        .unwrap();
    reg.step_frame_with_session(Some(ev_loop.session_mut()), 0.1);
    let auto_lbl = {
        let sc = reg.engine.scene(SurfaceRole::HubWindow).unwrap();
        find_text_node_in(sc, sc.root, "Check for updates automatically")
            .expect("Auto updates toggle row")
    };
    let prev_auto = reg.state.settings.check_for_updates_automatically;
    click_node(
        &mut reg,
        ev_loop.session_mut(),
        SurfaceRole::HubWindow,
        auto_lbl,
        0.15,
    );
    reg.step_frame_with_session(Some(ev_loop.session_mut()), 0.2);
    assert_eq!(
        social.settings.lock().unwrap().check_for_updates_automatically,
        !prev_auto
    );
    assert_eq!(AppSettings::load_in(dir.path()).friends.len(), 1);

    // 2. ProfilePage PickProfilePicture + Apply awards PROFILE_PICTURE achievement
    let avatar_path = dir.path().join("avatar.png");
    let img = ImageBuffer::from_pixel(64, 64, Rgba([40u8, 120, 240, 255]));
    img.save(&avatar_path).unwrap();
    *picked_paths.lock().unwrap() = vec![avatar_path];

    reg.open_settings(ev_loop.session_mut(), Some("profile"))
        .unwrap();
    reg.step_frame_with_session(Some(ev_loop.session_mut()), 0.25);
    let choose_btn = {
        let sc = reg.engine.scene(SurfaceRole::HubWindow).unwrap();
        find_text_node_in(sc, sc.root, "Choose picture").expect("Choose picture button")
    };
    click_node(
        &mut reg,
        ev_loop.session_mut(),
        SurfaceRole::HubWindow,
        choose_btn,
        0.30,
    );
    reg.step_frame_with_session(Some(ev_loop.session_mut()), 0.33);
    let request = reg.state.file_picks.last_request();
    let paths = picked_paths.lock().unwrap().clone();
    reg.handle_event(
        ev_loop.session_mut(),
        HostEvent::FilesPicked { request, paths },
        0.34,
    );
    reg.step_frame_with_session(Some(ev_loop.session_mut()), 0.35);
    assert!(
        reg.hub
            .as_ref()
            .unwrap()
            .has_unsaved_changes(&reg.state.settings, &reg.platform)
    );
    reg.hub
        .as_mut()
        .unwrap()
        .apply_changes(&mut reg.engine, &mut reg.state.settings, &reg.platform, 0.4);
    reg.step_frame_with_session(Some(ev_loop.session_mut()), 0.45);
    assert!(reg.state.settings.profile_picture.is_some());
    assert_eq!(
        reg.achievements
            .lock()
            .unwrap()
            .value(AchievementBook::PROFILE_PICTURE),
        1
    );

    // 3. AccountCallbacks::on_identity_question -> OpenHubPage("profile") + WhichFriendCode dialog
    social.push_command(SocialCommand::OpenHubPage("profile".into()));
    social.push_command(SocialCommand::ShowHubDialog(
        holm_app::state::HubDialogRequest {
            kind_tag: "WhichFriendCode".to_string(),
            title: "Which friend code?".to_string(),
            message: String::new(),
            buttons: Vec::new(),
        },
    ));
    reg.step_frame_with_session(Some(ev_loop.session_mut()), 0.5);
    assert_eq!(
        reg.hub.as_ref().unwrap().dialog_open,
        Some(DialogKind::WhichFriendCode)
    );
}

#[test]
fn incoming_chat_gif_wave_friend_request_callbacks_drive_tasks_and_peeks() {
    let dir = TempDir::new().unwrap();
    let _env = EnvLockGuard::set(dir.path());
    let settings = AppSettings {
        chat_popups: true,
        waves: true,
        ..Default::default()
    };

    let LiveHarness {
        rt: _rt,
        mut ev_loop,
        mut reg,
        social,
        ..
    } = setup_live_registry(dir.path(), settings, None, false);

    let mut alice = FriendIdentity::create("Alice", None).unwrap().as_friend();
    alice.key = "k_alice".to_string();
    social.friends.replace_friends(vec![alice.clone()]);
    reg.step_frame_with_session(Some(ev_loop.session_mut()), 0.05);
    reg.notch.as_mut().unwrap().notify.hide_task();

    // 1. Incoming chat text -> 80-char truncated Task ("Reply" / quick[1] / quick[0])
    let long_msg = "x".repeat(95);
    let cbs = social.test_friends_callbacks();
    cbs.on_chat_received.as_ref().unwrap()(alice.clone(), "m-long".to_string(), long_msg, 1_700_000_001);
    reg.step_frame_with_session(Some(ev_loop.session_mut()), 0.1);
    {
        let t = reg.notch.as_ref().unwrap().notify.task.as_ref().unwrap();
        assert_eq!(t.title, "Alice");
        assert_eq!(t.detail.chars().count(), 80);
        assert!(t.detail.ends_with('…'));
        assert_eq!(t.primary_label.as_deref(), Some("Reply"));
    }

    // 2. Incoming GIF while task is already busy -> converts to ShowPeek ("Message from Alice")
    cbs.on_gif_received.as_ref().unwrap()(
        alice.clone(),
        "m-gif".to_string(),
        "https://media.giphy.com/media/abc123/giphy.gif".to_string(),
        1_700_000_002,
    );
    reg.step_frame_with_session(Some(ev_loop.session_mut()), 0.2);
    assert_eq!(
        reg.notch
            .as_ref()
            .unwrap()
            .notify
            .peek
            .as_ref()
            .map(|p| p.title.as_str()),
        Some("\u{E8BD} Message from Alice")
    );
    assert_eq!(
        reg.state.settings.recent_gifs.first().map(String::as_str),
        Some("https://media.giphy.com/media/abc123/giphy.gif")
    );

    // 3. Clear task -> incoming Wave shows "Alice waves at you" ("Wave back" / "OK")
    reg.notch.as_mut().unwrap().notify.hide_task();
    cbs.on_waved.as_ref().unwrap()(alice.clone());
    reg.step_frame_with_session(Some(ev_loop.session_mut()), 0.3);
    {
        let t = reg.notch.as_ref().unwrap().notify.task.as_ref().unwrap();
        assert_eq!(t.title, "Alice waves at you");
        assert_eq!(t.primary_label.as_deref(), Some("Wave back"));
        assert_eq!(t.secondary_label.as_deref(), Some("OK"));
    }

    // 4. Friend request -> cancelled -> HideTask + ShowPeek
    reg.notch.as_mut().unwrap().notify.hide_task();
    let bob = FriendIdentity::create("Bob", None).unwrap().as_friend();
    cbs.on_friend_requested.as_ref().unwrap()(bob.clone(), "req-99".to_string());
    reg.step_frame_with_session(Some(ev_loop.session_mut()), 0.4);
    assert_eq!(
        reg.notch.as_ref().unwrap().notify.task.as_ref().unwrap().title,
        "Bob wants to be your friend"
    );
    cbs.on_friend_request_cancelled.as_ref().unwrap()(bob.clone(), "req-99".to_string());
    reg.step_frame_with_session(Some(ev_loop.session_mut()), 0.5);
    assert!(!reg.notch.as_ref().unwrap().notify.is_task_active());
    assert!(
        reg.notch
            .as_ref()
            .unwrap()
            .notify
            .peek
            .as_ref()
            .unwrap()
            .title
            .contains("cancelled the friend request")
    );

    // 5. Removed us forgets chat & shows peek
    cbs.on_removed_us.as_ref().unwrap()(alice.clone());
    reg.step_frame_with_session(Some(ev_loop.session_mut()), 0.6);
    assert!(social.chats.lock().unwrap().with(&alice.key).is_empty());
}

#[test]
fn first_start_account_offer_fires_after_4s_when_not_selftest() {
    let dir = TempDir::new().unwrap();
    let _env = EnvLockGuard::set(dir.path());
    let settings = AppSettings {
        account_offered: false,
        ..Default::default()
    };

    let LiveHarness {
        rt,
        mut ev_loop,
        mut reg,
        social,
        ..
    } = setup_live_registry(dir.path(), settings, None, true);

    assert!(social.is_started());
    assert!(social.account.is_some());

    // Wait slightly over 4s for the first-start offer task to enqueue OpenHubPage("profile")
    let deadline = std::time::Instant::now() + Duration::from_secs(6);
    while std::time::Instant::now() < deadline {
        ev_loop.drain_wake_queue();
        reg.step_frame_with_session(Some(ev_loop.session_mut()), 4.5);
        if reg.hub.as_ref().is_some_and(|h| h.current_page == "profile") {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    assert_eq!(
        reg.hub.as_ref().map(|h| h.current_page.as_str()),
        Some("profile"),
        "4s first-start offer must open Hub profile/account page"
    );
    assert!(social.settings.lock().unwrap().account_offered);
    assert!(AppSettings::load_in(dir.path()).account_offered);

    reg.shutdown_services();
    drop(rt);
}

#[test]
fn selftest_offline_deterministic_account_beam_hub_with_social_attached() {
    let dir = TempDir::new().unwrap();
    let _env = EnvLockGuard::set(dir.path());
    let out_dir = dir.path().join("selftest_out");

    let mut ev_loop = HostEventLoop::new(Box::new(HeadlessHostDriver::new()));
    let dispatcher = Arc::new(AppUiDispatcher::new(
        std::thread::current().id(),
        ev_loop.wake_queue(),
        ev_loop.waker(),
    ));
    let mut reg = WindowRegistry::new(
        RenderBackend::ForceCpu,
        PlatformServices::none(),
        dispatcher,
        AppSettings::default(),
        0,
    );
    reg.set_backend_kind(HostBackendKind::Headless);
    reg.selftest_mode = true;

    let ctx = reg.app_context();
    assert!(ctx.selftest_mode);
    let social = SocialContext::new_in_folder(&ctx, Some(dir.path().to_path_buf()));
    reg.install_social_hooks(
        Box::new(SocialSharingHooks(Arc::clone(&social))),
        Box::new(SocialAccountHooks(Arc::clone(&social))),
        Box::new(SocialStreamHooks(Arc::clone(&social))),
        true,
    );

    let report = selftest::run_with_result(&mut ev_loop, &mut reg, &out_dir, Some("general"))
        .expect("selftest with SocialContext in selftest_mode must succeed");
    assert!(!social.is_started());
    assert!(!social.nearby.is_running());
    assert!(social.account.is_none());

    for name in ["closed.png", "open.png", "beam.png", "account.png", "hub.png", "report.txt"] {
        assert!(out_dir.join(name).is_file(), "missing {name}");
    }
    assert!(!report.report_text.is_empty());
}

#[test]
fn friend_request_cancelled_while_busy_does_not_kill_active_task() {
    let dir = TempDir::new().unwrap();
    let _env = EnvLockGuard::set(dir.path());
    let LiveHarness {
        rt: _rt,
        mut ev_loop,
        mut reg,
        social,
        ..
    } = setup_live_registry(dir.path(), AppSettings::default(), None, false);

    reg.step_frame_with_session(Some(ev_loop.session_mut()), 0.05);

    social.push_command(SocialCommand::ShowTask {
        tag: "send-1".to_string(),
        title: "Sending…".to_string(),
        detail: "doc.pdf · 50%".to_string(),
        extra_label: None,
        primary_label: None,
        secondary_label: Some("Cancel".to_string()),
        auto_hide_s: None,
    });
    reg.step_frame_with_session(Some(ev_loop.session_mut()), 0.10);
    assert_eq!(
        reg.notch
            .as_ref()
            .unwrap()
            .notify
            .task
            .as_ref()
            .map(|t| t.tag.as_str()),
        Some("send-1")
    );

    let mut bob = FriendIdentity::create("Bob", None).unwrap().as_friend();
    bob.key = "k_bob".to_string();
    let cbs = social.test_friends_callbacks();
    cbs.on_friend_requested.as_ref().unwrap()(bob.clone(), "req-busy-1".to_string());
    reg.step_frame_with_session(Some(ev_loop.session_mut()), 0.15);

    cbs.on_friend_request_cancelled.as_ref().unwrap()(bob, "req-busy-1".to_string());
    reg.step_frame_with_session(Some(ev_loop.session_mut()), 0.25);

    let notify = &reg.notch.as_ref().unwrap().notify;
    assert!(notify.is_task_active(), "active send-1 task must survive");
    assert_eq!(
        notify.task.as_ref().map(|t| t.tag.as_str()),
        Some("send-1")
    );
    assert!(
        notify
            .peek
            .as_ref()
            .is_some_and(|p| p.title.contains("cancelled the friend request"))
    );
}

#[test]
fn held_achievement_flushes_on_hover_without_expanding() {
    let dir = TempDir::new().unwrap();
    let _env = EnvLockGuard::set(dir.path());
    let settings = AppSettings {
        achievement_popups: true,
        ..Default::default()
    };
    let LiveHarness {
        rt: _rt,
        mut ev_loop,
        mut reg,
        social,
        ..
    } = setup_live_registry(dir.path(), settings, None, false);

    reg.step_frame_with_session(Some(ev_loop.session_mut()), 0.05);

    let enter_x = reg.notch.as_ref().unwrap().shape.window_width * 0.5;
    reg.handle_event(
        ev_loop.session_mut(),
        HostEvent::PointerEnter {
            role: SurfaceRole::OverlayNotch,
            x: enter_x,
            y: 12.0,
        },
        0.10,
    );

    {
        let mut book = social.achievements.lock().unwrap();
        let unlocked = book.add(AchievementBook::COLORS, 10);
        assert!(!unlocked.is_empty());
    }
    reg.step_frame_with_session(Some(ev_loop.session_mut()), 0.13);
    // Any state update inside the 140 ms hover delay (on Linux one came here) must not open it.
    reg.apply_notch_state(Some(ev_loop.session_mut()), false, 0.13);

    assert_ne!(reg.state.notch_state, NotchState::Expanded);
    assert!(!reg.notch.as_ref().unwrap().notify.is_task_active());
    assert_eq!(reg.notch.as_ref().unwrap().held_achievements.len(), 1);

    reg.handle_event(
        ev_loop.session_mut(),
        HostEvent::PointerLeave(SurfaceRole::OverlayNotch),
        0.16,
    );
    reg.step_frame_with_session(Some(ev_loop.session_mut()), 0.20);
    reg.step_frame_with_session(Some(ev_loop.session_mut()), 0.60);

    let notch = reg.notch.as_ref().unwrap();
    assert_ne!(reg.state.notch_state, NotchState::Expanded);
    assert!(notch.held_achievements.is_empty());
    assert!(notch.notify.is_task_active());
    assert_eq!(
        notch.notify.task.as_ref().map(|t| t.title.as_str()),
        Some("Achievement unlocked")
    );
}

#[test]
fn task_auto_hide_respects_pointer_enter_before_140ms() {
    let dir = TempDir::new().unwrap();
    let _env = EnvLockGuard::set(dir.path());
    let LiveHarness {
        rt: _rt,
        mut ev_loop,
        mut reg,
        social,
        ..
    } = setup_live_registry(dir.path(), AppSettings::default(), None, false);

    social.push_command(SocialCommand::ShowTask {
        tag: "auto-hover-1".to_string(),
        title: "Auto hide".to_string(),
        detail: "Temporary".to_string(),
        extra_label: None,
        primary_label: None,
        secondary_label: Some("OK".to_string()),
        auto_hide_s: Some(2.0),
    });
    reg.step_frame_with_session(Some(ev_loop.session_mut()), 1.0);
    assert!(reg.notch.as_ref().unwrap().notify.is_task_active());

    let enter_x = reg.notch.as_ref().unwrap().shape.window_width * 0.5;
    reg.handle_event(
        ev_loop.session_mut(),
        HostEvent::PointerEnter {
            role: SurfaceRole::OverlayNotch,
            x: enter_x,
            y: 12.0,
        },
        2.95,
    );
    assert!(reg.notch.as_ref().unwrap().notify.notch_hovered);

    reg.step_frame_with_session(Some(ev_loop.session_mut()), 3.01);
    {
        let notify = &reg.notch.as_ref().unwrap().notify;
        assert!(notify.is_task_active());
        assert!(notify.task.as_ref().unwrap().until_s.is_some_and(|u| u > 3.01));
    }

    reg.handle_event(
        ev_loop.session_mut(),
        HostEvent::PointerLeave(SurfaceRole::OverlayNotch),
        3.05,
    );
    assert!(!reg.notch.as_ref().unwrap().notify.notch_hovered);

    reg.step_frame_with_session(Some(ev_loop.session_mut()), 5.15);
    assert!(!reg.notch.as_ref().unwrap().notify.is_task_active());
}

#[test]
fn recent_gifs_preserved_across_same_frame_settings_applied() {
    let dir = TempDir::new().unwrap();
    let _env = EnvLockGuard::set(dir.path());
    let LiveHarness {
        rt: _rt,
        mut ev_loop,
        mut reg,
        social,
        ..
    } = setup_live_registry(dir.path(), AppSettings::default(), None, false);

    let mut alice = FriendIdentity::create("Alice", None).unwrap().as_friend();
    alice.key = "k_alice".to_string();
    social.friends.replace_friends(vec![alice.clone()]);

    reg.open_settings(ev_loop.session_mut(), Some("general"))
        .unwrap();
    reg.step_frame_with_session(Some(ev_loop.session_mut()), 0.10);

    let cbs = social.test_friends_callbacks();
    let gif_url = "https://media.giphy.com/media/RACE123/giphy.gif".to_string();
    cbs.on_gif_received.as_ref().unwrap()(alice, "m-race".to_string(), gif_url.clone(), 1_700_000_100);

    reg.hub
        .as_mut()
        .unwrap()
        .apply_changes(&mut reg.engine, &mut reg.state.settings, &reg.platform, 0.20);
    reg.step_frame_with_session(Some(ev_loop.session_mut()), 0.20);

    assert!(
        social
            .settings
            .lock()
            .unwrap()
            .recent_gifs
            .contains(&gif_url)
    );
    assert!(reg.state.settings.recent_gifs.contains(&gif_url));
    assert!(AppSettings::load_in(dir.path()).recent_gifs.contains(&gif_url));
}

#[test]
fn hub_reopen_preserves_stream_available_my_activity_add_back_and_retires_gifs() {
    let dir = TempDir::new().unwrap();
    let _env = EnvLockGuard::set(dir.path());
    let settings = AppSettings {
        beam: true,
        share_activity: true,
        show_verity: false,
        ..Default::default()
    };
    let LiveHarness {
        rt,
        mut ev_loop,
        mut reg,
        social,
        ..
    } = setup_live_registry(dir.path(), settings, None, false);

    let rt_guard = rt.enter();
    let alice_id = FriendIdentity::create("Alice", None).unwrap();
    let alice = alice_id.as_friend();
    let bob = FriendIdentity::create("Bob", None).unwrap().as_friend();
    social.friends.replace_friends(vec![alice]);
    let me_card = social.friends.ensure_me().unwrap().as_friend();

    let now_unix = Timestamp::now().as_second();
    let mut here = FriendNote::new(FriendNoteKind::Here, "Alice", now_unix);
    here.activity = FriendActivity::from(
        Some(FriendActivity::MUSIC),
        Some("Midnight City"),
        None,
        now_unix,
    );
    let sealed_here = FriendNotes::seal(&alice_id, &me_card, &here).unwrap();
    social
        .friends
        .handle_note_for_test("note-here-1", 0, &sealed_here);

    reg.notch.as_mut().unwrap().notify.countdown =
        Some(Countdown::new(SignedDuration::from_mins(5), Timestamp::now()).unwrap());
    let cbs = social.test_friends_callbacks();
    cbs.on_added_us.as_ref().unwrap()(bob);
    reg.step_frame_with_session(Some(ev_loop.session_mut()), 0.05);

    reg.open_settings(ev_loop.session_mut(), Some("activity"))
        .unwrap();
    reg.step_frame_with_session(Some(ev_loop.session_mut()), 0.10);
    {
        let sc = reg.engine.scene(SurfaceRole::HubWindow).unwrap();
        assert!(find_text_node_in(sc, sc.root, "Stream to").is_some());
        assert!(find_text_node_in(sc, sc.root, "Friends see:").is_some());
    }

    reg.close_surface(ev_loop.session_mut(), SurfaceRole::HubWindow);
    reg.step_frame_with_session(Some(ev_loop.session_mut()), 0.15);

    reg.open_settings(ev_loop.session_mut(), Some("activity"))
        .unwrap();
    reg.step_frame_with_session(Some(ev_loop.session_mut()), 0.20);
    {
        let sc = reg.engine.scene(SurfaceRole::HubWindow).unwrap();
        assert!(
            find_text_node_in(sc, sc.root, "Stream to").is_some(),
            "reopened ActivityPage must preserve stream_available"
        );
        assert!(
            find_text_node_in(sc, sc.root, "Friends see:").is_some(),
            "reopened ActivityPage must preserve my_activity"
        );
    }

    reg.open_settings(ev_loop.session_mut(), Some("add"))
        .unwrap();
    reg.step_frame_with_session(Some(ev_loop.session_mut()), 0.25);
    {
        let sc = reg.engine.scene(SurfaceRole::HubWindow).unwrap();
        assert!(
            find_text_node_in(sc, sc.root, "Add back").is_some(),
            "reopened AddFriendPage must preserve active_add_back_offers"
        );
    }

    let gif_bytes: &[u8] = &[
        b'G', b'I', b'F', b'8', b'9', b'a', 1, 0, 1, 0, 0x80, 0, 0, 0xFF, 0, 0, 0, 0xFF, 0,
        0x21, 0xFF, 0x0B, b'N', b'E', b'T', b'S', b'C', b'A', b'P', b'E', b'2', b'.', b'0', 3, 1,
        0, 0, 0, 0x21, 0xF9, 4, 0x04, 5, 0, 0, 0, 0x2C, 0, 0, 0, 0, 1, 0, 1, 0, 0, 2, 2, 0x44,
        0x01, 0, 0x21, 0xF9, 4, 0x04, 5, 0, 0, 0, 0x2C, 0, 0, 0, 0, 1, 0, 1, 0, 0, 2, 2, 0x4C,
        0x01, 0, 0x3B,
    ];
    let anim = Arc::new(GifDecoder::decode(gif_bytes, 64, 16).unwrap());
    let player = GifPlayer::new(34.0, 34.0, 17.0, Color32::BLACK, Color32::WHITE);
    player.set_animation(Some(anim), 5000);
    reg.notch.as_mut().unwrap().notify.show_task_card(
        "chat-gif:k_alice:m-retire:https://media.giphy.com/media/retire/giphy.gif",
        "Alice",
        "Sent a GIF",
        Some("Reply"),
        Some("👍"),
        None,
        None,
        Some(player.clone()),
        Some("https://media.giphy.com/media/retire/giphy.gif"),
        Some('\u{E8BD}'),
        Some(10.0),
        0.30,
        &mut reg.engine.motion,
        Arc::new(|_, _| {}),
    );
    reg.apply_notch_state(Some(ev_loop.session_mut()), false, 0.30);
    reg.step_frame_with_session(Some(ev_loop.session_mut()), 0.38);
    assert!(player.uploaded_frame_count() >= 1);

    social.push_command(SocialCommand::HideTask);
    reg.step_frame_with_session(Some(ev_loop.session_mut()), 0.42);
    assert_eq!(player.uploaded_frame_count(), 0);
    assert!(!reg.notch.as_ref().unwrap().notify.has_task_gif());

    social.friends.stop();
    reg.shutdown_services();
    drop(rt_guard);
    drop(rt);
}

#[test]
fn show_task_during_pinned_expanded_does_not_expire_unseen() {
    let dir = TempDir::new().unwrap();
    let _env = EnvLockGuard::set(dir.path());
    let settings = AppSettings {
        beam: true,
        beam_text: true,
        ..Default::default()
    };
    let LiveHarness {
        rt: _rt,
        mut ev_loop,
        clip,
        mut reg,
        social,
        ..
    } = setup_live_registry(dir.path(), settings, None, false);

    reg.step_frame_with_session(Some(ev_loop.session_mut()), 0.05);

    reg.notch.as_mut().unwrap().expanded_request = true;
    reg.apply_notch_state(Some(ev_loop.session_mut()), false, 0.10);
    assert_eq!(reg.state.notch_state, NotchState::Expanded);
    assert!(!reg.notch.as_ref().unwrap().hovered);

    social.push_command(SocialCommand::ShowTask {
        tag: "pinned-task-1".to_string(),
        title: "Friend request".to_string(),
        detail: "Want to connect?".to_string(),
        extra_label: None,
        primary_label: Some("Accept".to_string()),
        secondary_label: Some("Decline".to_string()),
        auto_hide_s: Some(1.5),
    });
    reg.step_frame_with_session(Some(ev_loop.session_mut()), 0.20);
    assert_eq!(reg.state.notch_state, NotchState::Expanded);
    assert!(reg.notch.as_ref().unwrap().notify.is_task_active());
    assert!(reg.notch.as_ref().unwrap().notify.notch_hovered);

    reg.step_frame_with_session(Some(ev_loop.session_mut()), 1.85);
    {
        let notify = &reg.notch.as_ref().unwrap().notify;
        assert!(
            notify.is_task_active(),
            "task arriving during pinned Expanded must not expire unseen"
        );
        assert!(notify.task.as_ref().unwrap().until_s.is_some_and(|u| u > 1.85));
    }

    reg.notch.as_mut().unwrap().expanded_request = false;
    reg.apply_notch_state(Some(ev_loop.session_mut()), false, 1.90);
    assert_eq!(reg.state.notch_state, NotchState::Task);
    assert_eq!(
        reg.notch
            .as_ref()
            .unwrap()
            .notify
            .task
            .as_ref()
            .map(|t| t.tag.as_str()),
        Some("pinned-task-1")
    );

    reg.notch.as_mut().unwrap().notify.hide_task();
    reg.notch.as_mut().unwrap().expanded_request = true;
    reg.apply_notch_state(Some(ev_loop.session_mut()), false, 1.95);
    clip.set(Some("Beam while open".to_string()), ClipPrivacy::Keep);
    reg.handle_event(
        ev_loop.session_mut(),
        HostEvent::MenuSelected {
            role: SurfaceRole::OverlayNotch,
            id: "beam_text".to_string(),
        },
        2.00,
    );
    assert!(!reg.notch.as_ref().unwrap().expanded_request);
    assert!(reg.sharing.has_active_share());
    reg.sharing.cancel_share();
    assert!(!reg.sharing.has_active_share());
}

#[test]
fn design_page_click_preserved_when_open_hub_page_queued_same_frame() {
    let dir = TempDir::new().unwrap();
    let _env = EnvLockGuard::set(dir.path());
    let LiveHarness {
        rt: _rt,
        mut ev_loop,
        mut reg,
        social,
        ..
    } = setup_live_registry(dir.path(), AppSettings::default(), None, false);

    reg.open_settings(ev_loop.session_mut(), Some("design"))
        .unwrap();
    reg.step_frame_with_session(Some(ev_loop.session_mut()), 0.10);
    assert_eq!(
        reg.hub.as_ref().map(|h| h.current_page.as_str()),
        Some("design")
    );

    // Resolve the clickable center of the "Frutiger Aero" design card without calling click_node,
    // because click_node's PointerUp runs step_frame_with_session immediately.
    let (cx, cy) = {
        let _ = reg.engine.render_surface(SurfaceRole::HubWindow);
        let sc = reg.engine.scene(SurfaceRole::HubWindow).unwrap();
        let label_id =
            find_text_node_in(sc, sc.root, "Frutiger Aero").expect("Frutiger Aero design card");
        let mut cur = Some(label_id);
        let mut clickable = None;
        while let Some(id) = cur {
            if let Some(n) = sc.nodes.get(id) {
                if n.handlers.on_click.is_some() {
                    clickable = Some(id);
                    break;
                }
                cur = n.parent;
            } else {
                break;
            }
        }
        let target = clickable.unwrap_or(label_id);
        let rect = sc.nodes.get(target).unwrap().window_rect;
        (
            f64::from(rect.x + rect.width * 0.5),
            f64::from(rect.y + rect.height * 0.5),
        )
    };

    // 1. PointerDown on "Frutiger Aero" (records pressed_path; does not fire on_click yet).
    reg.handle_event(
        ev_loop.session_mut(),
        HostEvent::PointerDown {
            role: SurfaceRole::HubWindow,
            x: cx,
            y: cy,
            button: PointerButton::Left,
            click_count: 1,
        },
        0.20,
    );

    // 2. Queue SocialCommand::OpenHubPage("account") before PointerUp triggers the same frame's
    //    step_frame_with_session (simulating a background social timer firing mid-click).
    social.push_command(SocialCommand::OpenHubPage("account".into()));

    // 3. PointerUp fires on_click (DesignPageEvent::PickDesign("aero")) and immediately runs
    //    step_frame_with_session with BOTH PickDesign("aero") and OpenHubPage("account") queued.
    reg.handle_event(
        ev_loop.session_mut(),
        HostEvent::PointerUp {
            role: SurfaceRole::HubWindow,
            x: cx,
            y: cy,
            button: PointerButton::Left,
        },
        0.21,
    );
    reg.step_frame_with_session(Some(ev_loop.session_mut()), 0.22);

    assert_eq!(reg.state.settings.design, "aero");
    assert_eq!(AppSettings::load_in(dir.path()).design, "aero");
    // normalize_hub_page("account") maps "account" -> "profile" (settings/mod.rs:52).
    assert_eq!(
        reg.hub.as_ref().map(|h| h.current_page.as_str()),
        Some("profile")
    );
}

#[test]
fn design_page_click_preserved_when_sync_settings_to_ui_queued_same_frame() {
    let dir = TempDir::new().unwrap();
    let _env = EnvLockGuard::set(dir.path());
    let initial = AppSettings {
        pause_for_calls: true,
        ai_usage: true,
        ..Default::default()
    };
    let LiveHarness {
        rt: _rt,
        mut ev_loop,
        mut reg,
        social,
        ..
    } = setup_live_registry(dir.path(), initial, None, false);

    // Seed social-owned fields (friends + recent_gifs) and drain replace_friends callbacks.
    let mut alice = FriendIdentity::create("Alice", None).unwrap().as_friend();
    alice.key = "k_alice_1d2".to_string();
    social.friends.replace_friends(vec![alice]);
    let gif_url = "https://media.giphy.com/media/SYNC1D2/giphy.gif".to_string();
    {
        let mut s = social.settings.lock().unwrap();
        s.recent_gifs.push(gif_url.clone());
        s.save_in(dir.path());
    }
    reg.step_frame_with_session(Some(ev_loop.session_mut()), 0.05);

    reg.open_settings(ev_loop.session_mut(), Some("design"))
        .unwrap();
    reg.step_frame_with_session(Some(ev_loop.session_mut()), 0.10);
    assert_eq!(
        reg.hub.as_ref().map(|h| h.current_page.as_str()),
        Some("design")
    );

    // Resolve clickable center of the "Paper" design tile (design.id == "paper", caps: false).
    let (cx, cy) = {
        let _ = reg.engine.render_surface(SurfaceRole::HubWindow);
        let sc = reg.engine.scene(SurfaceRole::HubWindow).unwrap();
        let label_id = find_text_node_in(sc, sc.root, "Paper").expect("Paper design card");
        let mut cur = Some(label_id);
        let mut clickable = None;
        while let Some(id) = cur {
            if let Some(n) = sc.nodes.get(id) {
                if n.handlers.on_click.is_some() {
                    clickable = Some(id);
                    break;
                }
                cur = n.parent;
            } else {
                break;
            }
        }
        let target = clickable.unwrap_or(label_id);
        let rect = sc.nodes.get(target).unwrap().window_rect;
        (
            f64::from(rect.x + rect.width * 0.5),
            f64::from(rect.y + rect.height * 0.5),
        )
    };

    // 1. PointerDown on "Paper" (does not fire on_click yet).
    reg.handle_event(
        ev_loop.session_mut(),
        HostEvent::PointerDown {
            role: SurfaceRole::HubWindow,
            x: cx,
            y: cy,
            button: PointerButton::Left,
            click_count: 1,
        },
        0.20,
    );

    // 2. Simulate AccountVault::applying_settings / on_profile_applied updating social.settings
    //    and disk (pause_for_calls = false, design = "") and queuing direct SyncSettingsToUi.
    let snap = {
        let mut s = social.settings.lock().unwrap();
        s.pause_for_calls = false;
        s.save_in(dir.path());
        s.clone()
    };
    assert_eq!(snap.design, "");
    assert!(!snap.pause_for_calls);
    social.push_command(SocialCommand::SyncSettingsToUi(Box::new(snap)));

    // 3. PointerUp fires DesignPageEvent::PickDesign("paper") and runs step_frame_with_session
    //    in the same frame as SyncSettingsToUi(snap).
    reg.handle_event(
        ev_loop.session_mut(),
        HostEvent::PointerUp {
            role: SurfaceRole::HubWindow,
            x: cx,
            y: cy,
            button: PointerButton::Left,
        },
        0.21,
    );
    reg.step_frame_with_session(Some(ev_loop.session_mut()), 0.22);

    assert_eq!(reg.hub.as_ref().map(|h| h.current_page.as_str()), Some("design"));
    assert!(reg.hub.as_ref().is_some_and(|h| h.design_page.is_some()));
    assert_eq!(reg.state.settings.design, "paper");
    assert!(!reg.state.settings.pause_for_calls);
    assert_eq!(social.settings.lock().unwrap().design, "paper");
    assert!(!social.settings.lock().unwrap().pause_for_calls);
    let mid_disk = AppSettings::load_in(dir.path());
    assert_eq!(mid_disk.design, "paper");
    assert!(!mid_disk.pause_for_calls);

    // 4. Subsequent NotchCommand::SaveSettings ("custom_ai" -> ToggleAiButton) must persist
    //    ai_usage == false WITHOUT wiping design == "paper", pause_for_calls == false, or owned fields.
    reg.handle_event(
        ev_loop.session_mut(),
        HostEvent::MenuSelected {
            role: SurfaceRole::OverlayNotch,
            id: "custom_ai".to_string(),
        },
        0.30,
    );
    reg.step_frame_with_session(Some(ev_loop.session_mut()), 0.31);

    assert_eq!(reg.state.settings.design, "paper");
    assert!(!reg.state.settings.pause_for_calls);
    assert!(!reg.state.settings.ai_usage);
    assert_eq!(reg.state.settings.friends.len(), 1);
    assert!(reg.state.settings.recent_gifs.contains(&gif_url));

    {
        let ss = social.settings.lock().unwrap();
        assert_eq!(ss.design, "paper");
        assert!(!ss.pause_for_calls);
        assert!(!ss.ai_usage);
        assert_eq!(ss.friends.len(), 1);
        assert_eq!(ss.friends[0].key, "k_alice_1d2");
        assert!(ss.recent_gifs.contains(&gif_url));
    }

    let final_disk = AppSettings::load_in(dir.path());
    assert_eq!(final_disk.design, "paper");
    assert!(!final_disk.pause_for_calls);
    assert!(!final_disk.ai_usage);
    assert_eq!(final_disk.friends.len(), 1);
    assert_eq!(final_disk.friends[0].key, "k_alice_1d2");
    assert!(final_disk.recent_gifs.contains(&gif_url));
}

#[test]
fn color_picker_design_accent_preserved_when_sync_settings_and_refresh_queued_same_frame() {
    let dir = TempDir::new().unwrap();
    let _env = EnvLockGuard::set(dir.path());
    let initial = AppSettings {
        pause_for_calls: true,
        ..Default::default()
    };
    let LiveHarness {
        rt: _rt,
        mut ev_loop,
        clip,
        mut reg,
        social,
        ..
    } = setup_live_registry(dir.path(), initial, None, false);

    let mut alice = FriendIdentity::create("Alice", None).unwrap().as_friend();
    alice.key = "k_alice_2c".to_string();
    social.friends.replace_friends(vec![alice]);
    reg.step_frame_with_session(Some(ev_loop.session_mut()), 0.05);

    reg.open_settings(ev_loop.session_mut(), Some("design"))
        .unwrap();
    reg.step_frame_with_session(Some(ev_loop.session_mut()), 0.10);
    assert_eq!(
        reg.hub.as_ref().map(|h| h.current_page.as_str()),
        Some("design")
    );

    // #CAFE11 => R=0xCA, G=0xFE, B=0x11 => BGRA bytes [0x11, 0xFE, 0xCA, 0xFF].
    let shot = ScreenImage {
        width: 4,
        height: 4,
        bgra: [0x11u8, 0xFE, 0xCA, 0xFF].repeat(4 * 4),
    };
    reg.open_color_picker_with_image(ev_loop.session_mut(), shot, true)
        .unwrap();
    assert!(reg.color_picker.as_ref().is_some_and(|cp| cp.for_design_page));

    // Simulate AccountVault::on_profile_applied updating social.settings & disk
    // (pause_for_calls = false, accent_color = "") and queuing SyncSettingsToUi + RefreshHubView
    // before ColorPickerOverlay PointerDown runs step_frame_with_session.
    let snap = {
        let mut s = social.settings.lock().unwrap();
        s.pause_for_calls = false;
        s.save_in(dir.path());
        s.clone()
    };
    assert_eq!(snap.accent_color, "");
    assert!(!snap.pause_for_calls);
    social.push_command(SocialCommand::SyncSettingsToUi(Box::new(snap)));
    social.push_command(SocialCommand::RefreshHubView);

    reg.handle_event(
        ev_loop.session_mut(),
        HostEvent::PointerDown {
            role: SurfaceRole::ColorPickerOverlay,
            x: 960.0,
            y: 540.0,
            button: PointerButton::Left,
            click_count: 1,
        },
        0.20,
    );
    reg.step_frame_with_session(Some(ev_loop.session_mut()), 0.21);

    assert!(reg.color_picker.is_none());
    assert_eq!(clip.read_text().as_deref(), Some("#CAFE11"));
    assert_eq!(reg.hub.as_ref().map(|h| h.current_page.as_str()), Some("design"));
    assert!(reg.hub.as_ref().is_some_and(|h| h.design_page.is_some()));

    assert_eq!(reg.state.settings.accent_color, "#CAFE11");
    assert!(!reg.state.settings.pause_for_calls);
    assert_eq!(reg.state.settings.friends.len(), 1);

    {
        let ss = social.settings.lock().unwrap();
        assert_eq!(ss.accent_color, "#CAFE11");
        assert!(!ss.pause_for_calls);
        assert_eq!(ss.friends.len(), 1);
        assert_eq!(ss.friends[0].key, "k_alice_2c");
    }

    let disk = AppSettings::load_in(dir.path());
    assert_eq!(disk.accent_color, "#CAFE11");
    assert!(!disk.pause_for_calls);
    assert_eq!(disk.friends.len(), 1);
    assert_eq!(disk.friends[0].key, "k_alice_2c");
}

#[test]
fn mid_frame_settings_mutated_and_hub_open_tab_unsaved_drafts_preserved() {
    let dir = TempDir::new().unwrap();
    let _env = EnvLockGuard::set(dir.path());
    let initial = AppSettings {
        animations: true,
        pause_for_calls: true,
        ..Default::default()
    };
    let LiveHarness {
        rt: _rt,
        mut ev_loop,
        mut reg,
        social,
        ..
    } = setup_live_registry(dir.path(), initial, None, false);

    // Part A: Mid-frame SettingsMutated updating non-16-owned field (quick_reactions)
    // during DesignPage click ("Paper") preserves both "paper" and updated quick_reactions.
    reg.open_settings(ev_loop.session_mut(), Some("design"))
        .unwrap();
    reg.step_frame_with_session(Some(ev_loop.session_mut()), 0.10);

    let (cx, cy) = {
        let _ = reg.engine.render_surface(SurfaceRole::HubWindow);
        let sc = reg.engine.scene(SurfaceRole::HubWindow).unwrap();
        let label_id = find_text_node_in(sc, sc.root, "Paper").expect("Paper design card");
        let mut cur = Some(label_id);
        let mut clickable = None;
        while let Some(id) = cur {
            if let Some(n) = sc.nodes.get(id) {
                if n.handlers.on_click.is_some() {
                    clickable = Some(id);
                    break;
                }
                cur = n.parent;
            } else {
                break;
            }
        }
        let target = clickable.unwrap_or(label_id);
        let rect = sc.nodes.get(target).unwrap().window_rect;
        (
            f64::from(rect.x + rect.width * 0.5),
            f64::from(rect.y + rect.height * 0.5),
        )
    };

    reg.handle_event(
        ev_loop.session_mut(),
        HostEvent::PointerDown {
            role: SurfaceRole::HubWindow,
            x: cx,
            y: cy,
            button: PointerButton::Left,
            click_count: 1,
        },
        0.20,
    );

    let new_quick = vec!["🔥".to_string(), "🚀".to_string(), "🎉".to_string()];
    {
        let mut s = social.settings.lock().unwrap();
        s.quick_reactions = new_quick.clone();
        s.save_in(dir.path());
    }
    social.push_command(SocialCommand::SettingsMutated);

    reg.handle_event(
        ev_loop.session_mut(),
        HostEvent::PointerUp {
            role: SurfaceRole::HubWindow,
            x: cx,
            y: cy,
            button: PointerButton::Left,
        },
        0.21,
    );
    reg.step_frame_with_session(Some(ev_loop.session_mut()), 0.22);

    assert_eq!(reg.hub.as_ref().map(|h| h.current_page.as_str()), Some("design"));
    assert!(reg.hub.as_ref().is_some_and(|h| h.design_page.is_some()));
    assert_eq!(reg.state.settings.design, "paper");
    assert_eq!(reg.state.settings.quick_reactions, new_quick);
    assert_eq!(social.settings.lock().unwrap().design, "paper");
    assert_eq!(social.settings.lock().unwrap().quick_reactions, new_quick);
    let disk_a = AppSettings::load_in(dir.path());
    assert_eq!(disk_a.design, "paper");
    assert_eq!(disk_a.quick_reactions, new_quick);

    // Part B: HubWindow open-tab & unsaved switch draft preserved across SyncSettingsToUi + RefreshHubView.
    reg.open_settings(ev_loop.session_mut(), Some("general"))
        .unwrap();
    reg.step_frame_with_session(Some(ev_loop.session_mut()), 0.30);
    let anim_lbl = {
        let sc = reg.engine.scene(SurfaceRole::HubWindow).unwrap();
        find_text_node_in(sc, sc.root, "Animations").expect("Animations toggle row")
    };
    click_node(
        &mut reg,
        ev_loop.session_mut(),
        SurfaceRole::HubWindow,
        anim_lbl,
        0.35,
    );
    reg.step_frame_with_session(Some(ev_loop.session_mut()), 0.40);
    assert!(
        reg.hub
            .as_ref()
            .unwrap()
            .has_unsaved_changes(&reg.state.settings, &reg.platform)
    );

    let snap = {
        let mut s = social.settings.lock().unwrap();
        s.pause_for_calls = false;
        s.save_in(dir.path());
        s.clone()
    };
    social.push_command(SocialCommand::SyncSettingsToUi(Box::new(snap)));
    social.push_command(SocialCommand::RefreshHubView);
    reg.step_frame_with_session(Some(ev_loop.session_mut()), 0.45);

    assert_eq!(reg.hub.as_ref().map(|h| h.current_page.as_str()), Some("general"));
    assert!(
        reg.hub
            .as_ref()
            .unwrap()
            .has_unsaved_changes(&reg.state.settings, &reg.platform),
        "SyncSettingsToUi + RefreshHubView must preserve unsaved General tab switch draft"
    );
    assert!(!reg.state.settings.pause_for_calls);

    reg.hub
        .as_mut()
        .unwrap()
        .apply_changes(&mut reg.engine, &mut reg.state.settings, &reg.platform, 0.50);
    reg.step_frame_with_session(Some(ev_loop.session_mut()), 0.55);

    assert!(!reg.state.settings.animations);
    assert!(!reg.state.settings.pause_for_calls);
    assert!(!social.settings.lock().unwrap().animations);
    assert!(!social.settings.lock().unwrap().pause_for_calls);
    let disk_b = AppSettings::load_in(dir.path());
    assert!(!disk_b.animations);
    assert!(!disk_b.pause_for_calls);
    assert_eq!(disk_b.design, "paper");
}

fn collect_text_inputs_in(scene: &Scene, id: NodeId, out: &mut Vec<NodeId>) {
    let Some(node) = scene.nodes.get(id) else {
        return;
    };
    if !node.visible {
        return;
    }
    if matches!(node.kind, NodeKind::TextInput(_)) {
        out.push(id);
    }
    for &ch in &node.children {
        collect_text_inputs_in(scene, ch, out);
    }
}

fn find_exact_text_node_in(scene: &Scene, id: NodeId, exact: &str) -> Option<NodeId> {
    let node = scene.nodes.get(id)?;
    if !node.visible {
        return None;
    }
    if let NodeKind::Text(ref td) = node.kind
        && td.text == exact
    {
        return Some(id);
    }
    for &ch in &node.children {
        if let Some(found) = find_exact_text_node_in(scene, ch, exact) {
            return Some(found);
        }
    }
    None
}

#[test]
fn unapplied_close_dialog_sync_settings_preserves_untouched_switch_on_apply_and_close() {
    let dir = TempDir::new().unwrap();
    let _env = EnvLockGuard::set(dir.path());
    let initial = AppSettings {
        animations: true,
        pause_for_calls: true,
        ..Default::default()
    };
    let LiveHarness {
        rt: _rt,
        mut ev_loop,
        mut reg,
        social,
        ..
    } = setup_live_registry(dir.path(), initial, None, false);

    reg.open_settings(ev_loop.session_mut(), Some("general"))
        .unwrap();
    reg.step_frame_with_session(Some(ev_loop.session_mut()), 0.10);

    let anim_lbl = {
        let sc = reg.engine.scene(SurfaceRole::HubWindow).unwrap();
        find_text_node_in(sc, sc.root, "Animations").expect("Animations toggle row")
    };
    click_node(
        &mut reg,
        ev_loop.session_mut(),
        SurfaceRole::HubWindow,
        anim_lbl,
        0.15,
    );
    reg.step_frame_with_session(Some(ev_loop.session_mut()), 0.20);
    {
        let hub = reg.hub.as_ref().unwrap();
        assert!(hub.has_unsaved_changes(&reg.state.settings, &reg.platform));
        assert_eq!(hub.switches.get_draft(SettingKey::Animations), Some(false));
    }

    // Open UnappliedClose dialog via request_close
    reg.hub
        .as_mut()
        .unwrap()
        .request_close(&mut reg.engine, &reg.state.settings, &reg.platform);
    reg.step_frame_with_session(Some(ev_loop.session_mut()), 0.25);
    assert_eq!(
        reg.hub.as_ref().unwrap().dialog_open,
        Some(DialogKind::UnappliedClose)
    );

    // SyncSettingsToUi arrives while UnappliedClose dialog is open, changing pause_for_calls
    let snap = {
        let mut s = social.settings.lock().unwrap();
        s.pause_for_calls = false;
        s.save_in(dir.path());
        s.clone()
    };
    social.push_command(SocialCommand::SyncSettingsToUi(Box::new(snap)));
    reg.step_frame_with_session(Some(ev_loop.session_mut()), 0.30);

    {
        let hub = reg.hub.as_ref().unwrap();
        assert_eq!(hub.dialog_open, Some(DialogKind::UnappliedClose));
        assert_eq!(
            hub.switches.get_draft(SettingKey::PauseForCalls),
            Some(false),
            "untouched switch must sync even when UnappliedClose dialog is open"
        );
        assert_eq!(
            hub.switches.get_draft(SettingKey::Animations),
            Some(false),
            "user-edited switch draft must be preserved"
        );
    }

    let apply_close_btn = {
        let sc = reg.engine.scene(SurfaceRole::HubWindow).unwrap();
        find_exact_text_node_in(sc, sc.root, "Apply and close").expect("Apply and close button")
    };
    click_node(
        &mut reg,
        ev_loop.session_mut(),
        SurfaceRole::HubWindow,
        apply_close_btn,
        0.35,
    );
    reg.step_frame_with_session(Some(ev_loop.session_mut()), 0.40);

    assert!(reg.hub.is_none(), "HubWindow must close after Apply and close");
    assert!(!reg.state.settings.animations);
    assert!(!reg.state.settings.pause_for_calls);
    assert!(!social.settings.lock().unwrap().animations);
    assert!(!social.settings.lock().unwrap().pause_for_calls);
    let disk = AppSettings::load_in(dir.path());
    assert!(!disk.animations);
    assert!(!disk.pause_for_calls);
}

#[test]
fn sync_settings_without_refresh_syncs_clean_and_partial_profile_page_fields() {
    let dir = TempDir::new().unwrap();
    let _env = EnvLockGuard::set(dir.path());
    let initial = AppSettings {
        profile_name: Some("OldName".to_string()),
        profile_status: Some("Idle".to_string()),
        ..Default::default()
    };
    let LiveHarness {
        rt: _rt,
        mut ev_loop,
        mut reg,
        social,
        ..
    } = setup_live_registry(dir.path(), initial, None, false);

    reg.open_settings(ev_loop.session_mut(), Some("profile"))
        .unwrap();
    reg.step_frame_with_session(Some(ev_loop.session_mut()), 0.10);

    let (name_inp, status_inp) = {
        let sc = reg.engine.scene(SurfaceRole::HubWindow).unwrap();
        let prof_root = reg.hub.as_ref().unwrap().profile_page.as_ref().unwrap().root;
        let mut inputs = Vec::new();
        collect_text_inputs_in(sc, prof_root, &mut inputs);
        assert!(inputs.len() >= 2, "ProfilePage must have Name and Status TextInputs");
        (inputs[0], inputs[1])
    };
    {
        let prof = reg.hub.as_ref().unwrap().profile_page.as_ref().unwrap();
        assert_eq!(prof.draft_name, "OldName");
        let sc = reg.engine.scene(SurfaceRole::HubWindow).unwrap();
        let NodeKind::TextInput(ref ti) = sc.nodes.get(name_inp).unwrap().kind else {
            panic!("expected Name TextInput");
        };
        assert_eq!(ti.text, "OldName");
    }

    // Part A (Probe 3F-a): Clean ProfilePage syncs on SyncSettingsToUi without RefreshHubView
    let snap_a = {
        let mut s = social.settings.lock().unwrap();
        s.profile_name = Some("RemoteNew".to_string());
        s.save_in(dir.path());
        s.clone()
    };
    social.push_command(SocialCommand::SyncSettingsToUi(Box::new(snap_a)));
    reg.step_frame_with_session(Some(ev_loop.session_mut()), 0.20);

    {
        let prof = reg.hub.as_ref().unwrap().profile_page.as_ref().unwrap();
        assert_eq!(prof.draft_name, "RemoteNew");
        assert_eq!(prof.orig_name, "RemoteNew");
        assert!(!prof.has_changes());
        let sc = reg.engine.scene(SurfaceRole::HubWindow).unwrap();
        let NodeKind::TextInput(ref ti) = sc.nodes.get(name_inp).unwrap().kind else {
            panic!("expected Name TextInput");
        };
        assert_eq!(ti.text, "RemoteNew");
    }

    // Part B (Probe 3F-b): Edit Status only, then SyncSettingsToUi updates Name without clobbering Status
    click_node(
        &mut reg,
        ev_loop.session_mut(),
        SurfaceRole::HubWindow,
        status_inp,
        0.25,
    );
    for idx in 0..4 {
        reg.handle_event(
            ev_loop.session_mut(),
            HostEvent::KeyDown {
                role: SurfaceRole::HubWindow,
                key: KeyCode::Backspace,
                modifiers: Modifiers::default(),
            },
            0.26 + f64::from(idx) * 0.005,
        );
    }
    reg.handle_event(
        ev_loop.session_mut(),
        HostEvent::TextInput {
            role: SurfaceRole::HubWindow,
            text: "Busy".to_string(),
        },
        0.29,
    );
    reg.step_frame_with_session(Some(ev_loop.session_mut()), 0.30);

    {
        let prof = reg.hub.as_ref().unwrap().profile_page.as_ref().unwrap();
        assert_eq!(prof.draft_status, "Busy");
        assert!(prof.has_changes());
    }

    let snap_b = {
        let mut s = social.settings.lock().unwrap();
        s.profile_name = Some("RemoteNewer".to_string());
        s.save_in(dir.path());
        s.clone()
    };
    social.push_command(SocialCommand::SyncSettingsToUi(Box::new(snap_b)));
    reg.step_frame_with_session(Some(ev_loop.session_mut()), 0.35);

    {
        let prof = reg.hub.as_ref().unwrap().profile_page.as_ref().unwrap();
        assert_eq!(prof.draft_name, "RemoteNewer");
        assert_eq!(prof.orig_name, "RemoteNewer");
        assert_eq!(prof.draft_status, "Busy");
        assert!(prof.has_changes());
        let sc = reg.engine.scene(SurfaceRole::HubWindow).unwrap();
        let NodeKind::TextInput(ref ti_name) = sc.nodes.get(name_inp).unwrap().kind else {
            panic!("expected Name TextInput");
        };
        assert_eq!(ti_name.text, "RemoteNewer");
        let NodeKind::TextInput(ref ti_status) = sc.nodes.get(status_inp).unwrap().kind else {
            panic!("expected Status TextInput");
        };
        assert_eq!(ti_status.text, "Busy");
    }

    let apply_btn = {
        let sc = reg.engine.scene(SurfaceRole::HubWindow).unwrap();
        find_exact_text_node_in(sc, sc.root, "Apply").expect("Apply button")
    };
    click_node(
        &mut reg,
        ev_loop.session_mut(),
        SurfaceRole::HubWindow,
        apply_btn,
        0.40,
    );
    reg.step_frame_with_session(Some(ev_loop.session_mut()), 0.45);

    assert_eq!(
        reg.state.settings.profile_name.as_deref(),
        Some("RemoteNewer")
    );
    assert_eq!(reg.state.settings.profile_status.as_deref(), Some("Busy"));
    assert_eq!(
        social.settings.lock().unwrap().profile_name.as_deref(),
        Some("RemoteNewer")
    );
    assert_eq!(
        social.settings.lock().unwrap().profile_status.as_deref(),
        Some("Busy")
    );
    let disk = AppSettings::load_in(dir.path());
    assert_eq!(disk.profile_name.as_deref(), Some("RemoteNewer"));
    assert_eq!(disk.profile_status.as_deref(), Some("Busy"));
}

#[test]
fn open_notch_weather_and_timer_pills_fit_single_line_without_clipping() {
    let dir = TempDir::new().unwrap();
    let _env = EnvLockGuard::set(dir.path());
    // Winter effects (village, countdown) change the clock height in December; this test
    // measures the pills only, so keep it independent of the wall-clock date.
    let settings = AppSettings {
        winter_features: 0,
        ..AppSettings::default()
    };
    assert!(settings.weather);
    assert!(settings.weather_place.is_none());

    let LiveHarness {
        rt: _rt,
        mut ev_loop,
        mut reg,
        ..
    } = setup_live_registry(dir.path(), settings, None, false);

    {
        let notch = reg.notch.as_mut().unwrap();
        notch.hovered = true;
    }
    reg.apply_notch_state(Some(ev_loop.session_mut()), false, 0.10);
    let _ = reg.engine.render_surface(SurfaceRole::OverlayNotch);

    let (weather_add_btn, toggle_node, reset_node, plus_node, island_node) = {
        let notch = reg.notch.as_ref().unwrap();
        assert_eq!(notch.last_resolved.width, 520.0);
        assert_eq!(notch.last_resolved.height, 297.0);
        let notify_nodes = notch.notify.nodes.expect("notify nodes");
        (
            notch.home.weather_add_btn,
            notify_nodes.timer_row_toggle_node,
            notify_nodes.timer_row_reset_node,
            notify_nodes.timer_row_plus_node,
            notch.shape.nodes.island,
        )
    };

    let pill_style = TextStyle {
        font_family: "sans".to_string(),
        font_size: 12.0,
        weight: 600,
        ..TextStyle::default()
    };

    let assert_pill_fits = |reg: &mut WindowRegistry, node_id: NodeId, label: &str| {
        let (cw, _) = reg.engine.text_engine.measure_text(label, &pill_style, None);
        let (rect, island_rect, visible) = {
            let sc = reg.engine.scene(SurfaceRole::OverlayNotch).unwrap();
            let node = sc.nodes.get(node_id).unwrap();
            let island_rect = sc.nodes.get(island_node).unwrap().window_rect;
            (node.window_rect, island_rect, node.visible)
        };
        assert!(visible, "pill '{label}' must be visible");
        assert!(
            rect.width >= cw + 24.0,
            "pill '{label}' width {} < cw ({cw}) + 24.0",
            rect.width
        );
        let laid = reg.engine.text_engine.layout_text(
            label,
            &pill_style,
            Some((rect.width - 24.0).max(0.0)),
        );
        assert_eq!(
            laid.line_count, 1,
            "pill '{label}' wrapped to {} lines inside rect={rect:?}",
            laid.line_count
        );
        assert!(
            !laid.trimmed,
            "pill '{label}' trimmed inside rect={rect:?}"
        );
        assert!(
            rect.x >= island_rect.x && rect.right() <= island_rect.right(),
            "pill '{label}' outside island bounds: rect={rect:?} island={island_rect:?}"
        );
        rect
    };

    let _add_rect = assert_pill_fits(&mut reg, weather_add_btn, "+ Weather");
    let toggle_rect = assert_pill_fits(&mut reg, toggle_node, "Start");
    let reset_rect = assert_pill_fits(&mut reg, reset_node, "Reset");
    let plus_rect = assert_pill_fits(&mut reg, plus_node, "+1m");

    assert!(
        toggle_rect.right() <= reset_rect.x && reset_rect.right() <= plus_rect.x,
        "timer pills must not overlap: toggle={toggle_rect:?} reset={reset_rect:?} plus={plus_rect:?}"
    );

    // Click timer toggle ("Start" -> "Pause") and verify relayout keeps single-line fit & order
    click_node(
        &mut reg,
        ev_loop.session_mut(),
        SurfaceRole::OverlayNotch,
        toggle_node,
        0.20,
    );
    reg.step_frame_with_session(Some(ev_loop.session_mut()), 0.25);
    let _ = reg.engine.render_surface(SurfaceRole::OverlayNotch);
    assert!(
        reg.notch.as_ref().unwrap().notify.countdown.is_some(),
        "clicking Start must start countdown"
    );

    let pause_rect = assert_pill_fits(&mut reg, toggle_node, "Pause");
    let (reset_rect_2, plus_rect_2) = {
        let sc = reg.engine.scene(SurfaceRole::OverlayNotch).unwrap();
        (
            sc.nodes.get(reset_node).unwrap().window_rect,
            sc.nodes.get(plus_node).unwrap().window_rect,
        )
    };
    assert!(
        pause_rect.right() <= reset_rect_2.x && reset_rect_2.right() <= plus_rect_2.x,
        "timer pills must not overlap after Pause transition: pause={pause_rect:?} reset={reset_rect_2:?} plus={plus_rect_2:?}"
    );

    // Swap HomeLayout::MAIN and verify "+ Weather" still fits cleanly on one line
    reg.state.settings.home_swapped = vec![HomeLayout::MAIN.to_string()];
    reg.apply_notch_state(Some(ev_loop.session_mut()), false, 0.35);
    let _ = reg.engine.render_surface(SurfaceRole::OverlayNotch);
    let _swapped_add_rect = assert_pill_fits(&mut reg, weather_add_btn, "+ Weather");
}

#[test]
fn open_notch_dynamic_rows_truncate_long_labels_and_keep_pills_inside_island() {
    let dir = TempDir::new().unwrap();
    let _env = EnvLockGuard::set(dir.path());
    let settings = AppSettings::default();

    let LiveHarness {
        rt: _rt,
        mut ev_loop,
        mut reg,
        ..
    } = setup_live_registry(dir.path(), settings, None, false);

    {
        let notch = reg.notch.as_mut().unwrap();
        notch.hovered = true;
        let snap = NotificationSnapshot {
            toasts: Some(vec![SystemNotification {
                id: 42,
                app_id: Some("com.squirrel.slack.slack".into()),
                app_name: Some("Slack".into()),
                lines: vec![
                    "Engineering Alerts".into(),
                    "Deployment #142 to production cluster eu-central-1 completed with 0 warnings across all nodes".into(),
                ],
                time: Timestamp::now(),
            }]),
            badges: None,
            revisions: None,
        };
        assert!(notch.notify.inbox.apply(&snap, true, &[]));
        notch.notify.usb_drives = vec![RemovableDrive {
            id: "usb1".into(),
            name: "SANDISK_EXTREME_PRO_SSD_BACKUP_VOL_2026_ARCHIVE".into(),
            root: "/run/media/user/SANDISK_EXTREME_PRO_SSD_BACKUP_VOL_2026_ARCHIVE".into(),
            total: 1_000_000_000,
            free: 500_000_000,
        }];
        notch.notify.finished_downloads = vec![(
            "holm-desktop-release-2.4.2-linux-x64-full-debug-symbols-and-assets-bundle.tar.gz".into(),
            dir.path().join("bundle.tar.gz"),
        )];
        notch.notify.available_update = Some(UpdateRelease {
            version: VersionTuple {
                major: 2,
                minor: 9,
                build: 0,
                revision: 0,
            },
            tag: "v2.9.0-rc1-super-long-canary-channel-release-build-with-extended-metadata".into(),
            release_url: "https://example.com/release".into(),
            download_url: "https://example.com/release.tar.gz".into(),
            size: 1024,
            sha256: "0".repeat(64),
        });
    }

    reg.apply_notch_state(Some(ev_loop.session_mut()), false, 0.10);
    let _ = reg.engine.render_surface(SurfaceRole::OverlayNotch);

    let (dynamic_rows_node, island_node, font_key) = {
        let notch = reg.notch.as_ref().unwrap();
        assert_eq!(notch.last_resolved.width, 520.0);
        let notify_nodes = notch.notify.nodes.expect("notify nodes");
        (
            notify_nodes.dynamic_rows,
            notch.shape.nodes.island,
            reg.state.look.font_key().to_string(),
        )
    };

    let (island_rect, rows) = {
        let sc = reg.engine.scene(SurfaceRole::OverlayNotch).unwrap();
        let island_rect = sc.nodes.get(island_node).unwrap().window_rect;
        let dyn_children = sc.nodes.get(dynamic_rows_node).unwrap().children.clone();
        assert_eq!(dyn_children.len(), 4, "expected message, Eject, Show, Update rows");
        // The message row: logo, who wrote what (one line each), the count, the close button.
        let message_row = &sc.nodes.get(dyn_children[0]).unwrap().children;
        assert_eq!(message_row.len(), 4, "message row must have [logo, texts, count, close]");
        let texts = &sc.nodes.get(message_row[1]).unwrap().children;
        let body = sc.nodes.get(texts[1]).unwrap();
        let count_rect = sc.nodes.get(message_row[2]).unwrap().window_rect;
        let NodeKind::Text(body_text) = &body.kind else {
            panic!("expected the message text");
        };
        assert_eq!(body_text.style.max_lines, Some(1));
        assert_eq!(body_text.style.trimming, TextTrimming::CharacterEllipsis);
        assert!(
            body.window_rect.x >= island_rect.x && body.window_rect.right() <= count_rect.x,
            "message text overlapped its count: text={:?} count={count_rect:?}",
            body.window_rect
        );
        // The update's row is the whole button (`AddUpdateNotification`): logo, two lines, close.
        let update_row = &sc.nodes.get(dyn_children[3]).unwrap().children;
        assert_eq!(update_row.len(), 3, "update row must have [logo, texts, close]");
        let update_texts = &sc.nodes.get(update_row[1]).unwrap().children;
        for line in update_texts {
            match &sc.nodes.get(*line).unwrap().kind {
                NodeKind::Text(t) => {
                    assert_eq!(t.style.max_lines, Some(1));
                    assert_eq!(t.style.trimming, TextTrimming::CharacterEllipsis);
                }
                _ => panic!("expected Text lines in the update row"),
            }
        }
        let rows: Vec<_> = dyn_children[1..3]
            .iter()
            .copied()
            .map(|row_id| {
                let ch = &sc.nodes.get(row_id).unwrap().children;
                assert_eq!(ch.len(), 2, "each dynamic action row must have [text, pill]");
                let text_node = sc.nodes.get(ch[0]).unwrap();
                let pill_node = sc.nodes.get(ch[1]).unwrap();
                let text_str = match &text_node.kind {
                    NodeKind::Text(t) => (t.text.clone(), t.style.clone()),
                    _ => panic!("expected Text node in dynamic row"),
                };
                (
                    text_node.window_rect,
                    text_str.0,
                    text_str.1,
                    pill_node.window_rect,
                )
            })
            .collect();
        (island_rect, rows)
    };

    let pill_style = TextStyle {
        font_family: font_key,
        font_size: 12.0,
        weight: 600,
        ..TextStyle::default()
    };

    let expected_pills = ["Eject", "Show"];
    for ((text_rect, label_text, label_style, pill_rect), pill_label) in
        rows.into_iter().zip(expected_pills)
    {
        assert!(
            label_text.chars().count() > 80,
            "expected >80-char label for '{pill_label}', got {} chars: {label_text}",
            label_text.chars().count()
        );
        assert_eq!(label_style.max_lines, Some(1));
        assert_eq!(label_style.trimming, TextTrimming::CharacterEllipsis);

        let (cw, _) = reg
            .engine
            .text_engine
            .measure_text(pill_label, &pill_style, None);
        assert!(
            pill_rect.width >= cw + 24.0,
            "row pill '{pill_label}' width {} < cw ({cw}) + 24.0",
            pill_rect.width
        );
        let laid_pill = reg.engine.text_engine.layout_text(
            pill_label,
            &pill_style,
            Some((pill_rect.width - 24.0).max(0.0)),
        );
        assert_eq!(laid_pill.line_count, 1);
        assert!(!laid_pill.trimmed);
        assert!(
            pill_rect.x >= island_rect.x && pill_rect.right() <= island_rect.right(),
            "row pill '{pill_label}' overflowed island: pill={pill_rect:?} island={island_rect:?}"
        );

        assert!(
            text_rect.width <= island_rect.width
                && text_rect.x >= island_rect.x
                && text_rect.right() <= pill_rect.x,
            "row text '{pill_label}' overlapped pill or overflowed island: text={text_rect:?} pill={pill_rect:?} island={island_rect:?}"
        );
        let laid_text = reg.engine.text_engine.layout_text(
            &label_text,
            &label_style,
            Some(text_rect.width.max(0.0)),
        );
        assert_eq!(
            laid_text.line_count, 1,
            "row text '{pill_label}' must stay single-line"
        );
        assert!(
            laid_text.trimmed,
            "row text '{pill_label}' (>80 chars) must truncate with ellipsis inside {text_rect:?}"
        );
    }
}

#[test]
fn message_and_task_card_pills_fit_single_line_inside_island() {
    let dir = TempDir::new().unwrap();
    let _env = EnvLockGuard::set(dir.path());
    let settings = AppSettings::default();

    let LiveHarness {
        rt: _rt,
        mut ev_loop,
        mut reg,
        ..
    } = setup_live_registry(dir.path(), settings, None, false);

    // 1. Message toast view (`350px` wide)
    {
        let notch = reg.notch.as_mut().unwrap();
        notch.hovered = false;
        notch.notify.on_chat_message(
            ChatMessage {
                id: 9,
                app: "Signal".into(),
                title: "Engineering Team Notification Channel With A Very Long Sender Title".into(),
                text: "Deployment #142 to production cluster eu-central-1 completed cleanly across all hosts".into(),
                time: Timestamp::now(),
                count_only: false,
                count: 1,
                site: None,
            },
            0.10,
            &mut reg.engine.motion,
        );
    }
    reg.apply_notch_state(Some(ev_loop.session_mut()), false, 0.10);
    let _ = reg.engine.render_surface(SurfaceRole::OverlayNotch);
    assert_eq!(reg.state.notch_state, NotchState::Message);

    let (msg_action_node, msg_title_node, msg_body_node, island_node, font_key) = {
        let notch = reg.notch.as_ref().unwrap();
        let nn = notch.notify.nodes.expect("notify nodes");
        (
            nn.message_action,
            nn.message_title,
            nn.message_body,
            notch.shape.nodes.island,
            reg.state.look.font_key().to_string(),
        )
    };

    let pill_style = TextStyle {
        font_family: font_key,
        font_size: 12.0,
        weight: 600,
        ..TextStyle::default()
    };

    let assert_pill_in_island = |reg: &mut WindowRegistry, node_id: NodeId, label: &str| {
        let (cw, _) = reg.engine.text_engine.measure_text(label, &pill_style, None);
        let (rect, island_rect, visible) = {
            let sc = reg.engine.scene(SurfaceRole::OverlayNotch).unwrap();
            let node = sc.nodes.get(node_id).unwrap();
            let island_rect = sc.nodes.get(island_node).unwrap().window_rect;
            (node.window_rect, island_rect, node.visible)
        };
        assert!(visible, "pill '{label}' must be visible");
        assert!(
            rect.width >= cw + 24.0,
            "pill '{label}' width {} < cw ({cw}) + 24.0",
            rect.width
        );
        let laid = reg.engine.text_engine.layout_text(
            label,
            &pill_style,
            Some((rect.width - 24.0).max(0.0)),
        );
        assert_eq!(laid.line_count, 1);
        assert!(!laid.trimmed);
        assert!(
            rect.x >= island_rect.x && rect.right() <= island_rect.right(),
            "pill '{label}' outside island: rect={rect:?} island={island_rect:?}"
        );
        rect
    };

    let msg_act_rect = assert_pill_in_island(&mut reg, msg_action_node, "Open");
    {
        let sc = reg.engine.scene(SurfaceRole::OverlayNotch).unwrap();
        let title_rect = sc.nodes.get(msg_title_node).unwrap().window_rect;
        let body_rect = sc.nodes.get(msg_body_node).unwrap().window_rect;
        assert!(
            title_rect.right() <= msg_act_rect.x && body_rect.right() <= msg_act_rect.x,
            "message text must not overlap Open pill: title={title_rect:?} body={body_rect:?} pill={msg_act_rect:?}"
        );
    }

    // 2. Task view (`490px` wide with "Open", "Decline", "Accept")
    {
        let notch = reg.notch.as_mut().unwrap();
        notch.notify.popup_message = None;
        notch.notify.message_until_s = 0.0;
        notch.notify.show_task_card(
            "beam",
            "Incoming encrypted file transfer from Workstation-EU-Central-01",
            "holm-backup-bundle-2026-12-06-complete-snapshot.tar.zst (412.5 MB) ready",
            Some("Accept"),
            Some("Decline"),
            Some("Open"),
            Some(0.5),
            None,
            None,
            None,
            None,
            0.20,
            &mut reg.engine.motion,
            Arc::new(|_, _| {}),
        );
    }
    reg.apply_notch_state(Some(ev_loop.session_mut()), false, 0.20);
    let _ = reg.engine.render_surface(SurfaceRole::OverlayNotch);
    assert_eq!(reg.state.notch_state, NotchState::Task);

    let (extra_node, secondary_node, primary_node, task_title_node, task_detail_node) = {
        let nn = reg.notch.as_ref().unwrap().notify.nodes.expect("notify nodes");
        (
            nn.task_extra_btn,
            nn.task_secondary_btn,
            nn.task_primary_btn,
            nn.task_title,
            nn.task_detail,
        )
    };

    let extra_rect = assert_pill_in_island(&mut reg, extra_node, "Open");
    let secondary_rect = assert_pill_in_island(&mut reg, secondary_node, "Decline");
    let primary_rect = assert_pill_in_island(&mut reg, primary_node, "Accept");
    assert!(
        extra_rect.right() <= secondary_rect.x && secondary_rect.right() <= primary_rect.x,
        "task pills must not overlap: extra={extra_rect:?} secondary={secondary_rect:?} primary={primary_rect:?}"
    );
    {
        let sc = reg.engine.scene(SurfaceRole::OverlayNotch).unwrap();
        let title_rect = sc.nodes.get(task_title_node).unwrap().window_rect;
        let detail_rect = sc.nodes.get(task_detail_node).unwrap().window_rect;
        assert!(
            title_rect.right() <= extra_rect.x && detail_rect.right() <= extra_rect.x,
            "task text must not overlap pills: title={title_rect:?} detail={detail_rect:?} extra={extra_rect:?}"
        );
    }
}

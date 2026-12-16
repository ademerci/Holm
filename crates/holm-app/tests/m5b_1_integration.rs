//! Integration tests for M5b-1:
//! - `PlatformIdentitySeal` & `PlatformSharingSystem`
//! - `SocialContext` lifecycle, callback queuing, settings sync, and `selftest_mode` isolation
//! - `WindowRegistry` pumping (`GifPlayer::tick`, `TIMER_HUB_GIF_40MS`, unified `now_ms`,
//!   `ChooseIdentity { use_account }`, `SettingsApplied` sync, `SocialCommand` dispatch,
//!   and `shutdown_services`).

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use holm_core::account::AccountService;
use holm_core::diag::Diag;
use holm_core::settings::{AppSettings, Friend, OwnInvite, PendingFriendRequest, QueuedSend};
use holm_core::sharing::{
    ChatState, FriendIdentity, FriendMessage, FriendsService, IdentitySeal, SharingSystem,
};
use holm_core::tools::achievements::AchievementBook;
use holm_gif::GifDecoder;
use holm_platform::{
    HitRect, NativeWindow, NotificationSnapshot, PlatformServices, SoundPlatform,
    SystemNotification, UnixIdentityPlatform,
};
use holm_ui::{
    Color32, GifPlayer, KeyCode, Modifiers, NodeId, NodeKind, PointerButton, RenderBackend,
    Scene, SurfaceRole, TextureStore,
};
use jiff::Timestamp;
use tempfile::TempDir;

use holm_app::host::headless::{HeadlessHostDriver, HeadlessSession};
use holm_app::host::{
    FilePickerOptions, HostClipboard, HostError, HostEvent, HostEventLoop, HostSession,
    HostWindow, HostWindowSpec, LoopControl, MenuItemSpec, ScreenMonitorInfo,
};
use holm_app::social::system::{PlatformIdentitySeal, PlatformSharingSystem};
use holm_app::social::{SocialAccountHooks, SocialContext, SocialSharingHooks, SocialStreamHooks};
use holm_app::state::{
    AccountHooks, ActiveTool, AppContext, HubDialogRequest, NotchState, SharingHooks,
    SocialCommand, StreamHooks, timers,
};
use holm_app::windows::settings::switches::SettingKey;
use holm_app::windows::settings::DialogKind;
use holm_app::windows::{AppUiDispatcher, WindowRegistry};

fn make_two_frame_gif_player() -> GifPlayer {
    // Valid 1x1 2-frame GIF89a with 50ms frame delay (5 * 10ms) and NETSCAPE2.0 loop.
    let gif_bytes: &[u8] = &[
        b'G', b'I', b'F', b'8', b'9', b'a', // Header
        1, 0, 1, 0, // 1x1 logical screen
        0x80, 0, 0, // GCT flag, 2 colors
        0xFF, 0x00, 0x00, // Color 0: red
        0x00, 0xFF, 0x00, // Color 1: green
        // Netscape 2.0 application extension (loop forever)
        0x21, 0xFF, 0x0B, b'N', b'E', b'T', b'S', b'C', b'A', b'P', b'E', b'2', b'.', b'0', 3, 1,
        0, 0, 0, // Frame 0 GCE (delay = 5 * 10ms = 50ms)
        0x21, 0xF9, 4, 0x04, 5, 0, 0, 0, // Frame 0 image
        0x2C, 0, 0, 0, 0, 1, 0, 1, 0, 0, 2, 2, 0x44, 0x01, 0, // Frame 1 GCE
        0x21, 0xF9, 4, 0x04, 5, 0, 0, 0, // Frame 1 image
        0x2C, 0, 0, 0, 0, 1, 0, 1, 0, 0, 2, 2, 0x4C, 0x01, 0, // Trailer
        0x3B,
    ];
    let anim = GifDecoder::decode(gif_bytes, 64, 16).expect("valid 2-frame gif");
    assert_eq!(anim.frames.len(), 2);
    let player = GifPlayer::new(40.0, 40.0, 4.0, Color32::BLACK, Color32::WHITE);
    player.set_animation(Some(Arc::new(anim)), 0);
    player.set_attached(true, 0);
    player.set_visible(true, 0);
    player.set_window_active(true, 0);
    player
}

fn find_text_node_in(scene: &Scene, id: NodeId, target: &str) -> Option<NodeId> {
    let node = scene.nodes.get(id)?;
    if !node.visible {
        return None;
    }
    if let NodeKind::Text(ref td) = node.kind
        && td.text == target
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
    let rect = reg
        .engine
        .scene(role)
        .unwrap()
        .nodes
        .get(node_id)
        .unwrap()
        .window_rect;
    let cx = f64::from(rect.x + rect.width * 0.5);
    let cy = f64::from(rect.y + rect.height * 0.5);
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

struct RecordingSound {
    wav_calls: AtomicUsize,
}

impl RecordingSound {
    fn new() -> Self {
        Self {
            wav_calls: AtomicUsize::new(0),
        }
    }
}

impl SoundPlatform for RecordingSound {
    fn play_wav(&self, data: &[u8]) {
        if !data.is_empty() {
            self.wav_calls.fetch_add(1, Ordering::SeqCst);
        }
    }
    fn play_alarm(&self) {}
}

struct PickingSession {
    inner: HeadlessSession,
}

impl HostSession for PickingSession {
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
        self.inner.clipboard()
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

type PickedFilesLog = Arc<Mutex<Vec<(String, Vec<PathBuf>)>>>;
type MaskRectsLog = Arc<Mutex<Vec<Vec<(i32, i32, i32, i32)>>>>;

struct TestSharingHooks {
    players: Vec<GifPlayer>,
    commands: Arc<Mutex<Vec<SocialCommand>>>,
    focus_events: Arc<Mutex<Vec<(bool, u64)>>>,
    closed_calls: Arc<AtomicUsize>,
    stop_calls: Arc<AtomicUsize>,
    saved_settings_calls: Arc<AtomicUsize>,
    profile_draft_applied: Arc<AtomicUsize>,
    task_actions: Arc<Mutex<Vec<(String, usize)>>>,
    picked_files: PickedFilesLog,
    unread: usize,
    requests: usize,
}

impl TestSharingHooks {
    fn new(players: Vec<GifPlayer>) -> Self {
        Self {
            players,
            commands: Arc::new(Mutex::new(Vec::new())),
            focus_events: Arc::new(Mutex::new(Vec::new())),
            closed_calls: Arc::new(AtomicUsize::new(0)),
            stop_calls: Arc::new(AtomicUsize::new(0)),
            saved_settings_calls: Arc::new(AtomicUsize::new(0)),
            profile_draft_applied: Arc::new(AtomicUsize::new(0)),
            task_actions: Arc::new(Mutex::new(Vec::new())),
            picked_files: Arc::new(Mutex::new(Vec::new())),
            unread: 0,
            requests: 0,
        }
    }
}

impl SharingHooks for TestSharingHooks {
    fn stop(&mut self) {
        self.stop_calls.fetch_add(1, Ordering::SeqCst);
    }
    fn unread_chat_count(&self) -> usize {
        self.unread
    }
    fn incoming_friend_requests(&self) -> usize {
        self.requests
    }
    fn active_gif_players(&self) -> Vec<GifPlayer> {
        self.players.clone()
    }
    fn set_hub_active(&mut self, active: bool, now_ms: u64) {
        self.focus_events.lock().unwrap().push((active, now_ms));
        for p in &self.players {
            p.set_window_active(active, now_ms);
        }
    }
    fn on_hub_closed(&mut self) {
        self.closed_calls.fetch_add(1, Ordering::SeqCst);
    }
    fn apply_profile_draft(&mut self, _settings: &mut AppSettings) {
        self.profile_draft_applied.fetch_add(1, Ordering::SeqCst);
    }
    fn poll_ui_commands(&mut self) -> Vec<SocialCommand> {
        std::mem::take(&mut *self.commands.lock().unwrap())
    }
    fn tick_gifs(&mut self, now_ms: u64, textures: &mut TextureStore) -> bool {
        let mut changed = false;
        for p in &self.players {
            if p.tick(now_ms, textures) {
                changed = true;
            }
        }
        changed
    }
    fn on_settings_saved(&mut self, _settings: &AppSettings) {
        self.saved_settings_calls.fetch_add(1, Ordering::SeqCst);
    }
    fn on_task_action(&mut self, tag: &str, action_index: usize) {
        self.task_actions
            .lock()
            .unwrap()
            .push((tag.to_string(), action_index));
    }
    fn on_files_picked(&mut self, tag: &str, paths: Vec<PathBuf>) {
        self.picked_files
            .lock()
            .unwrap()
            .push((tag.to_string(), paths));
    }
}

struct TestAccountHooks {
    choose_calls: Arc<Mutex<Vec<bool>>>,
    local_change_calls: Arc<AtomicUsize>,
    saved_calls: Arc<AtomicUsize>,
    stop_calls: Arc<AtomicUsize>,
    commands: Arc<Mutex<Vec<SocialCommand>>>,
}

impl TestAccountHooks {
    fn new() -> Self {
        Self {
            choose_calls: Arc::new(Mutex::new(Vec::new())),
            local_change_calls: Arc::new(AtomicUsize::new(0)),
            saved_calls: Arc::new(AtomicUsize::new(0)),
            stop_calls: Arc::new(AtomicUsize::new(0)),
            commands: Arc::new(Mutex::new(Vec::new())),
        }
    }
}

impl AccountHooks for TestAccountHooks {
    fn stop(&mut self) {
        self.stop_calls.fetch_add(1, Ordering::SeqCst);
    }
    fn choose_identity(&mut self, use_account: bool) {
        self.choose_calls.lock().unwrap().push(use_account);
    }
    fn poll_ui_commands(&mut self) -> Vec<SocialCommand> {
        std::mem::take(&mut *self.commands.lock().unwrap())
    }
    fn on_local_settings_change(&mut self) {
        self.local_change_calls.fetch_add(1, Ordering::SeqCst);
    }
    fn on_settings_saved(&mut self, _settings: &AppSettings) {
        self.saved_calls.fetch_add(1, Ordering::SeqCst);
    }
}

struct TestStreamHooks {
    stop_calls: Arc<AtomicUsize>,
    mask_rects: MaskRectsLog,
    commands: Arc<Mutex<Vec<SocialCommand>>>,
}

impl TestStreamHooks {
    fn new() -> Self {
        Self {
            stop_calls: Arc::new(AtomicUsize::new(0)),
            mask_rects: Arc::new(Mutex::new(Vec::new())),
            commands: Arc::new(Mutex::new(Vec::new())),
        }
    }
}

impl StreamHooks for TestStreamHooks {
    fn stop_stream(&mut self) {
        self.stop_calls.fetch_add(1, Ordering::SeqCst);
    }
    fn viewer_names(&self) -> Vec<String> {
        vec!["Alice".to_string()]
    }
    fn poll_ui_commands(&mut self) -> Vec<SocialCommand> {
        std::mem::take(&mut *self.commands.lock().unwrap())
    }
    fn set_capture_mask_rects(&mut self, rects: Vec<(i32, i32, i32, i32)>) {
        self.mask_rects.lock().unwrap().push(rects);
    }
}

fn make_test_registry(platform: PlatformServices) -> (HostEventLoop, WindowRegistry) {
    let mut ev_loop = HostEventLoop::new(Box::new(HeadlessHostDriver::new()));
    let dispatcher = Arc::new(AppUiDispatcher::new(
        std::thread::current().id(),
        ev_loop.wake_queue(),
        ev_loop.waker(),
    ));
    let mut reg = WindowRegistry::new(
        RenderBackend::ForceCpu,
        platform,
        dispatcher,
        AppSettings::default(),
        0,
    );
    reg.open_notch(ev_loop.session_mut()).unwrap();
    reg.step_frame_with_session(Some(ev_loop.session_mut()), 0.0);
    (ev_loop, reg)
}

#[test]
fn platform_identity_seal_roundtrip_and_device_name() {
    let dir = TempDir::new().unwrap();
    let id = Arc::new(UnixIdentityPlatform::new(dir.path()));
    let seal = PlatformIdentitySeal::new(id);

    assert!(!seal.device_name().trim().is_empty());
    assert!(!seal.account_name().trim().is_empty());

    for entropy in [FriendsService::KEY_ENTROPY, AccountService::ENTROPY] {
        let secret = b"top-secret-identity-key";
        let protected = seal.protect(secret, entropy).expect("protect");
        let unprotected = seal.unprotect(&protected, entropy).expect("unprotect");
        assert_eq!(unprotected.as_slice(), secret);
        assert!(seal.unprotect(&protected, b"wrong").is_err());
    }
}

#[test]
fn platform_sharing_system_probes_free_bytes_and_lan() {
    let dir = TempDir::new().unwrap();
    let sys = PlatformSharingSystem::new();

    let free_existing = sys
        .available_free_bytes(dir.path())
        .expect("existing dir has free bytes");
    assert!(free_existing > 0);

    let nested = dir.path().join("does/not/exist/yet");
    let free_nested = sys
        .available_free_bytes(&nested)
        .expect("ancestors fallback returns free bytes");
    assert!(free_nested > 0);

    let _candidates = sys.lan_candidates();
    let targets = sys.ipv4_broadcast_targets(47811);
    assert!(!targets.is_empty());
    assert!(targets.iter().all(|t| t.port() == 47811));
}

#[test]
fn social_context_selftest_isolation_stays_offline_and_inert() {
    let ev_loop = HostEventLoop::new(Box::new(HeadlessHostDriver::new()));
    let dispatcher = Arc::new(AppUiDispatcher::new(
        std::thread::current().id(),
        ev_loop.wake_queue(),
        ev_loop.waker(),
    ));
    let mut ctx = AppContext::new(PlatformServices::none(), dispatcher);
    ctx.selftest_mode = true;

    let social = SocialContext::new(&ctx);
    assert!(ctx.gif_cache.is_offline());
    assert!(social.account.is_none());
    assert!(!social.is_started());
    assert!(!social.nearby.is_running());

    let mut sharing_hooks = SocialSharingHooks(Arc::clone(&social));
    let mut account_hooks = SocialAccountHooks(Arc::clone(&social));
    sharing_hooks.start(&ctx);
    account_hooks.start(&ctx);

    assert!(!social.is_started());
    assert!(!social.nearby.is_running());
    assert_eq!(ev_loop.drain_wake_queue(), 0);
}

#[test]
fn social_context_lifecycle_callbacks_and_settings_sync() {
    let dir = TempDir::new().unwrap();
    let _env_guard = HolmDataEnvGuard::set(dir.path());
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .unwrap();

    let ev_loop = HostEventLoop::new(Box::new(HeadlessHostDriver::new()));
    let dispatcher = Arc::new(AppUiDispatcher::new(
        std::thread::current().id(),
        ev_loop.wake_queue(),
        ev_loop.waker(),
    ));
    let mut platform = PlatformServices::none();
    platform.identity = Arc::new(UnixIdentityPlatform::new(dir.path()));

    let mut ctx = AppContext::new(platform, dispatcher);
    ctx.runtime_handle = Some(rt.handle().clone());
    ctx.settings.achievement_popups = true;
    ctx.settings.beam = false;

    let social = SocialContext::new_in_folder(&ctx, Some(dir.path().to_path_buf()));
    assert!(!social.is_started());
    assert!(!social.nearby.is_running());

    // Unlocking an achievement pushes ShowPeek + VerityCheer + RefreshHubView & wakes dispatcher
    {
        let mut book = social.achievements.lock().unwrap();
        let unlocked = book.add(AchievementBook::COLORS, 10);
        assert!(!unlocked.is_empty());
    }
    let cmds = social.drain_commands();
    assert!(cmds.iter().any(|c| matches!(c, SocialCommand::ShowPeek { .. })));
    assert!(cmds.contains(&SocialCommand::VerityCheer));
    assert!(cmds.contains(&SocialCommand::RefreshHubView));
    assert!(ev_loop.drain_wake_queue() > 0);

    // ChatStore::add triggers on_changed without deadlocking and updates unread_chat_count
    {
        let mut chats = social.chats.lock().unwrap();
        let msg = FriendMessage {
            id: "m1".to_string(),
            mine: false,
            text: "hello from friend".to_string(),
            gif: None,
            sent: 1_700_000_000,
            state: ChatState::Received,
            my_reaction: None,
            their_reaction: None,
        };
        assert!(chats.add("friend_key_1", msg, true));
    }
    let chat_cmds = social.drain_commands();
    assert!(chat_cmds.contains(&SocialCommand::RefreshHubBadges));
    assert!(chat_cmds.contains(&SocialCommand::RequestNotchApply));

    let mut sharing_hooks = SocialSharingHooks(Arc::clone(&social));
    assert_eq!(sharing_hooks.unread_chat_count(), 1);

    // Syncing UI settings preserves FriendsService-owned friends/keys
    {
        let mut s = social.settings.lock().unwrap();
        s.friends_key = Some("sealed-friend-key".to_string());
    }
    let ui_settings = AppSettings {
        profile_name: Some("Skokholm".to_string()),
        ..Default::default()
    };
    sharing_hooks.on_settings_saved(&ui_settings);
    {
        let s = social.settings.lock().unwrap();
        assert_eq!(s.profile_name.as_deref(), Some("Skokholm"));
        assert_eq!(s.friends_key.as_deref(), Some("sealed-friend-key"));
    }

    // Start & Stop lifecycle
    social.start_all();
    assert!(social.is_started());
    assert!(social.nearby.is_running());
    social.stop_all();
    assert!(!social.is_started());
    assert!(!social.nearby.is_running());
}

#[test]
fn window_registry_pumps_gifs_timer_and_unified_focus_clock() {
    let player = make_two_frame_gif_player();
    assert_eq!(player.current_frame_index(), 0);

    let focus_events = Arc::new(Mutex::new(Vec::new()));
    let closed_calls = Arc::new(AtomicUsize::new(0));
    let mut hooks = TestSharingHooks::new(vec![player.clone()]);
    hooks.focus_events = Arc::clone(&focus_events);
    hooks.closed_calls = Arc::clone(&closed_calls);

    let (mut ev_loop, mut reg) = make_test_registry(PlatformServices::none());
    reg.install_social_hooks(
        Box::new(hooks),
        Box::new(TestAccountHooks::new()),
        Box::new(TestStreamHooks::new()),
        false,
    );

    reg.open_settings(ev_loop.session_mut(), Some("chat"))
        .unwrap();
    reg.step_frame_with_session(Some(ev_loop.session_mut()), 0.0);

    assert!(
        reg.engine
            .motion
            .timers
            .get(&timers::TIMER_HUB_GIF_40MS)
            .is_some_and(|t| t.enabled),
        "TIMER_HUB_GIF_40MS must arm while HubWindow is open with active GIFs"
    );
    let timeout = reg.next_wait_timeout(0.0).expect("timer deadline armed");
    assert!(timeout <= Duration::from_millis(45));

    // Focus HubWindow at t = 0.01s -> unified now_ms must be 10 (not SystemTime::now)
    reg.handle_event(
        ev_loop.session_mut(),
        HostEvent::Focused {
            role: SurfaceRole::HubWindow,
            focused: true,
        },
        0.01,
    );
    assert_eq!(*focus_events.lock().unwrap(), vec![(true, 10)]);

    let renders_before = reg.surface_render_count(SurfaceRole::HubWindow);
    // Advance to t = 0.06s (60ms >= 50ms frame delay + 40ms floor)
    reg.step_frame_with_session(Some(ev_loop.session_mut()), 0.06);

    assert_eq!(player.current_frame_index(), 1);
    assert!(reg.surface_render_count(SurfaceRole::HubWindow) > renders_before);

    // Closing HubWindow releases decoded textures and disarms TIMER_HUB_GIF_40MS
    reg.close_surface(ev_loop.session_mut(), SurfaceRole::HubWindow);
    assert_eq!(closed_calls.load(Ordering::SeqCst), 1);
    assert_eq!(player.uploaded_frame_count(), 0);
    assert!(
        !reg.engine
            .motion
            .timers
            .get(&timers::TIMER_HUB_GIF_40MS)
            .is_some_and(|t| t.enabled)
    );
}

#[test]
fn window_registry_choose_identity_settings_sync_and_social_commands() {
    let dir = TempDir::new().unwrap();
    let _env_guard = HolmDataEnvGuard::set(dir.path());
    let sound = Arc::new(RecordingSound::new());
    let mut platform = PlatformServices::none();
    platform.sound = Arc::clone(&sound) as Arc<dyn SoundPlatform>;

    let (mut ev_loop, mut reg) = make_test_registry(platform);
    let mut sharing = TestSharingHooks::new(Vec::new());
    let sharing_stop = Arc::clone(&sharing.stop_calls);
    let sharing_saved = Arc::clone(&sharing.saved_settings_calls);
    let draft_applied = Arc::clone(&sharing.profile_draft_applied);
    let task_actions = Arc::clone(&sharing.task_actions);
    sharing.unread = 3;
    sharing.requests = 2;

    let account = TestAccountHooks::new();
    let choose_calls = Arc::clone(&account.choose_calls);
    let local_change_calls = Arc::clone(&account.local_change_calls);
    let acc_saved = Arc::clone(&account.saved_calls);
    let acc_stop = Arc::clone(&account.stop_calls);
    let acc_cmds = Arc::clone(&account.commands);

    let stream = TestStreamHooks::new();
    let stream_stop = Arc::clone(&stream.stop_calls);
    let mask_rects = Arc::clone(&stream.mask_rects);
    let stream_cmds = Arc::clone(&stream.commands);

    reg.install_social_hooks(
        Box::new(sharing),
        Box::new(account),
        Box::new(stream),
        false,
    );

    reg.open_settings(ev_loop.session_mut(), Some("general"))
        .unwrap();

    // Test real HubAction::ChooseIdentity { use_account: false } and { use_account: true } via UI clicks
    for (btn_label, expected_flag) in [
        ("Keep this computer's", false),
        ("Use the account's", true),
    ] {
        *acc_cmds.lock().unwrap() = vec![SocialCommand::ShowHubDialog(HubDialogRequest {
            kind_tag: "WhichFriendCode".to_string(),
            title: String::new(),
            message: String::new(),
            buttons: Vec::new(),
        })];
        reg.step_frame_with_session(Some(ev_loop.session_mut()), 0.1);
        assert_eq!(
            reg.hub.as_ref().unwrap().dialog_open,
            Some(DialogKind::WhichFriendCode)
        );
        let btn = {
            let sc = reg.engine.scene(SurfaceRole::HubWindow).unwrap();
            find_text_node_in(sc, sc.root, btn_label).expect(btn_label)
        };
        click_node(&mut reg, ev_loop.session_mut(), SurfaceRole::HubWindow, btn, 0.12);
        let _ = expected_flag;
    }
    assert_eq!(*choose_calls.lock().unwrap(), vec![false, true]);

    // SettingsApplied forwards profile draft + saved settings + account local change
    reg.hub
        .as_mut()
        .unwrap()
        .apply_changes(&mut reg.engine, &mut reg.state.settings, &reg.platform, 0.2);
    reg.step_frame_with_session(Some(ev_loop.session_mut()), 0.2);

    assert_eq!(draft_applied.load(Ordering::SeqCst), 1);
    assert_eq!(sharing_saved.load(Ordering::SeqCst), 1);
    assert_eq!(local_change_calls.load(Ordering::SeqCst), 1);
    assert_eq!(acc_saved.load(Ordering::SeqCst), 1);

    // Queue SocialCommands across AccountHooks and StreamHooks and verify execution
    let mut synced = reg.state.settings.clone();
    synced.profile_name = Some("SyncedUser".to_string());

    *acc_cmds.lock().unwrap() = vec![
        SocialCommand::ShowPeek {
            glyph: Some("\u{E8FA}".to_string()),
            title: "Wave".to_string(),
            subtitle: "Bob waved".to_string(),
            duration_s: 3.0,
        },
        SocialCommand::ShowTask {
            tag: "beam-1".to_string(),
            title: "Sending file".to_string(),
            detail: "50%".to_string(),
            extra_label: Some("Cancel".to_string()),
            primary_label: None,
            secondary_label: None,
            auto_hide_s: None,
        },
        SocialCommand::PlayIncomingFileWav,
        SocialCommand::VerityCheer,
        SocialCommand::OpenHubPage("chat".to_string()),
        SocialCommand::ShowHubDialog(HubDialogRequest {
            kind_tag: "WhichFriendCode".to_string(),
            title: String::new(),
            message: String::new(),
            buttons: Vec::new(),
        }),
        SocialCommand::SyncSettingsToUi(Box::new(synced)),
        SocialCommand::CopyToClipboard("HOLM-TEST".to_string()),
    ];
    *stream_cmds.lock().unwrap() = vec![
        SocialCommand::OpenStreamViewer {
            friend_key: "k1".to_string(),
            friend_name: "Alice".to_string(),
            initials: Some("AL".to_string()),
            color_hex: Some("#30D158".to_string()),
        },
        SocialCommand::OpenStreamBadge,
        SocialCommand::UpdateStreamMask,
        SocialCommand::StreamViewerEnded("Stream ended".to_string()),
        SocialCommand::CloseStreamBadge,
        SocialCommand::HideTask,
    ];

    reg.step_frame_with_session(Some(ev_loop.session_mut()), 0.3);

    assert_eq!(sound.wav_calls.load(Ordering::SeqCst), 1);
    assert_eq!(reg.hub.as_ref().unwrap().current_page, "chat");
    assert_eq!(
        reg.hub.as_ref().unwrap().dialog_open,
        Some(DialogKind::WhichFriendCode)
    );
    assert_eq!(reg.state.settings.profile_name.as_deref(), Some("SyncedUser"));
    assert_eq!(
        ev_loop.session().clipboard().read_text().as_deref(),
        Some("HOLM-TEST")
    );
    assert!(reg.stream_viewer.is_some());
    assert!(reg.stream_badge.is_none()); // opened then closed
    assert!(!mask_rects.lock().unwrap().is_empty());
    assert!(!mask_rects.lock().unwrap()[0].is_empty());
    assert!(reg.notch.as_ref().unwrap().notify.task.is_none());
    assert!(reg.notch.as_ref().unwrap().notify.peek.is_some());

    // ShowTask extra button routes through NotifyCenterController::invoke_task_extra -> WindowRegistry -> on_task_action
    *acc_cmds.lock().unwrap() = vec![SocialCommand::ShowTask {
        tag: "task-tag".to_string(),
        title: "Incoming".to_string(),
        detail: "1 file".to_string(),
        extra_label: Some("Open".to_string()),
        primary_label: None,
        secondary_label: None,
        auto_hide_s: None,
    }];
    reg.step_frame_with_session(Some(ev_loop.session_mut()), 0.4);
    reg.notch.as_ref().unwrap().notify.invoke_task_extra();
    reg.step_frame_with_session(Some(ev_loop.session_mut()), 0.45);
    assert_eq!(
        *task_actions.lock().unwrap(),
        vec![("task-tag".to_string(), 0)]
    );

    // PickFiles command routes selected paths to SharingHooks::on_files_picked
    {
        let pick_loop = HostEventLoop::new(Box::new(HeadlessHostDriver::new()));
        let mut picker = PickingSession {
            inner: HeadlessSession::new(pick_loop.waker()),
        };
        let mut p_reg = WindowRegistry::new(
            RenderBackend::ForceCpu,
            PlatformServices::none(),
            Arc::new(AppUiDispatcher::new(
                std::thread::current().id(),
                pick_loop.wake_queue(),
                pick_loop.waker(),
            )),
            AppSettings::default(),
            0,
        );
        p_reg.open_notch(&mut picker).unwrap();
        let sh = TestSharingHooks::new(Vec::new());
        let pf = Arc::clone(&sh.picked_files);
        *sh.commands.lock().unwrap() = vec![SocialCommand::PickFiles {
            title: "Pick".to_string(),
            multiple: true,
            tag: "beam-files".to_string(),
        }];
        p_reg.install_social_hooks(
            Box::new(sh),
            Box::new(TestAccountHooks::new()),
            Box::new(TestStreamHooks::new()),
            false,
        );
        p_reg.step_frame_with_session(Some(&mut picker), 0.1);
        let request = p_reg.state.file_picks.last_request();
        p_reg.handle_event(
            &mut picker,
            HostEvent::FilesPicked {
                request,
                paths: vec![PathBuf::from("/home/user/doc.pdf")],
            },
            0.12,
        );
        assert_eq!(
            *pf.lock().unwrap(),
            vec![(
                "beam-files".to_string(),
                vec![PathBuf::from("/home/user/doc.pdf")]
            )]
        );
    }

    // Verify shutdown_services on CloseRequested(OverlayNotch) stops all 3 hook surfaces
    let ctrl = reg.handle_event(
        ev_loop.session_mut(),
        HostEvent::CloseRequested(SurfaceRole::OverlayNotch),
        0.5,
    );
    assert_eq!(ctrl, LoopControl::Exit);
    assert_eq!(stream_stop.load(Ordering::SeqCst), 1);
    assert_eq!(sharing_stop.load(Ordering::SeqCst), 1);
    assert_eq!(acc_stop.load(Ordering::SeqCst), 1);
}

struct HolmDataEnvGuard {
    prev_data: Option<OsString>,
    prev_xdg: Option<OsString>,
    prev_ro: bool,
    _lock: MutexGuard<'static, ()>,
}

impl HolmDataEnvGuard {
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

impl Drop for HolmDataEnvGuard {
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

#[test]
fn settings_saves_preserve_friends_identity_and_friends_on_disk() {
    let dir = TempDir::new().unwrap();
    let _env_guard = HolmDataEnvGuard::set(dir.path());

    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .unwrap();

    let mut platform = PlatformServices::none();
    platform.identity = Arc::new(UnixIdentityPlatform::new(dir.path()));

    let (mut ev_loop, mut reg) = make_test_registry(platform.clone());
    reg.set_runtime_handle(rt.handle().clone());

    let social = SocialContext::new_in_folder(&reg.app_context(), Some(dir.path().to_path_buf()));
    let alice = FriendIdentity::create("Alice", None).unwrap().as_friend();
    {
        let _rt_guard = rt.enter();
        social.friends.ensure_me().expect("ensure_me succeeds");
        social.friends.replace_friends(vec![alice.clone()]);
        let _ = social.friends.device_id();
    }

    let baseline = AppSettings::load_in(dir.path());
    let expected_key = baseline.friends_key.clone().expect("friends_key persisted");
    let expected_topic = baseline
        .friends_topic
        .clone()
        .expect("friends_topic persisted");
    assert_eq!(baseline.friends.len(), 1);
    assert_eq!(baseline.friends[0].key, alice.key);

    // Intentionally leave `reg.state.settings` stale (no friends_key/friends_topic/friends)
    assert!(reg.state.settings.friends_key.is_none());
    assert!(reg.state.settings.friends.is_empty());

    reg.install_social_hooks(
        Box::new(SocialSharingHooks(Arc::clone(&social))),
        Box::new(SocialAccountHooks(Arc::clone(&social))),
        Box::new(SocialStreamHooks(Arc::clone(&social))),
        false,
    );

    // 1. HubAction::SettingsApplied must merge & preserve FriendsService-owned fields on disk
    reg.open_settings(ev_loop.session_mut(), Some("general"))
        .unwrap();
    let hub = reg.hub.as_mut().unwrap();
    hub.switches.toggle_key(SettingKey::MiniIdle, false, 0.2);
    hub.apply_changes(&mut reg.engine, &mut reg.state.settings, &reg.platform, 0.2);
    reg.step_frame_with_session(Some(ev_loop.session_mut()), 0.2);

    let after_apply = AppSettings::load_in(dir.path());
    assert_eq!(after_apply.friends_key.as_deref(), Some(expected_key.as_str()));
    assert_eq!(
        after_apply.friends_topic.as_deref(),
        Some(expected_topic.as_str())
    );
    assert_eq!(after_apply.friends.len(), 1);
    assert_eq!(after_apply.friends[0].key, alice.key);
    assert!(after_apply.mini_idle);

    // 2. HubAction::ResetNotchPosition must also preserve FriendsService-owned fields on disk
    reg.state.settings.notch_position = Some(0.25);
    let reset_btn = {
        let sc = reg.engine.scene(SurfaceRole::HubWindow).unwrap();
        find_text_node_in(sc, sc.root, "Reset Position").expect("Reset Position button")
    };
    click_node(&mut reg, ev_loop.session_mut(), SurfaceRole::HubWindow, reset_btn, 0.3);
    reg.step_frame_with_session(Some(ev_loop.session_mut()), 0.35);

    let after_reset = AppSettings::load_in(dir.path());
    assert_eq!(after_reset.notch_position, None);
    assert_eq!(after_reset.friends_key.as_deref(), Some(expected_key.as_str()));
    assert_eq!(
        after_reset.friends_topic.as_deref(),
        Some(expected_topic.as_str())
    );
    assert_eq!(after_reset.friends.len(), 1);

    // 3. NotchCommand::SaveSettings (via notch context menu toggle) must preserve them too
    let prev_bounce = reg.state.settings.bounce;
    reg.handle_event(
        ev_loop.session_mut(),
        HostEvent::MenuSelected {
            role: SurfaceRole::OverlayNotch,
            id: "custom_bounce".to_string(),
        },
        0.4,
    );
    let after_notch_save = AppSettings::load_in(dir.path());
    assert_eq!(after_notch_save.bounce, !prev_bounce);
    assert_eq!(
        after_notch_save.friends_key.as_deref(),
        Some(expected_key.as_str())
    );
    assert_eq!(
        after_notch_save.friends_topic.as_deref(),
        Some(expected_topic.as_str())
    );
    assert_eq!(after_notch_save.friends.len(), 1);
}

#[test]
fn sync_settings_from_ui_does_not_resurrect_cleared_friends_lists() {
    let dir = TempDir::new().unwrap();
    let _env_guard = HolmDataEnvGuard::set(dir.path());
    let ev_loop = HostEventLoop::new(Box::new(HeadlessHostDriver::new()));
    let dispatcher = Arc::new(AppUiDispatcher::new(
        std::thread::current().id(),
        ev_loop.wake_queue(),
        ev_loop.waker(),
    ));
    let mut platform = PlatformServices::none();
    platform.identity = Arc::new(UnixIdentityPlatform::new(dir.path()));
    let ctx = AppContext::new(platform, dispatcher);
    let social = SocialContext::new_in_folder(&ctx, Some(dir.path().to_path_buf()));

    let stale_ui_settings = {
        let mut s = social.settings.lock().unwrap();
        s.friends_key = Some("sealed-key".to_string());
        s.friends_topic = Some("wnf-topic123".to_string());
        s.friends_server = Some("https://relay.holmnotch.ch".to_string());
        s.friends_since = Some(100);
        s.friends_relay = true;
        s.friends_relay_since = Some(200);
        s.device_id = Some("0123456789abcdef0123456789abcdef".to_string());
        s.friends = vec![Friend {
            name: "Alice".to_string(),
            topic: "wnf-alice".to_string(),
            key: "alice-key".to_string(),
            ..Default::default()
        }];
        s.friend_invites = vec![OwnInvite {
            code: "HOLM-AAAA-BBBB-CCCC-DDDD".to_string(),
            proof: "proof".to_string(),
            expires: 9999,
        }];
        s.incoming_friend_requests = vec![PendingFriendRequest {
            request_id: "req-in".to_string(),
            card: Friend::default(),
            sent: 10,
            by_invite: false,
        }];
        s.pending_friend_requests = vec![PendingFriendRequest {
            request_id: "req-out".to_string(),
            card: Friend::default(),
            sent: 11,
            by_invite: true,
        }];
        s.send_queue = vec![QueuedSend {
            id: "q1".to_string(),
            friend_key: "alice-key".to_string(),
            friend_name: "Alice".to_string(),
            paths: vec!["/tmp/a.txt".to_string()],
            text: false,
            queued_utc: "2026-01-01T00:00:00Z".to_string(),
            asked_utc: None,
            noted_utc: None,
        }];
        s.friends_seen = vec!["msg-1".to_string()];

        let mut ui = s.clone();
        ui.mini_idle = true;
        ui
    };

    // Simulate FriendsService emptying all 6 lists + clearing server/relay before UI saves
    {
        let mut s = social.settings.lock().unwrap();
        s.friends.clear();
        s.friend_invites.clear();
        s.incoming_friend_requests.clear();
        s.pending_friend_requests.clear();
        s.send_queue.clear();
        s.friends_seen.clear();
        s.friends_server = None;
        s.friends_relay = false;
    }

    social.sync_settings_from_ui(&stale_ui_settings);

    let s = social.settings.lock().unwrap();
    assert!(s.mini_idle, "UI toggle must still apply");
    assert!(s.friends.is_empty(), "cleared friends must stay empty");
    assert!(
        s.friend_invites.is_empty(),
        "cleared friend_invites must stay empty"
    );
    assert!(
        s.incoming_friend_requests.is_empty(),
        "cleared incoming_friend_requests must stay empty"
    );
    assert!(
        s.pending_friend_requests.is_empty(),
        "cleared pending_friend_requests must stay empty"
    );
    assert!(s.send_queue.is_empty(), "cleared send_queue must stay empty");
    assert!(
        s.friends_seen.is_empty(),
        "cleared friends_seen must stay empty"
    );
    assert!(s.friends_server.is_none());
    assert!(!s.friends_relay);
    assert_eq!(s.friends_key.as_deref(), Some("sealed-key"));
    assert_eq!(s.friends_topic.as_deref(), Some("wnf-topic123"));
}

#[test]
fn update_stream_mask_uses_centered_notch_pill_and_scaled_badge_in_physical_pixels_on_hidpi() {
    let mut driver = HeadlessHostDriver::new();
    driver.session_concrete_mut().set_monitors(vec![ScreenMonitorInfo {
        id: "hidpi-0".to_string(),
        name: "4K 2x".to_string(),
        bounds_px: HitRect::new(0, 0, 3840, 2160),
        work_area_px: HitRect::new(0, 0, 3840, 2120),
        scale: 2.0,
        is_primary: true,
    }]);

    let mut ev_loop = HostEventLoop::new(Box::new(driver));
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
    reg.open_notch(ev_loop.session_mut()).unwrap();
    reg.step_frame_with_session(Some(ev_loop.session_mut()), 0.0);

    let stream = TestStreamHooks::new();
    let mask_rects = Arc::clone(&stream.mask_rects);
    let stream_cmds = Arc::clone(&stream.commands);
    reg.install_social_hooks(
        Box::new(TestSharingHooks::new(Vec::new())),
        Box::new(TestAccountHooks::new()),
        Box::new(stream),
        false,
    );

    *stream_cmds.lock().unwrap() = vec![
        SocialCommand::OpenStreamBadge,
        SocialCommand::UpdateStreamMask,
    ];
    reg.step_frame_with_session(Some(ev_loop.session_mut()), 0.1);

    let batches = mask_rects.lock().unwrap();
    assert_eq!(batches.len(), 1);
    let rects = &batches[0];
    // 150x30 idle notch at 2.0x on 3840x2160 => physical [1770..2070] x [0..60]
    // 220x32 StreamBadge at 2.0x => centered at x=(3840-440)/2=1700, y=40*2=80, size 440x64
    assert_eq!(rects, &vec![(1770, 0, 300, 60), (1700, 80, 440, 64)]);
    drop(batches);

    // Opening HubWindow adds HubWindow physical bounds (940, 320, 1960, 1480)
    reg.open_settings(ev_loop.session_mut(), Some("general"))
        .unwrap();
    *stream_cmds.lock().unwrap() = vec![SocialCommand::UpdateStreamMask];
    reg.step_frame_with_session(Some(ev_loop.session_mut()), 0.2);

    let batches = mask_rects.lock().unwrap();
    assert_eq!(batches.len(), 2);
    assert_eq!(
        batches[1],
        vec![
            (1770, 0, 300, 60),
            (1700, 80, 440, 64),
            (940, 320, 1960, 1480),
        ]
    );
}

#[test]
fn available_free_bytes_handles_relative_nonexistent_path_and_start_all_retries_with_tokio() {
    let sys = PlatformSharingSystem::new();
    let free = sys
        .available_free_bytes(Path::new("definitely_nonexistent_rel_a/b/c"))
        .expect("relative nonexistent path falls back to current dir");
    assert!(free > 0);

    let dir = TempDir::new().unwrap();
    let _env_guard = HolmDataEnvGuard::set(dir.path());
    let ev_loop = HostEventLoop::new(Box::new(HeadlessHostDriver::new()));
    let dispatcher = Arc::new(AppUiDispatcher::new(
        std::thread::current().id(),
        ev_loop.wake_queue(),
        ev_loop.waker(),
    ));
    let mut platform = PlatformServices::none();
    platform.identity = Arc::new(UnixIdentityPlatform::new(dir.path()));

    let mut ctx = AppContext::new(platform, dispatcher);
    ctx.runtime_handle = None;
    ctx.selftest_mode = false;
    // Nearby only runs while Beam is on (C# StartSharing).
    ctx.settings.beam = true;

    let social = SocialContext::new_in_folder(&ctx, Some(dir.path().to_path_buf()));

    // Calling start_all() without Tokio must NOT lock out future start_all() calls
    social.start_all();
    assert!(!social.is_started());
    assert!(!social.nearby.is_running());

    // Entering a Tokio runtime allows start_all() to succeed on retry
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .unwrap();
    {
        let _guard = rt.enter();
        social.start_all();
        assert!(social.is_started());
        assert!(social.nearby.is_running());
    }

    social.stop_all();
    assert!(!social.is_started());
    assert!(!social.nearby.is_running());
}

fn expand_notch_via_pointer(
    reg: &mut WindowRegistry,
    session: &mut dyn HostSession,
    base_t: f64,
) {
    let enter_x = reg.notch.as_ref().unwrap().shape.window_width * 0.5;
    reg.handle_event(
        session,
        HostEvent::PointerEnter {
            role: SurfaceRole::OverlayNotch,
            x: enter_x,
            y: 20.0,
        },
        base_t,
    );
    reg.step_frame_with_session(Some(session), base_t + 0.16);
    assert_eq!(reg.state.notch_state, NotchState::Expanded);
    // Converge layout & springs so expanded tool/live widgets have valid window_rect bounds
    for i in 1..=30 {
        reg.step_frame_with_session(Some(session), base_t + 0.16 + (i as f64) * 0.016);
    }
}

#[test]
fn notch_collapse_save_notes_and_timer_preserve_friends_on_disk() {
    let dir = TempDir::new().unwrap();
    let _env_guard = HolmDataEnvGuard::set(dir.path());

    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .unwrap();

    let mut platform = PlatformServices::none();
    platform.identity = Arc::new(UnixIdentityPlatform::new(dir.path()));

    let (mut ev_loop, mut reg) = make_test_registry(platform);
    reg.set_runtime_handle(rt.handle().clone());

    let social = SocialContext::new_in_folder(&reg.app_context(), Some(dir.path().to_path_buf()));
    let alice = FriendIdentity::create("Alice", None).unwrap().as_friend();
    let bob = FriendIdentity::create("Bob", None).unwrap().as_friend();
    {
        let _rt_guard = rt.enter();
        social.friends.ensure_me().expect("ensure_me succeeds");
        social.friends.replace_friends(vec![alice.clone()]);
    }

    let baseline = AppSettings::load_in(dir.path());
    let expected_key = baseline.friends_key.clone().expect("friends_key persisted");
    let expected_topic = baseline
        .friends_topic
        .clone()
        .expect("friends_topic persisted");
    assert_eq!(baseline.friends.len(), 1);

    // Intentionally leave `reg.state.settings` stale
    assert!(reg.state.settings.friends_key.is_none());
    assert!(reg.state.settings.friends.is_empty());

    reg.install_social_hooks(
        Box::new(SocialSharingHooks(Arc::clone(&social))),
        Box::new(SocialAccountHooks(Arc::clone(&social))),
        Box::new(SocialStreamHooks(Arc::clone(&social))),
        false,
    );

    // 1. Expand notch -> open Notes -> type note -> fire TIMER_NOTES_SAVE_800MS
    expand_notch_via_pointer(&mut reg, ev_loop.session_mut(), 1.0);
    let notes_btn = reg
        .notch
        .as_ref()
        .unwrap()
        .tools
        .tool_buttons
        .iter()
        .find(|(label, _, _)| label == "notes")
        .map(|(_, nid, _)| *nid)
        .expect("Notes toolbar button");
    click_node(&mut reg, ev_loop.session_mut(), SurfaceRole::OverlayNotch, notes_btn, 2.0);
    reg.step_frame_with_session(Some(ev_loop.session_mut()), 2.05);
    assert_eq!(reg.state.active_tool, ActiveTool::Notes);

    let notes_input = reg.notch.as_ref().unwrap().tools.notes_input;
    click_node(&mut reg, ev_loop.session_mut(), SurfaceRole::OverlayNotch, notes_input, 2.1);
    reg.handle_event(
        ev_loop.session_mut(),
        HostEvent::TextInput {
            role: SurfaceRole::OverlayNotch,
            text: "keep friends safe".to_string(),
        },
        2.15,
    );
    // Make `reg.state.settings` stale right before TIMER_NOTES_SAVE_800MS fires
    reg.state.settings.friends_key = None;
    reg.state.settings.friends_topic = None;
    reg.state.settings.friends.clear();

    // Advance past 800ms debounce so `notch.on_timer_fired(TIMER_NOTES_SAVE_800MS)` fires
    reg.step_frame_with_session(Some(ev_loop.session_mut()), 3.1);

    let after_timer = AppSettings::load_in(dir.path());
    assert_eq!(after_timer.note_text, "keep friends safe");
    assert_eq!(after_timer.friends_key.as_deref(), Some(expected_key.as_str()));
    assert_eq!(
        after_timer.friends_topic.as_deref(),
        Some(expected_topic.as_str())
    );
    assert_eq!(after_timer.friends.len(), 1);
    assert_eq!(after_timer.friends[0].key, alice.key);

    // 2. Add a second friend to `FriendsService` and make `reg.state.settings` stale,
    //    then collapse notch via `KeyDown::Escape` -> `NotchWindow::apply_state` -> `save_notes`
    {
        let _rt_guard = rt.enter();
        social
            .friends
            .replace_friends(vec![alice.clone(), bob.clone()]);
    }
    reg.state.settings.friends_key = None;
    reg.state.settings.friends_topic = None;
    reg.state.settings.friends.clear();

    // First Escape ends typing inside Notes; then stale UI settings and send second Escape
    // to collapse notch via `NotchWindow::apply_state` -> `tools.save_notes` -> `settings.save()`
    reg.handle_event(
        ev_loop.session_mut(),
        HostEvent::KeyDown {
            role: SurfaceRole::OverlayNotch,
            key: KeyCode::Escape,
            modifiers: Modifiers::default(),
        },
        3.2,
    );
    assert!(!reg.state.typing);
    reg.state.settings.friends_key = None;
    reg.state.settings.friends_topic = None;
    reg.state.settings.friends.clear();

    reg.handle_event(
        ev_loop.session_mut(),
        HostEvent::KeyDown {
            role: SurfaceRole::OverlayNotch,
            key: KeyCode::Escape,
            modifiers: Modifiers::default(),
        },
        3.25,
    );
    assert_ne!(reg.state.notch_state, NotchState::Expanded);

    let after_collapse = AppSettings::load_in(dir.path());
    assert_eq!(
        after_collapse.friends_key.as_deref(),
        Some(expected_key.as_str())
    );
    assert_eq!(
        after_collapse.friends_topic.as_deref(),
        Some(expected_topic.as_str())
    );
    assert_eq!(after_collapse.friends.len(), 2);
    assert!(after_collapse.friends.iter().any(|f| f.key == alice.key));
    assert!(after_collapse.friends.iter().any(|f| f.key == bob.key));
}

#[test]
fn notch_reminder_add_and_delete_preserve_friends_on_disk() {
    let dir = TempDir::new().unwrap();
    let _env_guard = HolmDataEnvGuard::set(dir.path());

    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .unwrap();

    let mut platform = PlatformServices::none();
    platform.identity = Arc::new(UnixIdentityPlatform::new(dir.path()));

    let (mut ev_loop, mut reg) = make_test_registry(platform);
    reg.set_runtime_handle(rt.handle().clone());

    let social = SocialContext::new_in_folder(&reg.app_context(), Some(dir.path().to_path_buf()));
    let alice = FriendIdentity::create("Alice", None).unwrap().as_friend();
    let bob = FriendIdentity::create("Bob", None).unwrap().as_friend();
    {
        let _rt_guard = rt.enter();
        social.friends.ensure_me().expect("ensure_me succeeds");
        social.friends.replace_friends(vec![alice.clone()]);
    }

    let baseline = AppSettings::load_in(dir.path());
    let expected_key = baseline.friends_key.clone().expect("friends_key persisted");
    let expected_topic = baseline
        .friends_topic
        .clone()
        .expect("friends_topic persisted");

    assert!(reg.state.settings.friends_key.is_none());
    assert!(reg.state.settings.friends.is_empty());

    reg.install_social_hooks(
        Box::new(SocialSharingHooks(Arc::clone(&social))),
        Box::new(SocialAccountHooks(Arc::clone(&social))),
        Box::new(SocialStreamHooks(Arc::clone(&social))),
        false,
    );

    // 1. Expand notch -> open Reminders -> add reminder via real UI input + Enter
    expand_notch_via_pointer(&mut reg, ev_loop.session_mut(), 1.0);
    let reminders_btn = reg
        .notch
        .as_ref()
        .unwrap()
        .tools
        .tool_buttons
        .iter()
        .find(|(label, _, _)| label == "reminders")
        .map(|(_, nid, _)| *nid)
        .expect("Reminders toolbar button");
    click_node(
        &mut reg,
        ev_loop.session_mut(),
        SurfaceRole::OverlayNotch,
        reminders_btn,
        2.0,
    );
    reg.step_frame_with_session(Some(ev_loop.session_mut()), 2.05);
    assert_eq!(reg.state.active_tool, ActiveTool::Reminders);

    let reminders_input = reg.notch.as_ref().unwrap().tools.reminders_input;
    click_node(
        &mut reg,
        ev_loop.session_mut(),
        SurfaceRole::OverlayNotch,
        reminders_input,
        2.1,
    );
    reg.handle_event(
        ev_loop.session_mut(),
        HostEvent::TextInput {
            role: SurfaceRole::OverlayNotch,
            text: "20 min laundry".to_string(),
        },
        2.15,
    );
    reg.handle_event(
        ev_loop.session_mut(),
        HostEvent::KeyDown {
            role: SurfaceRole::OverlayNotch,
            key: KeyCode::Enter,
            modifiers: Modifiers::default(),
        },
        2.2,
    );
    reg.step_frame_with_session(Some(ev_loop.session_mut()), 2.25);

    let after_add = AppSettings::load_in(dir.path());
    assert_eq!(after_add.reminder_list.len(), 1);
    assert_eq!(after_add.friends_key.as_deref(), Some(expected_key.as_str()));
    assert_eq!(
        after_add.friends_topic.as_deref(),
        Some(expected_topic.as_str())
    );
    assert_eq!(after_add.friends.len(), 1);

    // 2. Add a second friend to `FriendsService`, make `reg.state.settings` stale,
    //    wait past 400ms remove_reminder debounce, and click the real delete button (`\u{E711}`)
    {
        let _rt_guard = rt.enter();
        social
            .friends
            .replace_friends(vec![alice.clone(), bob.clone()]);
    }
    reg.state.settings.friends_key = None;
    reg.state.settings.friends_topic = None;
    reg.state.settings.friends.clear();

    reg.step_frame_with_session(Some(ev_loop.session_mut()), 2.9);

    let delete_btn = {
        let sc = reg.engine.scene(SurfaceRole::OverlayNotch).unwrap();
        let scroll = reg.notch.as_ref().unwrap().tools.reminders_scroll;
        let row = *sc
            .nodes
            .get(scroll)
            .unwrap()
            .children
            .first()
            .expect("reminder row exists");
        *sc.nodes
            .get(row)
            .unwrap()
            .children
            .last()
            .expect("delete button is last child of reminder row")
    };
    click_node(
        &mut reg,
        ev_loop.session_mut(),
        SurfaceRole::OverlayNotch,
        delete_btn,
        3.0,
    );
    reg.step_frame_with_session(Some(ev_loop.session_mut()), 3.05);

    let after_delete = AppSettings::load_in(dir.path());
    assert!(
        after_delete.reminder_list.is_empty(),
        "real UI delete button click must remove reminder"
    );
    assert_eq!(
        after_delete.friends_key.as_deref(),
        Some(expected_key.as_str())
    );
    assert_eq!(
        after_delete.friends_topic.as_deref(),
        Some(expected_topic.as_str())
    );
    assert_eq!(after_delete.friends.len(), 2);
    assert!(after_delete.friends.iter().any(|f| f.key == alice.key));
    assert!(after_delete.friends.iter().any(|f| f.key == bob.key));
}

#[test]
fn notch_notifications_and_hub_design_saves_preserve_friends_on_disk() {
    let dir = TempDir::new().unwrap();
    let _env_guard = HolmDataEnvGuard::set(dir.path());

    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .unwrap();

    let mut platform = PlatformServices::none();
    platform.identity = Arc::new(UnixIdentityPlatform::new(dir.path()));

    let (mut ev_loop, mut reg) = make_test_registry(platform);
    reg.set_runtime_handle(rt.handle().clone());

    let social = SocialContext::new_in_folder(&reg.app_context(), Some(dir.path().to_path_buf()));
    let alice = FriendIdentity::create("Alice", None).unwrap().as_friend();
    {
        let _rt_guard = rt.enter();
        social.friends.ensure_me().expect("ensure_me succeeds");
        social.friends.replace_friends(vec![alice.clone()]);
    }

    let baseline = AppSettings::load_in(dir.path());
    let expected_key = baseline.friends_key.clone().expect("friends_key persisted");
    let expected_topic = baseline
        .friends_topic
        .clone()
        .expect("friends_topic persisted");

    reg.install_social_hooks(
        Box::new(SocialSharingHooks(Arc::clone(&social))),
        Box::new(SocialAccountHooks(Arc::clone(&social))),
        Box::new(SocialStreamHooks(Arc::clone(&social))),
        false,
    );

    // 1. Ingest 2 Slack notifications into Notch inbox, expand notch, and test MarkItemRead + ClearAll
    let now_utc = Timestamp::now();
    {
        let notch = reg.notch.as_mut().unwrap();
        notch.notify.inbox.start_watching(now_utc);
        let snap = NotificationSnapshot {
            toasts: Some(vec![
                SystemNotification {
                    id: 101,
                    app_id: Some("com.tinyspeck.slackmacgap".to_string()),
                    app_name: Some("Slack".to_string()),
                    time: now_utc,
                    lines: vec!["Alice".to_string(), "Ping 1".to_string()],
                },
                SystemNotification {
                    id: 102,
                    app_id: Some("com.squirrel.Discord.Discord".to_string()),
                    app_name: Some("Discord".to_string()),
                    time: now_utc,
                    lines: vec!["Bob".to_string(), "Ping 2".to_string()],
                },
            ]),
            badges: None,
            revisions: None,
        };
        assert!(notch.notify.inbox.apply(&snap, true, &[]));
    }

    expand_notch_via_pointer(&mut reg, ev_loop.session_mut(), 1.0);

    // Stale UI settings before dismissing a message row (NotifyAction::MarkAppRead)
    reg.state.settings.friends_key = None;
    reg.state.settings.friends_topic = None;
    reg.state.settings.friends.clear();

    // The close button shows in the count's place while the pointer is over the row.
    let (row, close_btn) = {
        let sc = reg.engine.scene(SurfaceRole::OverlayNotch).unwrap();
        let dyn_rows = reg.notch.as_ref().unwrap().notify.nodes.unwrap().dynamic_rows;
        let row = *sc
            .nodes
            .get(dyn_rows)
            .unwrap()
            .children
            .first()
            .expect("notification row rendered");
        let close = *sc
            .nodes
            .get(row)
            .unwrap()
            .children
            .last()
            .expect("close button is the last child of a notification row");
        (row, close)
    };
    let row_rect = reg.engine.scene(SurfaceRole::OverlayNotch).unwrap().nodes.get(row).unwrap().window_rect;
    reg.handle_event(
        ev_loop.session_mut(),
        HostEvent::PointerMove {
            role: SurfaceRole::OverlayNotch,
            x: f64::from(row_rect.x + row_rect.width * 0.5),
            y: f64::from(row_rect.y + row_rect.height * 0.5),
        },
        1.95,
    );
    reg.step_frame_with_session(Some(ev_loop.session_mut()), 1.97);
    click_node(
        &mut reg,
        ev_loop.session_mut(),
        SurfaceRole::OverlayNotch,
        close_btn,
        2.0,
    );
    reg.step_frame_with_session(Some(ev_loop.session_mut()), 2.05);

    let after_mark_read = AppSettings::load_in(dir.path());
    assert_eq!(after_mark_read.read_toasts.len(), 1);
    assert_eq!(
        after_mark_read.friends_key.as_deref(),
        Some(expected_key.as_str())
    );
    assert_eq!(
        after_mark_read.friends_topic.as_deref(),
        Some(expected_topic.as_str())
    );
    assert_eq!(after_mark_read.friends.len(), 1);

    // Stale UI settings before clicking "Clear all" (NotifyAction::ClearAllNotifications)
    reg.state.settings.friends_key = None;
    reg.state.settings.friends_topic = None;
    reg.state.settings.friends.clear();

    let clear_btn = reg.notch.as_ref().unwrap().notify.nodes.unwrap().clear_btn_node;
    click_node(
        &mut reg,
        ev_loop.session_mut(),
        SurfaceRole::OverlayNotch,
        clear_btn,
        2.2,
    );
    reg.step_frame_with_session(Some(ev_loop.session_mut()), 2.25);

    let after_clear_all = AppSettings::load_in(dir.path());
    assert_eq!(after_clear_all.read_toasts.len(), 2);
    assert_eq!(
        after_clear_all.friends_key.as_deref(),
        Some(expected_key.as_str())
    );
    assert_eq!(
        after_clear_all.friends_topic.as_deref(),
        Some(expected_topic.as_str())
    );
    assert_eq!(after_clear_all.friends.len(), 1);

    // 2. DesignPage click + ColorPickerAction::Picked + HubAction::PickDesignFile all preserve friends on disk
    reg.open_settings(ev_loop.session_mut(), Some("design"))
        .unwrap();
    reg.step_frame_with_session(Some(ev_loop.session_mut()), 2.3);

    reg.state.settings.friends_key = None;
    reg.state.settings.friends_topic = None;
    reg.state.settings.friends.clear();

    let aero_btn = {
        let sc = reg.engine.scene(SurfaceRole::HubWindow).unwrap();
        find_text_node_in(sc, sc.root, "Frutiger Aero").expect("Frutiger Aero design card")
    };
    click_node(
        &mut reg,
        ev_loop.session_mut(),
        SurfaceRole::HubWindow,
        aero_btn,
        2.35,
    );
    reg.step_frame_with_session(Some(ev_loop.session_mut()), 2.4);

    let after_design_pick = AppSettings::load_in(dir.path());
    assert_eq!(after_design_pick.design, "aero");
    assert_eq!(
        after_design_pick.friends_key.as_deref(),
        Some(expected_key.as_str())
    );
    assert_eq!(
        after_design_pick.friends_topic.as_deref(),
        Some(expected_topic.as_str())
    );
    assert_eq!(after_design_pick.friends.len(), 1);

    // ColorPickerAction::Picked for DesignPage
    reg.state.settings.friends_key = None;
    reg.state.settings.friends_topic = None;
    reg.state.settings.friends.clear();
    let dummy_shot = holm_platform::ScreenImage {
        width: 4,
        height: 4,
        bgra: vec![0xFF; 4 * 4 * 4],
    };
    reg.open_color_picker_with_image(ev_loop.session_mut(), dummy_shot, true)
        .unwrap();
    reg.handle_event(
        ev_loop.session_mut(),
        HostEvent::PointerDown {
            role: SurfaceRole::ColorPickerOverlay,
            x: 2.0,
            y: 2.0,
            button: PointerButton::Left,
            click_count: 1,
        },
        2.5,
    );
    reg.step_frame_with_session(Some(ev_loop.session_mut()), 2.55);

    let after_picker = AppSettings::load_in(dir.path());
    assert_eq!(after_picker.accent_color, "#FFFFFF");
    assert_eq!(
        after_picker.friends_key.as_deref(),
        Some(expected_key.as_str())
    );
    assert_eq!(
        after_picker.friends_topic.as_deref(),
        Some(expected_topic.as_str())
    );
    assert_eq!(after_picker.friends.len(), 1);
}

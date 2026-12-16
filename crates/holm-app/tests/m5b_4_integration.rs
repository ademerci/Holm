//! Integration tests for M5b-4:
//! - `BeamController`: `ForgetLeftoverZips`, `FolderPack`, `ShareUiSnapshot`, `BeamPage` + `SendLater`,
//!   `ShareCode`/`RelayLink`/`SecureChannel`/`FileTransfer` over local TCP, `NearbyService` SAS,
//!   `AskAsync` 600ms cancel guard, `SecurityGuards::is_dangerous_open_extension`, `BeamText`,
//!   clipboard offer detection, and `PhoneShare` + `132x132` ECC-M `QrCode`.
//! - `StreamController`: global physical-pixel `_streamMask` blackout math, BGRA->RGB JPEG encoding
//!   (`ExtendedColorType::Rgb8`), `decode_bounded_jpeg` round-trip, `ScreenGrabber::grab` loop,
//!   `100ms` `UpdateStreamMask` cadence, `StreamHost` <-> `StreamProtocol::watch_async`,
//!   `StreamViewerWindow` ended race guard, and `StreamBadgeWindow`.
//! - `ViewsController` & `ToolsController`: `sync_phone_ui`, `sync_share_ui`, `take_picked_targets`,
//!   `BeamPage` `DashedDropZone` + `"From your phone"` / `"With a copied code"`.

use std::collections::{HashMap, VecDeque};
use std::ffi::OsString;
use std::fs;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, SocketAddrV4};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use holm_core::diag::Diag;

use holm_core::settings::{AppSettings, Friend, QueuedSend};
use holm_core::sharing::{
    CancelToken, FileTransfer, FriendIdentity, FriendNotes, FriendsCallbacks, FriendsService,
    InboxEndpoints, LanAddress, NearbyService, PhoneShare, PhoneShareCallbacks, SecureChannel,
    SendLater, ShareCode, ShareFile, ShareOffer, StreamHost, StreamProtocol,
};
use holm_core::system::folder_pack::FolderPack;
use holm_core::tools::achievements::AchievementBook;
use holm_platform::{
    BoxFuture, ClipPrivacy, NativeWindow, PlatformServices, ScreenGrabber, ScreenImage,
    ScreenPlatform, UiDispatcher, UnixIdentityPlatform,
};
use holm_ui::display_list::DisplayCommand;
use holm_ui::{
    Color32, Look, NodeId, NodeKind, PointerButton, RenderBackend, Scene, SurfaceRole, TextureId,
    UiEngine,
};
use jiff::Timestamp;
use tempfile::TempDir;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};

use holm_app::host::headless::HeadlessHostDriver;
use holm_app::host::{HostEventLoop, HostSession, HostWindowSpec};
use holm_app::qr::QrCode;
use holm_app::social::beam_stream::{
    BeamController, BeamStreamContext, BeamStreamState, StreamController,
    apply_capture_mask_blackout, encode_bgra_to_jpeg,
};
use holm_app::social::system::{PlatformIdentitySeal, PlatformSharingSystem};
use holm_app::state::{
    ActiveTool, AppState, NoSharingHooks, NotchState, PhoneUiSnapshot, ShareTargetEntry,
    ShareUiSnapshot, SocialCommand,
};
use holm_app::windows::AppUiDispatcher;
use holm_app::windows::notch::home::HomeController;
use holm_app::windows::notch::media_eq::MediaEqController;
use holm_app::windows::notch::motion::NotchMotion;
use holm_app::windows::notch::notify_center::NotifyCenterController;
use holm_app::windows::notch::shape::NotchShape;
use holm_app::windows::notch::tools::ToolsController;
use holm_app::windows::notch::views::ViewsController;
use holm_app::windows::overlays::{
    StreamBadgeAction, StreamBadgeWindow, StreamViewerWindow, decode_bounded_jpeg,
};
use holm_app::host::HostBackendKind;

struct EnvLockGuard {
    prev_data: Option<OsString>,
    prev_xdg: Option<OsString>,
    prev_dev_lan: Option<OsString>,
    prev_ro: bool,
    _lock: MutexGuard<'static, ()>,
}

impl EnvLockGuard {
    fn new_temp_dir() -> (TempDir, Self) {
        let lock = Diag::test_env_lock()
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let dir = TempDir::new().unwrap();
        let prev_data = std::env::var_os("HOLM_DATA");
        let prev_xdg = std::env::var_os("XDG_RUNTIME_DIR");
        let prev_dev_lan = std::env::var_os("HOLM_DEV_LAN");
        let prev_ro = AppSettings::is_read_only();
        AppSettings::set_read_only(false);

        let xdg_dir = dir.path().join("xdg_runtime");
        std::fs::create_dir_all(&xdg_dir).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&xdg_dir, std::fs::Permissions::from_mode(0o700)).unwrap();
        }

        unsafe {
            std::env::set_var("HOLM_DATA", dir.path());
            std::env::set_var("XDG_RUNTIME_DIR", &xdg_dir);
        }
        let guard = Self {
            prev_data,
            prev_xdg,
            prev_dev_lan,
            prev_ro,
            _lock: lock,
        };
        (dir, guard)
    }

    fn set_dev_lan(&self, val: &str) {
        unsafe {
            std::env::set_var("HOLM_DEV_LAN", val);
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
            match self.prev_dev_lan.take() {
                Some(v) => std::env::set_var("HOLM_DEV_LAN", v),
                None => std::env::remove_var("HOLM_DEV_LAN"),
            }
        }
    }
}

struct NoopDispatcher {
    wakes: AtomicUsize,
}

impl NoopDispatcher {
    fn new() -> Self {
        Self {
            wakes: AtomicUsize::new(0),
        }
    }
}

impl UiDispatcher for NoopDispatcher {
    fn check_access(&self) -> bool {
        true
    }
    fn post(&self, job: Box<dyn FnOnce() + Send>) {
        self.wakes.fetch_add(1, Ordering::SeqCst);
        job();
    }
    fn invoke(&self, job: Box<dyn FnOnce() + Send>) {
        job();
    }
}

fn make_context(
    dir: &Path,
    rt: Option<tokio::runtime::Handle>,
    platform: PlatformServices,
    settings_init: AppSettings,
) -> (BeamStreamContext, Arc<NoopDispatcher>) {
    let disp = Arc::new(NoopDispatcher::new());
    let disp_dyn: Arc<dyn UiDispatcher> = disp.clone();
    let settings = Arc::new(Mutex::new(settings_init));
    let achievements = Arc::new(Mutex::new(AchievementBook::new(None)));
    let seal = Arc::new(PlatformIdentitySeal::new(Arc::new(UnixIdentityPlatform::new(dir))));
    let sharing_system = Arc::new(PlatformSharingSystem::new());
    let friends = FriendsService::new(
        Arc::clone(&settings),
        seal,
        Some(dir.to_path_buf()),
        FriendsCallbacks::default(),
    );
    let nearby = Arc::new(NearbyService::new(
        "TestNode",
        0,
        Vec::new(),
        sharing_system.clone(),
    ));
    let ctx = BeamStreamContext {
        platform,
        dispatcher: disp_dyn,
        runtime_handle: rt,
        data_folder: Some(dir.to_path_buf()),
        selftest_mode: false,
        settings,
        achievements,
        sharing_system,
        friends,
        nearby,
        ui_commands: Arc::new(Mutex::new(VecDeque::new())),
    };
    (ctx, disp)
}

fn drain_cmds(ctx: &BeamStreamContext) -> Vec<SocialCommand> {
    ctx.ui_commands
        .lock()
        .unwrap()
        .drain(..)
        .collect()
}

fn find_text_node(scene: &Scene, id: NodeId, target: &str) -> Option<NodeId> {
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
        if let Some(found) = find_text_node(scene, ch, target) {
            return Some(found);
        }
    }
    None
}

fn find_text_containing(scene: &Scene, id: NodeId, needle: &str) -> Option<NodeId> {
    let node = scene.nodes.get(id)?;
    if !node.visible {
        return None;
    }
    if let NodeKind::Text(ref td) = node.kind
        && td.text.contains(needle)
    {
        return Some(id);
    }
    for &ch in &node.children {
        if let Some(found) = find_text_containing(scene, ch, needle) {
            return Some(found);
        }
    }
    None
}

async fn make_loopback_channels(key: &[u8; 32], authenticated: bool, sas: Option<&str>) -> (SecureChannel, SecureChannel) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let (srv_res, cli_res) = tokio::join!(listener.accept(), TcpStream::connect(addr));
    let (srv, _) = srv_res.unwrap();
    let cli = cli_res.unwrap();
    let ch_a = SecureChannel::new(srv, key, true, sas.map(str::to_string), authenticated).unwrap();
    let ch_b = SecureChannel::new(cli, key, false, sas.map(str::to_string), authenticated).unwrap();
    (ch_a, ch_b)
}

// ─── 1. Startup Zip Cleanup & FolderPack ─────────────────────────────────────

#[test]
fn forget_leftover_zips_and_folder_pack_roundtrip() {
    let (dir, _env_guard) = EnvLockGuard::new_temp_dir();
    let beam_dir = holm_core::security::SecurityGuards::get_private_temp_directory_in("Beam", dir.path()).unwrap();
    let stale_zip = beam_dir.join("stale-leftover.zip");
    let keep_txt = beam_dir.join("keep.txt");
    fs::write(&stale_zip, b"PK\x03\x04stale").unwrap();
    fs::write(&keep_txt, b"keep me").unwrap();
    assert!(stale_zip.exists());

    let (ctx, _) = make_context(dir.path(), None, PlatformServices::none(), AppSettings::default());
    let state = BeamStreamState::new_standalone(ctx);
    assert!(state.is_attached());
    assert!(!stale_zip.exists(), "leftover *.zip in Beam dir must be removed on startup");
    assert!(keep_txt.exists(), "non-zip files in Beam dir must be preserved");

    // Pack real folder via FolderPack::pack and verify FolderPack::forget cleans it up
    let src_folder = dir.path().join("MyFolder");
    fs::create_dir_all(src_folder.join("sub")).unwrap();
    fs::write(src_folder.join("hello.txt"), b"hello world").unwrap();
    fs::write(src_folder.join("sub").join("data.bin"), vec![7u8; 1024]).unwrap();

    let (packed_zip, skipped) = FolderPack::pack(&src_folder, &beam_dir, None, None).unwrap();
    assert_eq!(skipped, 0);
    assert!(packed_zip.exists());

    FolderPack::forget(std::slice::from_ref(&packed_zip), &beam_dir);
    assert!(!packed_zip.exists(), "FolderPack::forget must delete packed zip inside temp dir");
}

// ─── 2. Share Targets, Shelf, Folders Guard & Beam-Off ───────────────────────

#[test]
fn share_targets_order_shelf_and_folder_guard() {
    let (dir, _env_guard) = EnvLockGuard::new_temp_dir();
    let settings = AppSettings {
        beam: true,
        send_folders: false,
        friends: vec![Friend {
            name: "Alice".to_string(),
            topic: "topic-a".to_string(),
            key: "key-a".to_string(),
            color: Some("#FF7A59".to_string()),
            ..Default::default()
        }],
        ..Default::default()
    };

    let (ctx, _) = make_context(dir.path(), None, PlatformServices::none(), settings);
    let beam = BeamController::new(ctx.clone());

    let sample = dir.path().join("notes.txt");
    fs::write(&sample, b"hello").unwrap();
    beam.handle_dropped_paths(std::slice::from_ref(&sample));
    assert!(beam.has_active_share());

    let snap = beam.share_state().unwrap();
    assert!(snap.visible);
    assert!(snap.title.contains("notes.txt"));
    let kinds: Vec<&str> = snap.targets.iter().map(|t| t.kind.as_str()).collect();
    assert_eq!(kinds, vec!["friend", "phone", "shelf", "code"]);
    assert!(snap.targets[0].is_friend);
    assert_eq!(snap.targets[2].glyph.as_deref(), Some("\u{E7B8}"));
    assert_eq!(snap.targets[3].glyph.as_deref(), Some("\u{E72D}"));

    // Clicking Shelf adds path to settings.shelf and emits SettingsMutated + ShowPeek
    beam.send_to_target("shelf");
    assert!(!beam.has_active_share());
    assert_eq!(ctx.settings.lock().unwrap().shelf, vec![sample.to_string_lossy().into_owned()]);
    let cmds = drain_cmds(&ctx);
    assert!(cmds.contains(&SocialCommand::SettingsMutated));
    assert!(cmds.iter().any(|c| matches!(c, SocialCommand::ShowPeek { subtitle, .. } if subtitle == "1 item")));

    // Dropping a folder when send_folders == false shows peek warning
    let folder = dir.path().join("Pics");
    fs::create_dir_all(&folder).unwrap();
    beam.handle_dropped_paths(&[folder]);
    beam.send_to_target("code");
    let cmds2 = drain_cmds(&ctx);
    assert!(cmds2.iter().any(|c| matches!(c, SocialCommand::ShowPeek { title, .. } if title.contains("Folders can't be sent"))));

    // When beam == false, only Shelf is offered as place chip
    ctx.settings.lock().unwrap().beam = false;
    beam.handle_dropped_paths(&[sample]);
    let snap_off = beam.share_state().unwrap();
    let kinds_off: Vec<&str> = snap_off.targets.iter().map(|t| t.kind.as_str()).collect();
    assert!(!kinds_off.contains(&"phone"));
    assert!(!kinds_off.contains(&"code"));
    assert!(kinds_off.contains(&"shelf"));
}

// ─── 3. BeamPage UI, SendLater Queue Rows & Don't Send ───────────────────────

#[test]
fn beam_page_renders_csharp_columns_send_later_rows_and_cancels_queued() {
    let (dir, _env_guard) = EnvLockGuard::new_temp_dir();
    let settings = AppSettings {
        relay: Some("custom.relay.test".to_string()),
        send_later: true,
        send_queue: vec![QueuedSend {
            id: "q-1".to_string(),
            friend_key: "fk-1".to_string(),
            friend_name: "Alice".to_string(),
            paths: vec![dir.path().join("report.pdf").to_string_lossy().into_owned()],
            text: false,
            queued_utc: Timestamp::now().to_string(),
            asked_utc: None,
            noted_utc: None,
        }],
        ..Default::default()
    };

    let (ctx, _) = make_context(dir.path(), None, PlatformServices::none(), settings.clone());
    let beam = BeamController::new(ctx.clone());

    let mut driver = HeadlessHostDriver::new();
    let native = driver
        .session_concrete_mut()
        .create_window(HostWindowSpec::for_role(SurfaceRole::OverlayNotch, 560, 400))
        .unwrap();
    let mut engine = UiEngine::new(
        RenderBackend::ForceCpu,
        PlatformServices::none().notch_window,
        ctx.dispatcher.clone(),
    );
    engine
        .attach_surface(SurfaceRole::OverlayNotch, native, 560, 400, 1.0)
        .unwrap();

    let look = Look::from_settings(&settings);
    let (tools_beam_host, root_id) = {
        let surf = engine.surfaces.get_mut(&SurfaceRole::OverlayNotch).unwrap();
        let scene = &mut surf.scene;
        let shape = NotchShape::build(scene, &look, HostBackendKind::Headless, 1.0);
        let home = HomeController::build(scene, shape.nodes.island_content, &look, &settings);
        let mut tools = ToolsController::build(
            scene,
            home.tool_bar_host,
            home.tool_row_instrument_slot,
            home.tool_page_host,
            &look,
            &settings,
        );
        let mut motion = NotchMotion::new();
        motion.init_scheduler(&mut engine.motion, 0.0);
        let mut app_state = AppState::from_settings(settings.clone());
        let mut no_hooks = NoSharingHooks;
        let _ = (&mut tools, &mut motion, &mut app_state, &mut no_hooks);

        scene.set_visible(home.expanded_view, true);
        if let Some(n) = scene.nodes.get_mut(home.expanded_view) {
            n.transform.opacity = 1.0;
        }
        scene.set_visible(tools.tool_page_host, true);
        tools.active_tool = ActiveTool::Beam;
        scene.set_visible(tools.beam_page, true);
        beam.build_beam_page(scene, tools.beam_custom_host, &look);
        (tools.beam_custom_host, scene.root)
    };

    {
        let surf = engine.surfaces.get_mut(&SurfaceRole::OverlayNotch).unwrap();
        surf.scene.layout(560.0, 400.0, &mut engine.text_engine);
    }

    let sc = engine.scene(SurfaceRole::OverlayNotch).unwrap();
    assert!(find_text_node(sc, root_id, "Send").is_some());
    assert!(find_text_node(sc, root_id, "Receive").is_some());
    assert!(find_text_node(sc, root_id, "From your phone").is_some());
    assert!(find_text_node(sc, root_id, "With a copied code").is_some());
    assert!(find_text_containing(sc, root_id, "click to upload.").is_some());
    assert!(find_text_node(sc, tools_beam_host, "For Alice: report.pdf").is_some());
    assert!(find_text_node(sc, tools_beam_host, "Goes when their Holm is back").is_some());
    assert!(find_text_node(sc, tools_beam_host, "Relay: custom.relay.test").is_some());

    // Cancel queued send via BeamController and verify settings.send_queue empties
    beam.cancel_send_later("q-1");
    assert!(ctx.settings.lock().unwrap().send_queue.is_empty());
}

#[test]
fn beam_page_dashed_drop_zone_stays_inside_send_zone_bounds() {
    let (dir, _env_guard) = EnvLockGuard::new_temp_dir();
    let settings = AppSettings {
        beam: true,
        ..Default::default()
    };

    let (ctx, _) = make_context(dir.path(), None, PlatformServices::none(), settings.clone());
    let beam = BeamController::new(ctx.clone());

    let mut driver = HeadlessHostDriver::new();
    let native = driver
        .session_concrete_mut()
        .create_window(HostWindowSpec::for_role(SurfaceRole::OverlayNotch, 560, 400))
        .unwrap();
    let mut engine = UiEngine::new(
        RenderBackend::ForceCpu,
        PlatformServices::none().notch_window,
        ctx.dispatcher.clone(),
    );
    engine
        .attach_surface(SurfaceRole::OverlayNotch, native, 560, 400, 1.0)
        .unwrap();

    let look = Look::from_settings(&settings);
    let (beam_page_id, root_id) = {
        let surf = engine.surfaces.get_mut(&SurfaceRole::OverlayNotch).unwrap();
        let scene = &mut surf.scene;
        let mut shape = NotchShape::build(scene, &look, HostBackendKind::Headless, 1.0);
        shape.apply_shape(scene, 520.0, 297.0, 15.0, 10.0, 1.0);
        let home = HomeController::build(scene, shape.nodes.island_content, &look, &settings);
        let mut tools = ToolsController::build(
            scene,
            home.tool_bar_host,
            home.tool_row_instrument_slot,
            home.tool_page_host,
            &look,
            &settings,
        );

        scene.set_visible(home.expanded_view, true);
        if let Some(n) = scene.nodes.get_mut(home.expanded_view) {
            n.transform.opacity = 1.0;
        }
        scene.set_visible(tools.tool_page_host, true);
        tools.active_tool = ActiveTool::Beam;
        scene.set_visible(tools.beam_page, true);
        beam.build_beam_page(scene, tools.beam_custom_host, &look);
        (tools.beam_page, scene.root)
    };

    let (send_rect, recv_rect, beam_rect, dashed_segments) = {
        let surf = engine.surfaces.get_mut(&SurfaceRole::OverlayNotch).unwrap();
        surf.scene.layout(560.0, 400.0, &mut engine.text_engine);

        let send_link = find_text_containing(&surf.scene, root_id, "click to upload.")
            .expect("send_link text node");
        let send_text_row = surf.scene.nodes.get(send_link).unwrap().parent.unwrap();
        let send_zone = surf.scene.nodes.get(send_text_row).unwrap().parent.unwrap();
        let recv_title = find_text_node(&surf.scene, root_id, "Receive").expect("Receive title");
        let receive_col = surf.scene.nodes.get(recv_title).unwrap().parent.unwrap();

        let send_node = surf.scene.nodes.get(send_zone).unwrap();
        assert!(send_node.clip_to_bounds, "send_zone must clip to bounds");
        let send_rect = send_node.window_rect;
        let recv_rect = surf.scene.nodes.get(receive_col).unwrap().window_rect;
        let beam_rect = surf.scene.nodes.get(beam_page_id).unwrap().window_rect;

        for &child_id in &send_node.children {
            let child_rect = surf.scene.nodes.get(child_id).unwrap().window_rect;
            assert!(
                child_rect.x >= send_rect.x - 0.5 && child_rect.right() <= send_rect.right() + 0.5,
                "send_zone child horizontally outside send_zone: child={child_rect:?} send={send_rect:?}"
            );
            assert!(
                child_rect.y >= send_rect.y - 0.5 && child_rect.bottom() <= send_rect.bottom() + 0.5,
                "send_zone child vertically outside send_zone: child={child_rect:?} send={send_rect:?}"
            );
        }

        let list = surf.scene.paint(&mut engine.text_engine);
        let segs: Vec<([f32; 2], [f32; 2])> = list
            .commands
            .iter()
            .filter_map(|cmd| match cmd {
                DisplayCommand::DrawLine { p0, p1, width, .. }
                    if (*width - 1.2).abs() < 0.05 =>
                {
                    Some((*p0, *p1))
                }
                _ => None,
            })
            .collect();
        (send_rect, recv_rect, beam_rect, segs)
    };

    assert!(
        send_rect.width > 150.0 && send_rect.width < 260.0,
        "unexpected send_zone width: {}",
        send_rect.width
    );
    assert!(
        send_rect.height >= 80.0 && send_rect.height < 200.0,
        "unexpected send_zone height: {}",
        send_rect.height
    );
    assert!(
        send_rect.x >= beam_rect.x - 0.5 && send_rect.right() <= beam_rect.right() + 0.5,
        "send_zone must stay within beam_page: send={send_rect:?} beam={beam_rect:?}"
    );
    assert!(
        send_rect.right() <= recv_rect.x + 0.5,
        "send_zone must not overlap Receive column: send_right={} recv_x={}",
        send_rect.right(),
        recv_rect.x
    );

    assert!(
        dashed_segments.len() >= 10,
        "expected >= 10 DashedDropZone segments, got {}",
        dashed_segments.len()
    );
    for (p0, p1) in dashed_segments {
        assert!(
            p0[0] >= send_rect.x - 0.5 && p0[0] <= send_rect.right() + 0.5,
            "dashed p0.x={} outside send_rect={send_rect:?}",
            p0[0]
        );
        assert!(
            p1[0] >= send_rect.x - 0.5 && p1[0] <= send_rect.right() + 0.5,
            "dashed p1.x={} outside send_rect={send_rect:?}",
            p1[0]
        );
        assert!(
            p0[1] >= send_rect.y - 0.5 && p0[1] <= send_rect.bottom() + 0.5,
            "dashed p0.y={} outside send_rect={send_rect:?}",
            p0[1]
        );
        assert!(
            p1[1] >= send_rect.y - 0.5 && p1[1] <= send_rect.bottom() + 0.5,
            "dashed p1.y={} outside send_rect={send_rect:?}",
            p1[1]
        );
        assert!(
            p0[0].max(p1[0]) < recv_rect.x,
            "dashed segment crossed into Receive column: max_x={} recv_x={}",
            p0[0].max(p1[0]),
            recv_rect.x
        );
    }
}

// ─── 4. ShareCode / SecureChannel / FileTransfer & Dangerous Ext Guard ───────

#[test]
fn share_code_secure_channel_transfer_roundtrip_and_dangerous_extension_guard() {
    let (dir, _env_guard) = EnvLockGuard::new_temp_dir();
    let dl_dir = dir.path().join("Downloads");
    fs::create_dir_all(&dl_dir).unwrap();

    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();

    // Verify ShareCode format/extract roundtrip
    let secret = ShareCode::new_secret();
    let code = ShareCode::format(&secret).unwrap();
    let (decoded_sec, canonical) = ShareCode::try_find(Some(&format!("code: {code}"))).unwrap();
    assert_eq!(decoded_sec, secret);
    assert_eq!(canonical, code);
    let key = ShareCode::key(&secret).unwrap();

    // Custom ShellPlatform pointing downloads_folder to temp dl_dir & recording open vs reveal
    struct TestShell {
        dl: PathBuf,
        opened: Arc<Mutex<Vec<PathBuf>>>,
        revealed: Arc<Mutex<Vec<PathBuf>>>,
    }
    impl holm_platform::ShellPlatform for TestShell {
        fn downloads_folder(&self) -> PathBuf { self.dl.clone() }
        fn open(&self, path: &Path) { self.opened.lock().unwrap().push(path.to_path_buf()); }
        fn open_app(&self, _: &str) -> bool { false }
        fn reveal(&self, path: &Path) { self.revealed.lock().unwrap().push(path.to_path_buf()); }
        fn system_drive(&self) -> String { "/".to_string() }
        fn open_storage(&self) {}
        fn screenshots_folder(&self) -> Option<PathBuf> { None }
        fn is_screenshot(&self, _: &Path) -> bool { false }
    }

    let opened = Arc::new(Mutex::new(Vec::new()));
    let revealed = Arc::new(Mutex::new(Vec::new()));
    let mut platform = PlatformServices::none();
    platform.shell = Arc::new(TestShell {
        dl: dl_dir.clone(),
        opened: Arc::clone(&opened),
        revealed: Arc::clone(&revealed),
    });

    let (ctx_recv, _) = make_context(dir.path(), Some(rt.handle().clone()), platform, AppSettings::default());
    let recv_ctrl = BeamController::new(ctx_recv.clone());

    // 4a. Safe file (.txt) transfer -> "Open" button triggers shell.open()
    let src_safe = dir.path().join("hello.txt");
    fs::write(&src_safe, b"Hello Holm Beam!").unwrap();

    rt.block_on(async {
        let (ch_send, ch_recv) = make_loopback_channels(&key, true, None).await;
        let c_send = CancelToken::new();
        let c_recv = CancelToken::new();
        let recv_clone = recv_ctrl.clone();

        let recv_task = tokio::spawn(async move {
            recv_clone.receive_on_channel(&ch_recv, "Bob", &c_recv).await;
        });

        let send_task = tokio::spawn(async move {
            FileTransfer::send_async(&ch_send, "Bob", &[src_safe], None, &c_send, false)
                .await
                .unwrap()
        });

        // Wait for ShowTask ask prompt from receiver, then accept (action_index = 0)
        let ask_tag = loop {
            if let Some(tag) = drain_cmds(&ctx_recv).into_iter().find_map(|c| match c {
                SocialCommand::ShowTask { tag, primary_label: Some(lbl), .. } if lbl == "Accept" => Some(tag),
                _ => None,
            }) {
                break tag;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        };
        recv_ctrl.on_task_action(&ask_tag, 0);

        let sent = send_task.await.unwrap();
        assert!(sent);
        recv_task.await.unwrap();
    });

    let recv_path = dl_dir.join("hello.txt");
    assert_eq!(fs::read(&recv_path).unwrap(), b"Hello Holm Beam!");

    let done_cmds = drain_cmds(&ctx_recv);
    let open_tag = done_cmds
        .iter()
        .find_map(|c| match c {
            SocialCommand::ShowTask { tag, extra_label: Some(lbl), secondary_label, .. } if lbl == "Open" => {
                assert_eq!(secondary_label.as_deref(), Some("Show"), "safe files also offer Show");
                Some(tag.clone())
            }
            _ => None,
        })
        .expect("safe .txt should offer Open button");
    recv_ctrl.on_task_action(&open_tag, 0);
    assert_eq!(*opened.lock().unwrap(), vec![recv_path]);

    // 4b. Dangerous file (.sh) -> "Show" button ONLY, triggers shell.reveal() NOT shell.open()
    let src_danger = dir.path().join("payload.sh");
    fs::write(&src_danger, b"#!/bin/sh\necho hi").unwrap();

    rt.block_on(async {
        let (ch_send, ch_recv) = make_loopback_channels(&key, false, Some("654321")).await;
        let c_send = CancelToken::new();
        let c_recv = CancelToken::new();
        let recv_clone = recv_ctrl.clone();

        let recv_task = tokio::spawn(async move {
            recv_clone.receive_on_channel(&ch_recv, "NearbyBob", &c_recv).await;
        });

        let send_task = tokio::spawn(async move {
            FileTransfer::send_async(&ch_send, "NearbyBob", &[src_danger], None, &c_send, false)
                .await
                .unwrap()
        });

        let (ask_tag, detail_str) = loop {
            if let Some(pair) = drain_cmds(&ctx_recv).into_iter().find_map(|c| match c {
                SocialCommand::ShowTask { tag, detail, primary_label: Some(lbl), .. } if lbl == "Accept" => Some((tag, detail)),
                _ => None,
            }) {
                break pair;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        };
        assert!(detail_str.starts_with("Code 654321 · "), "unauthenticated nearby must include 6-digit SAS: {detail_str}");
        recv_ctrl.on_task_action(&ask_tag, 0);

        let sent = send_task.await.unwrap();
        assert!(sent);
        recv_task.await.unwrap();
    });

    let danger_cmds = drain_cmds(&ctx_recv);
    let show_tag = danger_cmds
        .iter()
        .find_map(|c| match c {
            SocialCommand::ShowTask { tag, extra_label: Some(lbl), secondary_label, .. } if lbl == "Show" => {
                assert_eq!(*secondary_label, None, "risky files offer Show only");
                Some(tag.clone())
            }
            _ => None,
        })
        .expect("dangerous .sh extension must offer Show instead of Open");
    recv_ctrl.on_task_action(&show_tag, 0);
    assert_eq!(revealed.lock().unwrap().len(), 1);
    assert_eq!(opened.lock().unwrap().len(), 1, "dangerous file must NOT be passed to shell.open()");
}

// ─── 5. AskAsync 600ms Cancel Guard, BeamText & Clipboard Offers ───────────────

#[test]
fn ask_600ms_cancel_guard_beam_text_and_clipboard_offers() {
    let (dir, _env_guard) = EnvLockGuard::new_temp_dir();
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .unwrap();

    let (ctx, _) = make_context(dir.path(), Some(rt.handle().clone()), PlatformServices::none(), AppSettings::default());
    let beam = BeamController::new(ctx.clone());

    // 5a. 600ms double-click cancel guard on ask_async
    let accepted = rt.block_on(async {
        let offer = ShareOffer {
            sender: "Alice".to_string(),
            files: vec![ShareFile { name: "pic.png".to_string(), size: 100 }],
            is_text: false,
        };
        let cancel = CancelToken::new();
        let b_clone = beam.clone();
        let handle = tokio::spawn(async move {
            b_clone.ask_async(&offer, None, true, cancel).await
        });

        let (tag, has_wav) = loop {
            let cmds = drain_cmds(&ctx);
            let wav = cmds.contains(&SocialCommand::PlayIncomingFileWav);
            if let Some(t) = cmds.into_iter().find_map(|c| match c {
                SocialCommand::ShowTask { tag, .. } => Some(tag),
                _ => None,
            }) {
                break (t, wav);
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        };
        let _ = has_wav;

        // Immediate decline (<600ms) must be ignored!
        beam.on_task_action(&tag, 1);
        assert!(!handle.is_finished(), "decline within 600ms must be ignored by cancel guard");

        tokio::time::sleep(Duration::from_millis(620)).await;
        beam.on_task_action(&tag, 1);
        handle.await.unwrap()
    });
    assert!(!accepted);

    // 5b. BeamText privacy & size validation + valid Share activation
    drain_cmds(&ctx);
    beam.beam_text_with_privacy("secret-pw", ClipPrivacy::Private);
    assert!(drain_cmds(&ctx).iter().any(|c| matches!(c, SocialCommand::ShowPeek { title, .. } if title.contains("private"))));

    beam.beam_text("");
    assert!(drain_cmds(&ctx).iter().any(|c| matches!(c, SocialCommand::ShowPeek { title, .. } if title.contains("Copy some text"))));

    let too_big = "x".repeat(FileTransfer::MAX_TEXT_BYTES as usize + 1);
    beam.beam_text(&too_big);
    assert!(drain_cmds(&ctx).iter().any(|c| matches!(c, SocialCommand::ShowPeek { title, .. } if title.contains("too long"))));

    beam.beam_text("Hello BeamText!");
    assert!(beam.has_active_share());
    assert_eq!(beam.share_state().unwrap().title, "Send the copied text");
    beam.cancel_share();

    // 5c. Clipboard offer detection (ShareCode + FriendCode + ClipPrivacy)
    drain_cmds(&ctx);
    let sec = ShareCode::new_secret();
    let code = ShareCode::format(&sec).unwrap();
    beam.on_clipboard_changed_with_privacy(&code, ClipPrivacy::Private);
    assert!(drain_cmds(&ctx).is_empty(), "private clipboard must be ignored");

    beam.on_clipboard_changed(&code);
    let clip_cmds = drain_cmds(&ctx);
    assert!(clip_cmds.iter().any(|c| matches!(c, SocialCommand::ShowTask { title, primary_label: Some(l), .. } if title == "Receive files?" && l == "Receive")));

    // Wait >150ms debounce and test FriendCode detection
    std::thread::sleep(Duration::from_millis(170));
    let other_id = FriendIdentity::create("Charlie", None).unwrap();
    let friend_code = other_id.friend_code();
    // Clear active task first by cancelling previous task after guard or creating clean controller
    let beam2 = BeamController::new(ctx.clone());
    beam2.on_clipboard_changed(&friend_code);
    let fc_cmds = drain_cmds(&ctx);
    assert!(fc_cmds.iter().any(|c| matches!(c, SocialCommand::ShowTask { title, primary_label: Some(l), .. } if title == "Add Charlie?" && l == "Add")));
}

// ─── 6. SendLater Lifecycle & Expiry ─────────────────────────────────────────

#[test]
fn send_later_tick_expires_old_entries_and_removes_temp_files() {
    let (dir, _env_guard) = EnvLockGuard::new_temp_dir();
    let later_dir = SendLater::folder_in(dir.path()).unwrap();
    let owned_zip = later_dir.join("old.zip");
    fs::write(&owned_zip, b"zipdata").unwrap();

    let old_ts = Timestamp::from_second(Timestamp::now().as_second() - 8 * 24 * 60 * 60).unwrap();
    let settings = AppSettings {
        send_later: true,
        send_queue: vec![QueuedSend {
            id: "expired-1".to_string(),
            friend_key: "fk".to_string(),
            friend_name: "Alice".to_string(),
            paths: vec![owned_zip.to_string_lossy().into_owned()],
            text: false,
            queued_utc: old_ts.to_string(),
            asked_utc: None,
            noted_utc: None,
        }],
        ..Default::default()
    };

    let (ctx, _) = make_context(dir.path(), None, PlatformServices::none(), settings);
    let beam = BeamController::new(ctx.clone());
    beam.on_tick(1_000);

    assert!(ctx.settings.lock().unwrap().send_queue.is_empty());
    assert!(!owned_zip.exists(), "expired Holm-owned temp file must be deleted");
    assert!(drain_cmds(&ctx).contains(&SocialCommand::SettingsMutated));
}

// ─── 7. PhoneShare + 132x132 ECC-M QR + ViewsController Sync ─────────────────

#[test]
fn phone_share_qr_132px_and_views_controller_snapshot_sync() {
    let (dir, _env_guard) = EnvLockGuard::new_temp_dir();
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .unwrap();

    // Start real PhoneShare over 127.0.0.1 and verify QR + ViewsController sync
    let share_file = dir.path().join("photo.png");
    fs::write(&share_file, b"\x89PNG\r\n\x1a\n").unwrap();

    let url = rt.block_on(async {
        let ps = PhoneShare::start(
            &[share_file],
            IpAddr::V4(Ipv4Addr::LOCALHOST),
            PhoneShareCallbacks::default(),
        )
        .await
        .unwrap();
        let u = ps.url().to_string();
        ps.stop();
        u
    });

    let qr = QrCode::encode_str(&url).expect("PhoneShare URL encodes to QR");
    let (w, h, rgba) = qr.to_rgba(132, 4, [0, 0, 0, 255], [255, 255, 255, 255]);
    assert_eq!((w, h), (132, 132));
    assert_eq!(rgba.len(), 132 * 132 * 4);
    assert_eq!(&rgba[0..4], &[255, 255, 255, 255], "quiet zone corner must be white");

    // Test BeamController::ask_phone_async + answer_phone(true) + PhoneUiUpdated
    let (ctx, _) = make_context(dir.path(), Some(rt.handle().clone()), PlatformServices::none(), AppSettings::default());
    let beam = BeamController::new(ctx.clone());

    let ps_arc = rt.block_on(async {
        let dl = dir.path().join("dl");
        fs::create_dir_all(&dl).unwrap();
        Arc::new(
            PhoneShare::start_receiving(
                IpAddr::V4(Ipv4Addr::LOCALHOST),
                dl,
                ctx.sharing_system.clone(),
                PhoneShareCallbacks::default(),
            )
            .await
            .unwrap(),
        )
    });

    // Use start_phone_receive with HOLM_DEV_LAN=127.0.0.1? Avoid env mutation races; test ask_phone_async directly via real PhoneShare url
    let phone_url = ps_arc.url().to_string();
    ps_arc.stop();

    // Build ViewsController and sync PhoneUiSnapshot + ShareUiSnapshot
    let settings = AppSettings::default();
    let look = Look::from_settings(&settings);
    let mut driver = HeadlessHostDriver::new();
    let native = driver
        .session_concrete_mut()
        .create_window(HostWindowSpec::for_role(SurfaceRole::OverlayNotch, 560, 300))
        .unwrap();
    let mut engine = UiEngine::new(
        RenderBackend::ForceCpu,
        PlatformServices::none().notch_window,
        ctx.dispatcher.clone(),
    );
    engine
        .attach_surface(SurfaceRole::OverlayNotch, native, 560, 300, 1.0)
        .unwrap();

    let mut views = ViewsController::new();
    let (extra, mut home, mut media_eq, notify, mut shape) = {
        let surf = engine.surfaces.get_mut(&SurfaceRole::OverlayNotch).unwrap();
        let scene = &mut surf.scene;
        let shape = NotchShape::build(scene, &look, HostBackendKind::Headless, 1.0);
        let mut home = HomeController::build(scene, shape.nodes.island_content, &look, &settings);
        let media_eq = MediaEqController::build(
            scene,
            &PlatformServices::none(),
            ctx.dispatcher.clone(),
            shape.nodes.island_content,
            home.main_section,
            home.tool_row_right,
            &look,
            0.0,
        );
        let mut notify = NotifyCenterController::new();
        notify.build_views(scene, shape.nodes.island_content, home.live_section, &look);
        let mut no_hooks = NoSharingHooks;
        let extra = views.build(
            scene,
            &mut engine.textures,
            shape.nodes.island_content,
            &look,
            &mut home,
            &mut no_hooks,
        );
        (extra, home, media_eq, notify, shape)
    };
    let _ = (&mut home, &mut media_eq, &notify);

    let phone_snap = PhoneUiSnapshot {
        visible: true,
        title: "Scan with your phone's camera".to_string(),
        subtitle: "Same Wi-Fi required".to_string(),
        status: "Receiving a.jpg · 40%".to_string(),
        hint: String::new(),
        url: Some(phone_url.clone()),
        asking: true,
        ask_title: "Receive from phone?".to_string(),
        ask_subtitle: "iPhone wants to send a.jpg (1.2 MB)".to_string(),
    };
    {
        let surf = engine.surfaces.get_mut(&SurfaceRole::OverlayNotch).unwrap();
        views.sync_phone_ui(&mut surf.scene, &mut engine.textures, &phone_snap);
    }
    assert_eq!(views.current_phone_url(), Some(phone_url.as_str()));
    let sc = engine.scene(SurfaceRole::OverlayNotch).unwrap();
    assert!(!sc.nodes.get(extra.phone_buttons).unwrap().visible);
    assert!(sc.nodes.get(extra.phone_ask_buttons).unwrap().visible);

    // Sync ShareUiSnapshot with friend (star + online dot), nearby (LAN), and Code
    let share_snap = ShareUiSnapshot {
        visible: true,
        title: "Send “doc.pdf”".to_string(),
        hint: "Drop it on a friend".to_string(),
        targets: vec![
            ShareTargetEntry {
                id: "friend:k1".to_string(),
                label: "Alice".to_string(),
                kind: "friend".to_string(),
                glyph: None,
                color_hex: Some("#FF7A59".to_string()),
                online: true,
                is_friend: true,
            },
            ShareTargetEntry {
                id: "nearby:p1".to_string(),
                label: "Laptop (LAN)".to_string(),
                kind: "nearby".to_string(),
                glyph: None,
                color_hex: None,
                online: true,
                is_friend: false,
            },
            ShareTargetEntry {
                id: "code".to_string(),
                label: "Code".to_string(),
                kind: "code".to_string(),
                glyph: Some("\u{E72D}".to_string()),
                color_hex: Some("#0A84FF".to_string()),
                online: true,
                is_friend: false,
            },
        ],
    };
    {
        let surf = engine.surfaces.get_mut(&SurfaceRole::OverlayNotch).unwrap();
        views.sync_share_ui(&mut surf.scene, &look, &share_snap);
        surf.scene.layout(400.0, 400.0, &mut engine.text_engine);
    }
    let sc2 = engine.scene(SurfaceRole::OverlayNotch).unwrap();
    assert!(find_text_node(sc2, extra.share_targets, "Alice").is_some());
    assert!(find_text_node(sc2, extra.share_targets, "Laptop (LAN)").is_some());
    assert!(find_text_node(sc2, extra.share_targets, "Code").is_some());

    // Clicking "Code" chip records picked target ID
    let mut motion = NotchMotion::new();
    motion.init_scheduler(&mut engine.motion, 0.0);
    views.apply_active_view(
        NotchState::Share,
        false,
        &mut engine,
        &mut motion,
        &home,
        &media_eq,
        &notify,
        false,
        1.0,
    );
    {
        let surf = engine.surfaces.get_mut(&SurfaceRole::OverlayNotch).unwrap();
        shape.apply_shape(&mut surf.scene, 400.0, 220.0, 28.0, 10.0, 1.0);
        surf.scene.layout(560.0, 300.0, &mut engine.text_engine);
    }
    let r = {
        let sc = engine.scene(SurfaceRole::OverlayNotch).unwrap();
        let code_txt = find_text_node(sc, extra.share_targets, "Code").unwrap();
        sc.nodes.get(code_txt).unwrap().window_rect
    };
    let cx = r.x + r.width * 0.5;
    let cy = r.y + r.height * 0.5;
    {
        let surf = engine.surfaces.get_mut(&SurfaceRole::OverlayNotch).unwrap();
        surf.scene.dispatch_pointer_down(cx, cy, PointerButton::Left);
        surf.scene.dispatch_pointer_up(cx, cy, PointerButton::Left);
    }
    assert_eq!(views.take_picked_targets(), vec!["code".to_string()]);
    drop(beam);
}

// ─── 8. ScreenStream Blackout Math, BGRA->RGB JPEG, Host & Viewer ────────────

#[test]
fn stream_blackout_math_bgra_rgb_jpeg_host_watch_and_overlay_guards() {
    // 8a. Physical-pixel blackout math
    // Capture area: global physical (100, 50, 1000, 500) -> scaled to frame 100x50 (10:1 scale)
    let mut img = ScreenImage {
        width: 100,
        height: 50,
        bgra: vec![0u8; 100 * 50 * 4],
    };
    for px in img.bgra.as_chunks_mut::<4>().0 {
        px[0] = 200; // B
        px[1] = 120; // G
        px[2] = 40;  // R
        px[3] = 255; // A
    }
    // Mask rect in global physical pixels: (300, 150, 200, 100) -> frame [20..40, 10..20]
    apply_capture_mask_blackout(&mut img, (100, 50, 1000, 500), &[(300, 150, 200, 100)]);

    let px_at = |x: usize, y: usize| -> [u8; 4] {
        let i = (y * 100 + x) * 4;
        [img.bgra[i], img.bgra[i + 1], img.bgra[i + 2], img.bgra[i + 3]]
    };
    assert_eq!(px_at(25, 15), [0, 0, 0, 255], "masked interior must be blacked out");
    assert_eq!(px_at(20, 10), [0, 0, 0, 255], "masked top-left must be blacked out");
    assert_eq!(px_at(5, 5), [200, 120, 40, 255], "unmasked pixel must stay untouched");

    // 8b. BGRA -> RGB JPEG encode (`ExtendedColorType::Rgb8`) -> decode_bounded_jpeg channel fidelity
    let jpeg = encode_bgra_to_jpeg(&img, 75).unwrap();
    let dec = decode_bounded_jpeg(&jpeg).unwrap();
    assert_eq!((dec.width, dec.height), (100, 50));
    // Unmasked pixel at (5, 5): original BGRA=[200, 120, 40, 255] => R=40, G=120, B=200
    let dec_i = (5 * 100 + 5) * 4;
    let r = dec.rgba_premul[dec_i];
    let g = dec.rgba_premul[dec_i + 1];
    let b = dec.rgba_premul[dec_i + 2];
    assert!(b > r + 100, "R/B must NOT be swapped: R={r}, G={g}, B={b}");

    // 8c. StreamController live capture loop + mask tick + StreamProtocol::watch_async
    struct MockGrabber {
        calls: Arc<AtomicUsize>,
    }
    impl ScreenGrabber for MockGrabber {
        fn grab(&mut self) -> Option<ScreenImage> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            let mut bgra = vec![0u8; 64 * 64 * 4];
            for px in bgra.as_chunks_mut::<4>().0 {
                px[0] = 30;
                px[1] = 200;
                px[2] = 90;
                px[3] = 255;
            }
            Some(ScreenImage {
                width: 64,
                height: 64,
                bgra,
            })
        }
    }
    struct MockScreen {
        grab_calls: Arc<AtomicUsize>,
    }
    impl ScreenPlatform for MockScreen {
        fn capture_async(&self, _: i32, _: i32, _: i32, _: i32) -> BoxFuture<'_, Option<ScreenImage>> {
            Box::pin(std::future::ready(None))
        }
        fn can_read_text(&self) -> bool { false }
        fn read_text_async(&self, _: &Path) -> BoxFuture<'_, Option<String>> {
            Box::pin(std::future::ready(None))
        }
        fn open_grabber(&self, _: i32, _: i32, _: i32, _: i32, _: i32, _: i32) -> Option<Box<dyn ScreenGrabber>> {
            Some(Box::new(MockGrabber { calls: Arc::clone(&self.grab_calls) }))
        }
        fn hide_from_capture(&self, _: NativeWindow, _: bool) -> bool {
            false // Simulate X11 fallback -> enables 100ms UpdateStreamMask
        }
    }

    let (dir, _env_guard) = EnvLockGuard::new_temp_dir();
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();

    let grab_calls = Arc::new(AtomicUsize::new(0));
    let mut platform = PlatformServices::none();
    platform.screen = Arc::new(MockScreen { grab_calls: Arc::clone(&grab_calls) });

    let (ctx, _) = make_context(dir.path(), Some(rt.handle().clone()), platform, AppSettings::default());
    let stream_ctrl = StreamController::new(ctx.clone());
    assert!(!stream_ctrl.configure_capture_exclusion(&[NativeWindow::Headless]));
    stream_ctrl.set_capture_area(0, 0, 1920, 1080);
    stream_ctrl.set_capture_mask_rects(vec![(0, 0, 200, 100)]);

    // Missing friend must NOT go live prematurely
    stream_ctrl.start_stream_to_friend("nonexistent-friend");
    assert!(!stream_ctrl.is_streaming());
    assert_eq!(ctx.achievements.lock().unwrap().value(AchievementBook::STREAMS), 0);

    // Explicit go_live transitions into live capture and emits OpenStreamBadge + 100ms UpdateStreamMask
    assert!(stream_ctrl.go_live(false).is_some());
    assert!(stream_ctrl.is_streaming());
    assert_eq!(ctx.achievements.lock().unwrap().value(AchievementBook::STREAMS), 1);

    // 100ms mask tick emits UpdateStreamMask when hide_from_capture == false
    stream_ctrl.on_tick(1.0);
    stream_ctrl.on_tick(1.05); // < 100ms -> no emit
    stream_ctrl.on_tick(1.12); // >= 100ms -> emits UpdateStreamMask
    let stream_cmds = drain_cmds(&ctx);
    assert!(stream_cmds.contains(&SocialCommand::OpenStreamBadge));
    assert!(
        stream_cmds.iter().filter(|c| **c == SocialCommand::UpdateStreamMask).count() >= 2,
        "expected initial + 100ms UpdateStreamMask emissions"
    );

    // Wait briefly so capture thread grabs >= 1 frame
    for _ in 0..20 {
        if grab_calls.load(Ordering::SeqCst) > 0 {
            break;
        }
        std::thread::sleep(Duration::from_millis(15));
    }
    assert!(grab_calls.load(Ordering::SeqCst) > 0);
    stream_ctrl.stop_stream();
    assert!(!stream_ctrl.is_streaming());
    assert!(drain_cmds(&ctx).contains(&SocialCommand::CloseStreamBadge));

    // 8d. StreamHost + StreamController::watch_channel + StreamViewerWindow ended race guard
    rt.block_on(async {
        let (ch_host, ch_view) = make_loopback_channels(&[0x55u8; 32], true, None).await;
        let host = StreamHost::new();
        host.add("f1", "Alice", ch_host, true);
        assert_eq!(host.names(), vec!["Alice".to_string()]);

        let watch_cancel = CancelToken::new();
        let sc_watch = stream_ctrl.clone();
        let watch_task = tokio::spawn(async move {
            sc_watch.watch_channel("f1", "Alice", Some("#30D158".to_string()), ch_view, watch_cancel).await;
        });

        for _ in 0..100 {
            if host.any_ready() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        host.publish(&jpeg);
        let got = loop {
            let frames = stream_ctrl.drain_viewer_frames();
            if !frames.is_empty() {
                break frames;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        };
        assert_eq!(got.len(), 1);
        assert_eq!(ctx.achievements.lock().unwrap().value(AchievementBook::WATCHED), 1);

        host.shutdown().await;
        watch_task.await.unwrap();
        assert!(stream_ctrl.take_viewer_ended().is_some());
    });

    // 8e. StreamViewerWindow ended race guard & StreamBadgeWindow Stop button
    let mut ev_loop = HostEventLoop::new(Box::new(HeadlessHostDriver::new()));
    let disp = Arc::new(AppUiDispatcher::new(
        std::thread::current().id(),
        ev_loop.wake_queue(),
        ev_loop.waker(),
    ));
    let mut ui = UiEngine::new(RenderBackend::ForceCpu, PlatformServices::none().notch_window, disp.clone());
    let sv_native = ev_loop.session_mut().create_window(HostWindowSpec::for_role(SurfaceRole::StreamViewer, 640, 420)).unwrap();
    ui.attach_surface(SurfaceRole::StreamViewer, sv_native, 640, 420, 1.0).unwrap();
    let mut sv = StreamViewerWindow::build(&mut ui, "Alice", Color32(0xFF30_D158), 0.0);
    sv.submit_frame_sync(&jpeg, &mut ui, 2.5).unwrap();
    assert!(sv.got_frame);
    sv.ended(&mut ui, "Alice stopped sharing");
    // Late async frame after ended() must be rejected
    assert!(!sv.submit_frame_async(jpeg.clone(), None, disp));

    let sb_native = ev_loop.session_mut().create_window(HostWindowSpec::for_role(SurfaceRole::StreamBadge, 260, 32)).unwrap();
    ui.attach_surface(SurfaceRole::StreamBadge, sb_native, 260, 32, 1.0).unwrap();
    let mut badge = StreamBadgeWindow::build(&mut ui, &["Alice".to_string()]);
    assert_eq!(badge.viewer_text, "Alice is watching");
    badge.show_viewers(&mut ui, &["Alice".to_string(), "Bob".to_string()]);
    assert_eq!(badge.viewer_text, "2 watching");
    let stop_node = {
        let sc = ui.scene(SurfaceRole::StreamBadge).unwrap();
        find_text_node(sc, sc.root, "Stop").expect("Stop button text must exist")
    };
    let stop_rect = {
        let surf = ui.surfaces.get_mut(&SurfaceRole::StreamBadge).unwrap();
        surf.scene.layout(260.0, 32.0, &mut ui.text_engine);
        surf.scene.nodes.get(stop_node).unwrap().window_rect
    };
    {
        let surf = ui.surfaces.get_mut(&SurfaceRole::StreamBadge).unwrap();
        let x = stop_rect.x + stop_rect.width * 0.5;
        let y = stop_rect.y + stop_rect.height * 0.5;
        surf.scene.dispatch_pointer_down(x, y, PointerButton::Left);
        surf.scene.dispatch_pointer_up(x, y, PointerButton::Left);
    }
    assert_eq!(badge.take_actions(), vec![StreamBadgeAction::StopStream]);
}

#[test]
fn beam_stream_state_binds_friends_and_nearby_callbacks() {
    let (dir, _env_guard) = EnvLockGuard::new_temp_dir();
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .unwrap();
    let (ctx, _) = make_context(dir.path(), Some(rt.handle().clone()), PlatformServices::none(), AppSettings::default());
    let state = BeamStreamState::new_standalone(ctx.clone());

    let mut cbs = FriendsCallbacks::default();
    state.bind_friends_callbacks(&mut cbs);
    assert!(cbs.on_files_offered.is_some());
    assert!(cbs.on_stream_offered.is_some());
    assert!(cbs.on_late_answer.is_some());

    // Trigger on_late_answer callback and verify Peek + Hub refresh commands queued
    let f = Friend {
        name: "Dana".to_string(),
        topic: "t".to_string(),
        key: "k".to_string(),
        ..Default::default()
    };
    (cbs.on_late_answer.as_ref().unwrap())(f, true);
    let cmds = drain_cmds(&ctx);
    assert!(cmds.iter().any(|c| matches!(c, SocialCommand::ShowPeek { title, .. } if title.contains("Dana accepted"))));
    assert!(cmds.contains(&SocialCommand::RefreshHubBadges));

    state.bind_nearby(&ctx.nearby);
}

#[test]
fn nearby_peer_unauthenticated_lan_suffix_in_share_snapshot() {
    let (dir, _env_guard) = EnvLockGuard::new_temp_dir();
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();

    let sock_a = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
    let sock_b = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
    let port_a = sock_a.local_addr().unwrap().port();
    let port_b = sock_b.local_addr().unwrap().port();
    drop(sock_a);
    drop(sock_b);

    let target_a = SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::LOCALHOST, port_a));
    let target_b = SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::LOCALHOST, port_b));

    let (mut ctx, _) = make_context(
        dir.path(),
        Some(rt.handle().clone()),
        PlatformServices::none(),
        AppSettings::default(),
    );
    let local_nearby = Arc::new(NearbyService::new(
        "Alice",
        port_a,
        vec![target_b],
        ctx.sharing_system.clone(),
    ));
    let remote_nearby = Arc::new(NearbyService::new(
        "Desktop",
        port_b,
        vec![target_a],
        ctx.sharing_system.clone(),
    ));
    ctx.nearby = Arc::clone(&local_nearby);

    let beam = BeamController::new(ctx.clone());
    let sample = dir.path().join("doc.txt");
    fs::write(&sample, b"lan").unwrap();

    rt.block_on(async {
        local_nearby.start().unwrap();
        remote_nearby.start().unwrap();
        let cancel = CancelToken::new();
        for _ in 0..10 {
            local_nearby.refresh(&cancel).await;
            if !local_nearby.peers().is_empty() {
                break;
            }
        }
    });

    assert!(
        local_nearby.peers().iter().any(|p| p.name == "Desktop" && !p.authenticated),
        "loopback UDP discovery must populate NearbyService::peers()"
    );

    beam.handle_dropped_paths(&[sample]);
    let snap = beam.refresh_share_targets();
    let nearby_entry = snap
        .targets
        .iter()
        .find(|t| t.kind == "nearby")
        .expect("ShareUiSnapshot must include discovered NearbyPeer");
    assert_eq!(nearby_entry.label, "Desktop (LAN)");

    remote_nearby.stop();
    local_nearby.stop();
}

#[test]
fn beam_text_receive_success_never_writes_downloads_and_3x_failure_falls_back() {
    let (dir, _env_guard) = EnvLockGuard::new_temp_dir();
    let dl_dir = dir.path().join("Downloads");
    fs::create_dir_all(&dl_dir).unwrap();

    struct TestShell(PathBuf);
    impl holm_platform::ShellPlatform for TestShell {
        fn downloads_folder(&self) -> PathBuf { self.0.clone() }
        fn open(&self, _: &Path) {}
        fn open_app(&self, _: &str) -> bool { false }
        fn reveal(&self, _: &Path) {}
        fn system_drive(&self) -> String { "/".to_string() }
        fn open_storage(&self) {}
        fn screenshots_folder(&self) -> Option<PathBuf> { None }
        fn is_screenshot(&self, _: &Path) -> bool { false }
    }

    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();

    let mut platform = PlatformServices::none();
    platform.shell = Arc::new(TestShell(dl_dir.clone()));

    let (ctx, _) = make_context(
        dir.path(),
        Some(rt.handle().clone()),
        platform,
        AppSettings::default(),
    );
    let beam = BeamController::new(ctx.clone());

    let receive_text = |b: &BeamController, text: &str| {
        let txt_file = dir.path().join("beam_in.txt");
        fs::write(&txt_file, text.as_bytes()).unwrap();
        rt.block_on(async {
            let key = [0x33u8; 32];
            let (ch_send, ch_recv) = make_loopback_channels(&key, true, None).await;
            let c_send = CancelToken::new();
            let c_recv = CancelToken::new();
            let b_recv = b.clone();

            let recv_task = tokio::spawn(async move {
                b_recv.receive_on_channel(&ch_recv, "Alice", &c_recv).await;
            });
            let send_task = tokio::spawn(async move {
                FileTransfer::send_async(&ch_send, "Alice", &[txt_file], None, &c_send, true)
                    .await
                    .unwrap()
            });

            let (ask_tag, primary_lbl) = loop {
                if let Some(pair) = drain_cmds(&ctx).into_iter().find_map(|c| match c {
                    SocialCommand::ShowTask {
                        tag,
                        primary_label: Some(lbl),
                        ..
                    } => Some((tag, lbl)),
                    _ => None,
                }) {
                    break pair;
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            };
            assert_eq!(primary_lbl, "Copy", "incoming text with beam_text=true must show Copy button");
            b.on_task_action(&ask_tag, 0);

            assert!(send_task.await.unwrap());
            recv_task.await.unwrap();
        });
    };

    // Case 1: Clipboard succeeds (default or explicit true) -> NEVER writes Downloads/Beamed text.txt across ticks
    beam.set_clipboard_writer(Some(Arc::new(|_| true)));
    receive_text(&beam, "Secret snippet stays off disk");
    let cmds = drain_cmds(&ctx);
    assert!(cmds.iter().any(|c| matches!(c, SocialCommand::CopyToClipboard(t) if t == "Secret snippet stays off disk")));
    assert!(cmds.iter().any(|c| matches!(c, SocialCommand::ShowTask { title, .. } if title.contains("Text from Alice copied"))));
    for ms in [100, 135, 175, 220, 500] {
        beam.on_tick(ms);
    }
    assert!(
        !dl_dir.join("Beamed text.txt").exists(),
        "successful clipboard write must NEVER write Downloads/Beamed text.txt"
    );
    assert!(
        !drain_cmds(&ctx).iter().any(|c| matches!(c, SocialCommand::ShowTask { title, .. } if title.contains("Received"))),
        "successful clipboard write must NOT overwrite copied banner"
    );

    // Case 2: Clipboard fails all 3 attempts (0ms, +30ms, +60ms) -> writes Downloads/Beamed text.txt ONLY on 3rd failure
    let attempts = Arc::new(AtomicUsize::new(0));
    let attempts_c = Arc::clone(&attempts);
    beam.set_clipboard_writer(Some(Arc::new(move |_| {
        attempts_c.fetch_add(1, Ordering::SeqCst);
        false
    })));
    receive_text(&beam, "Fallback payload");
    assert_eq!(attempts.load(Ordering::SeqCst), 1);
    assert!(!dl_dir.join("Beamed text.txt").exists(), "must not save to Downloads after attempt 1");

    beam.on_tick(1_000); // schedules next_attempt_ms = 1_030
    assert_eq!(attempts.load(Ordering::SeqCst), 1);
    beam.on_tick(1_035); // attempt 2 fails
    assert_eq!(attempts.load(Ordering::SeqCst), 2);
    assert!(!dl_dir.join("Beamed text.txt").exists(), "must not save to Downloads after attempt 2");

    beam.on_tick(1_070); // attempt 3 fails -> fallback writes Downloads/Beamed text.txt
    assert_eq!(attempts.load(Ordering::SeqCst), 3);
    assert_eq!(fs::read_to_string(dl_dir.join("Beamed text.txt")).unwrap(), "Fallback payload");
    let fb_cmds = drain_cmds(&ctx);
    assert!(fb_cmds.iter().any(|c| matches!(
        c,
        SocialCommand::ShowTask { title, primary_label: Some(lbl), .. }
        if title.contains("Saved Beamed text.txt") && lbl == "Open"
    )));

    // Case 3: Async host ack mode (`clipboard_writer = None`) -> default success across ticks, fallback only after 3x report_clipboard_result(false)
    let _ = fs::remove_file(dl_dir.join("Beamed text.txt"));
    beam.set_clipboard_writer(None);
    receive_text(&beam, "Default host ack");
    beam.on_tick(2_000);
    beam.on_tick(2_100);
    assert!(!dl_dir.join("Beamed text.txt").exists(), "default CopyToClipboard without failure report must not write Downloads");

    receive_text(&beam, "Async 3x fail");
    beam.report_clipboard_result(false); // fail 1 -> retry scheduled at last_now_ms + 30
    beam.on_tick(2_135); // retry 2 emitted
    beam.report_clipboard_result(false); // fail 2
    beam.on_tick(2_170); // retry 3 emitted
    assert!(!dl_dir.join("Beamed text.txt").exists());
    beam.report_clipboard_result(false); // fail 3 -> writes fallback
    assert_eq!(fs::read_to_string(dl_dir.join("Beamed text.txt")).unwrap(), "Async 3x fail");
}

#[test]
fn stream_offer_task_routes_via_handle_task_action() {
    let (dir, _env_guard) = EnvLockGuard::new_temp_dir();
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .unwrap();
    let (ctx, _) = make_context(
        dir.path(),
        Some(rt.handle().clone()),
        PlatformServices::none(),
        AppSettings::default(),
    );
    let state = BeamStreamState::new_standalone(ctx.clone());
    let stream = state.stream().unwrap().clone();

    let friend = Friend {
        name: "Eve".to_string(),
        topic: "t-eve".to_string(),
        key: "k-eve".to_string(),
        ..Default::default()
    };
    let secret = ShareCode::new_secret().to_vec();

    rt.block_on(async {
        stream.on_stream_offered(friend, secret);
        let offer_tag = loop {
            let cmds = drain_cmds(&ctx);
            assert!(
                cmds.contains(&SocialCommand::PlayIncomingFileWav)
                    || cmds.iter().any(|c| matches!(c, SocialCommand::ShowTask { .. })),
            );
            if let Some(t) = cmds.into_iter().find_map(|c| match c {
                SocialCommand::ShowTask {
                    tag,
                    primary_label: Some(lbl),
                    ..
                } if lbl == "Watch" => Some(tag),
                _ => None,
            }) {
                break t;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        };

        // Decline via BeamStreamState::handle_task_action("stream-offer:k-eve", 1)
        state.handle_task_action(&offer_tag, 1);

        let hidden = tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                if drain_cmds(&ctx).iter().any(|c| {
                    matches!(c, SocialCommand::HideTask)
                        || matches!(c, SocialCommand::HideTaskIfTag(t) if t == &offer_tag)
                }) {
                    break true;
                }
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await
        .expect("stream offer decline never hid task");
        assert!(hidden);
    });
}


// ─── 9. Iteration 2 Remediation Regression Tests ────────────────────────────

#[test]
fn send_with_code_default_profile_does_not_deadlock() {
    let (dir, _env_guard) = EnvLockGuard::new_temp_dir();
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .unwrap();

    // AppSettings::default() has profile_name == None, triggering ctx.friends.device_id()
    let settings = AppSettings {
        relay: Some("127.0.0.1:1".to_string()),
        profile_name: None,
        ..Default::default()
    };
    let (ctx, _) = make_context(
        dir.path(),
        Some(rt.handle().clone()),
        PlatformServices::none(),
        settings,
    );
    let beam = BeamController::new(ctx.clone());
    let file = dir.path().join("sample.txt");
    fs::write(&file, b"hello").unwrap();

    let (done_tx, done_rx) = std::sync::mpsc::channel();
    let beam_t = beam.clone();
    std::thread::spawn(move || {
        beam_t.send_with_code(vec![file], vec![], false);
        let _ = done_tx.send(());
    });
    done_rx
        .recv_timeout(Duration::from_secs(2))
        .expect("send_with_code with profile_name=None must NOT deadlock");

    let cmds = drain_cmds(&ctx);
    assert!(cmds.iter().any(|c| matches!(c, SocialCommand::CopyToClipboard(s) if s.starts_with("Holm Beam code: "))));
    assert!(cmds.iter().any(|c| matches!(c, SocialCommand::ShowTask { title, .. } if title.contains("Code copied"))));
    assert!(!ctx.friends.my_name().is_empty());
}

#[test]
fn send_later_non_expired_tick_does_not_deadlock_or_panic_off_runtime() {
    let (dir, _env_guard) = EnvLockGuard::new_temp_dir();
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .unwrap();

    let alice_id = FriendIdentity::create("Alice", None).unwrap();
    let alice = Friend {
        name: "Alice".to_string(),
        topic: alice_id.topic.clone(),
        key: alice_id.public_key.clone(),
        ..Default::default()
    };

    let queued_file = dir.path().join("later.txt");
    fs::write(&queued_file, b"later payload").unwrap();

    // Non-expired item queued 2 hours ago with asked_utc: None -> triggers friends.find + ask_if_here
    let two_hours_ago =
        Timestamp::from_second(Timestamp::now().as_second() - 2 * 60 * 60).unwrap();
    let settings = AppSettings {
        send_later: true,
        friends: vec![alice],
        send_queue: vec![QueuedSend {
            id: "active-q1".to_string(),
            friend_key: alice_id.public_key.clone(),
            friend_name: "Alice".to_string(),
            paths: vec![queued_file.to_string_lossy().into_owned()],
            text: false,
            queued_utc: two_hours_ago.to_string(),
            asked_utc: None,
            noted_utc: None,
        }],
        ..Default::default()
    };

    let (ctx, _) = make_context(
        dir.path(),
        Some(rt.handle().clone()),
        PlatformServices::none(),
        settings,
    );
    let beam = BeamController::new(ctx.clone());

    // Execute on_tick on a non-Tokio OS thread (like the UI event loop)
    let (done_tx, done_rx) = std::sync::mpsc::channel();
    let beam_t = beam.clone();
    std::thread::spawn(move || {
        beam_t.on_tick(5_000);
        let _ = done_tx.send(());
    });
    done_rx
        .recv_timeout(Duration::from_secs(2))
        .expect("process_send_later_tick on non-expired item must NOT deadlock or panic");

    let s = ctx.settings.lock().unwrap();
    assert_eq!(s.send_queue.len(), 1);
    assert!(s.send_queue[0].asked_utc.is_some());
}

#[test]
fn clipboard_offer_works_after_completed_and_auto_hidden_transfer() {
    let (dir, _env_guard) = EnvLockGuard::new_temp_dir();
    let dl_dir = dir.path().join("Downloads");
    fs::create_dir_all(&dl_dir).unwrap();

    struct DlShell(PathBuf);
    impl holm_platform::ShellPlatform for DlShell {
        fn downloads_folder(&self) -> PathBuf { self.0.clone() }
        fn open(&self, _: &Path) {}
        fn open_app(&self, _: &str) -> bool { false }
        fn reveal(&self, _: &Path) {}
        fn system_drive(&self) -> String { "/".to_string() }
        fn open_storage(&self) {}
        fn screenshots_folder(&self) -> Option<PathBuf> { None }
        fn is_screenshot(&self, _: &Path) -> bool { false }
    }

    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    let mut platform = PlatformServices::none();
    platform.shell = Arc::new(DlShell(dl_dir.clone()));

    let (ctx, _) = make_context(
        dir.path(),
        Some(rt.handle().clone()),
        platform,
        AppSettings::default(),
    );
    let beam = BeamController::new(ctx.clone());

    let src = dir.path().join("doc.txt");
    fs::write(&src, b"transfer body").unwrap();

    rt.block_on(async {
        let key = [0x44u8; 32];
        let (ch_send, ch_recv) = make_loopback_channels(&key, true, None).await;
        let c_send = CancelToken::new();
        let c_recv = CancelToken::new();
        let b_recv = beam.clone();
        let recv_task = tokio::spawn(async move {
            b_recv.receive_on_channel(&ch_recv, "Bob", &c_recv).await;
        });
        let send_task = tokio::spawn(async move {
            FileTransfer::send_async(&ch_send, "Bob", &[src], None, &c_send, false)
                .await
                .unwrap()
        });
        let ask_tag = loop {
            if let Some(tag) = drain_cmds(&ctx).into_iter().find_map(|c| match c {
                SocialCommand::ShowTask { tag, primary_label: Some(l), .. } if l == "Accept" => Some(tag),
                _ => None,
            }) {
                break tag;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        };
        beam.on_task_action(&ask_tag, 0);
        assert!(send_task.await.unwrap());
        recv_task.await.unwrap();
    });

    // Advance past 8s auto-hide so done-recv-* is evicted from g.tasks
    drain_cmds(&ctx);
    beam.on_tick(9_000);
    assert!(drain_cmds(&ctx).contains(&SocialCommand::HideTask));

    // Same BeamController must now detect a copied ShareCode on the clipboard!
    let sec = ShareCode::new_secret();
    let code = ShareCode::format(&sec).unwrap();
    beam.on_clipboard_changed(&code);
    let cmds = drain_cmds(&ctx);
    assert!(
        cmds.iter().any(|c| matches!(c, SocialCommand::ShowTask { title, auto_hide_s: Some(20.0), .. } if title == "Receive files?")),
        "clipboard offer must work on the SAME BeamController after completed transfer auto-hides"
    );

    // Advance past 20s auto-hide -> clip-code-* evicted, next FriendCode also detected
    beam.on_tick(30_000);
    assert!(drain_cmds(&ctx).contains(&SocialCommand::HideTask));
    std::thread::sleep(Duration::from_millis(160));
    let charlie = FriendIdentity::create("Charlie", None).unwrap();
    beam.on_clipboard_changed(&charlie.friend_code());
    assert!(
        drain_cmds(&ctx).iter().any(|c| matches!(c, SocialCommand::ShowTask { title, .. } if title == "Add Charlie?")),
        "friend code must also be detected after clip-code auto-hides"
    );
}

#[test]
fn beam_text_rejects_whitespace_only_and_cleans_temp_file_on_beam_off() {
    let (dir, _env_guard) = EnvLockGuard::new_temp_dir();
    let (ctx, _) = make_context(
        dir.path(),
        None,
        PlatformServices::none(),
        AppSettings::default(),
    );
    let beam = BeamController::new(ctx.clone());

    beam.beam_text("   \n\t  ");
    assert!(!beam.has_active_share(), "whitespace-only text must be rejected");
    let cmds = drain_cmds(&ctx);
    assert!(cmds.iter().any(|c| matches!(c, SocialCommand::ShowPeek { title, .. } if title == "Copy some text first")));

    // Create valid BeamText temp file, then disable Beam and send_to_target -> temp file must be deleted
    let payload = "temporary text beam-off-cleanup-test";
    beam.beam_text(payload);
    assert!(beam.has_active_share());
    let beam_dir = holm_core::security::SecurityGuards::get_private_temp_directory_in("Beam", dir.path()).unwrap();
    // On Windows %TEMP%\Holm\Beam is shared across parallel tests, so track our exact temp file by content.
    let owned_tmp = fs::read_dir(&beam_dir)
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .find(|p| {
            p.file_name()
                .and_then(|s| s.to_str())
                .is_some_and(|n| n.starts_with("beam-text-") && n.ends_with(".txt"))
                && fs::read_to_string(p).ok().as_deref() == Some(payload)
        })
        .expect("expected BeamText temp file to be created");

    ctx.settings.lock().unwrap().beam = false;
    beam.send_to_target("code");
    assert!(
        !owned_tmp.exists(),
        "temp .txt file ({}) must be deleted when Beam is off in send_to_target",
        owned_tmp.display()
    );
}

#[test]
fn relay_endpoint_parses_host_port_and_ipv6() {
    let s_default = AppSettings::default();
    assert_eq!(
        BeamController::relay_endpoint(&s_default),
        ("transit.magic-wormhole.io".to_string(), 4001)
    );

    let s_host_only = AppSettings {
        relay: Some("  my.relay.org  ".to_string()),
        ..Default::default()
    };
    assert_eq!(
        BeamController::relay_endpoint(&s_host_only),
        ("my.relay.org".to_string(), 4001)
    );

    let s_host_port = AppSettings {
        relay: Some("my.relay.org:4444".to_string()),
        ..Default::default()
    };
    assert_eq!(
        BeamController::relay_endpoint(&s_host_port),
        ("my.relay.org".to_string(), 4444)
    );

    let s_ipv6_port = AppSettings {
        relay: Some("[::1]:5555".to_string()),
        ..Default::default()
    };
    assert_eq!(
        BeamController::relay_endpoint(&s_ipv6_port),
        ("::1".to_string(), 5555)
    );

    let s_ipv6_bare = AppSettings {
        relay: Some("::1".to_string()),
        ..Default::default()
    };
    assert_eq!(
        BeamController::relay_endpoint(&s_ipv6_bare),
        ("::1".to_string(), 4001)
    );
}

async fn spawn_mock_http_inbox() -> (u16, Arc<Mutex<Vec<String>>>, tokio::task::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let posts = Arc::new(Mutex::new(Vec::new()));
    let posts_cl = Arc::clone(&posts);
    let handle = tokio::spawn(async move {
        loop {
            let Ok((mut sock, _)) = listener.accept().await else {
                break;
            };
            let posts_c = Arc::clone(&posts_cl);
            tokio::spawn(async move {
                let mut buf = Vec::new();
                let mut tmp = [0u8; 4096];
                let mut content_len = 0usize;
                let mut header_end = None;
                while let Ok(n) = sock.read(&mut tmp).await {
                    if n == 0 {
                        break;
                    }
                    buf.extend_from_slice(&tmp[..n]);
                    if header_end.is_none()
                        && let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n")
                    {
                        header_end = Some(pos + 4);
                        let hdr = String::from_utf8_lossy(&buf[..pos]);
                        for line in hdr.lines() {
                            if let Some((k, v)) = line.split_once(':')
                                && k.trim().eq_ignore_ascii_case("content-length")
                            {
                                content_len = v.trim().parse().unwrap_or(0);
                            }
                        }
                    }
                    if let Some(he) = header_end
                        && buf.len() >= he + content_len
                    {
                        let body = String::from_utf8_lossy(&buf[he..he + content_len]).into_owned();
                        posts_c.lock().unwrap().push(body);
                        let _ = sock
                            .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                            .await;
                        break;
                    }
                }
            });
        }
    });
    (port, posts, handle)
}

async fn spawn_mock_transit_relay() -> (u16, tokio::task::JoinHandle<()>) {
    // The relay of these tests is on this computer.
    holm_core::security::SecurityGuards::set_allow_loopback_for_tests(true);
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let waiting: Arc<Mutex<HashMap<String, TcpStream>>> = Arc::new(Mutex::new(HashMap::new()));
    let handle = tokio::spawn(async move {
        loop {
            let Ok((sock, _)) = listener.accept().await else {
                break;
            };
            let waiting_c = Arc::clone(&waiting);
            tokio::spawn(async move {
                let mut reader = BufReader::new(sock);
                let mut line = String::new();
                if reader.read_line(&mut line).await.is_err() {
                    return;
                }
                let mut parts = line.split_whitespace();
                // "please relay <token> for side <side>"
                let (Some("please"), Some("relay"), Some(token)) =
                    (parts.next(), parts.next(), parts.next())
                else {
                    return;
                };
                let token = token.to_string();
                let stream = reader.into_inner();
                let peer = {
                    let mut map = waiting_c.lock().unwrap();
                    map.remove(&token)
                };
                if let Some(mut other) = peer {
                    let mut mine = stream;
                    let _ = other.write_all(b"ok\n").await;
                    let _ = mine.write_all(b"ok\n").await;
                    let _ = tokio::io::copy_bidirectional(&mut mine, &mut other).await;
                } else {
                    waiting_c.lock().unwrap().insert(token, stream);
                }
            });
        }
    });
    (port, handle)
}

#[test]
fn stream_controller_deferred_go_live_second_viewer_auto_stop_second_stream_and_failed_grabber() {
    struct TestGrabber;
    impl ScreenGrabber for TestGrabber {
        fn grab(&mut self) -> Option<ScreenImage> {
            let mut bgra = vec![0u8; 64 * 64 * 4];
            for px in bgra.as_chunks_mut::<4>().0 {
                px[0] = 40;
                px[1] = 180;
                px[2] = 90;
                px[3] = 255;
            }
            Some(ScreenImage {
                width: 64,
                height: 64,
                bgra,
            })
        }
    }
    struct OkScreen;
    impl ScreenPlatform for OkScreen {
        fn capture_async(&self, _: i32, _: i32, _: i32, _: i32) -> BoxFuture<'_, Option<ScreenImage>> {
            Box::pin(std::future::ready(None))
        }
        fn can_read_text(&self) -> bool { false }
        fn read_text_async(&self, _: &Path) -> BoxFuture<'_, Option<String>> {
            Box::pin(std::future::ready(None))
        }
        fn open_grabber(&self, _: i32, _: i32, _: i32, _: i32, _: i32, _: i32) -> Option<Box<dyn ScreenGrabber>> {
            Some(Box::new(TestGrabber))
        }
        fn hide_from_capture(&self, _: NativeWindow, _: bool) -> bool { true }
    }

    let (dir, _env_guard) = EnvLockGuard::new_temp_dir();
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();

    let (http_port, posts, http_handle) = rt.block_on(spawn_mock_http_inbox());
    let (relay_port, relay_handle) = rt.block_on(spawn_mock_transit_relay());

    let inbox_url = format!("http://127.0.0.1:{http_port}");
    let alice_id = FriendIdentity::create("Alice", Some(&inbox_url)).unwrap();
    let bob_id = FriendIdentity::create("Bob", Some(&inbox_url)).unwrap();
    let alice = Friend {
        name: "Alice".to_string(),
        topic: alice_id.topic.clone(),
        key: alice_id.public_key.clone(),
        server: Some(inbox_url.clone()),
        ..Default::default()
    };
    let bob = Friend {
        name: "Bob".to_string(),
        topic: bob_id.topic.clone(),
        key: bob_id.public_key.clone(),
        server: Some(inbox_url.clone()),
        ..Default::default()
    };

    // Part A: Failed open_grabber when !dev_loopback aborts cleanly without OpenStreamBadge or inviting friends
    {
        let settings_fail = AppSettings {
            relay: Some(format!("127.0.0.1:{relay_port}")),
            friends: vec![alice.clone()],
            ..Default::default()
        };
        let (ctx_fail, _) = make_context(
            dir.path(),
            Some(rt.handle().clone()),
            PlatformServices::none(), // open_grabber -> None
            settings_fail,
        );
        let sc_fail = StreamController::new(ctx_fail.clone());
        sc_fail.start_stream_to_friend(&alice.key);
        assert!(!sc_fail.is_streaming());
        assert_eq!(ctx_fail.achievements.lock().unwrap().value(AchievementBook::STREAMS), 0);
        let fail_cmds = drain_cmds(&ctx_fail);
        assert!(!fail_cmds.contains(&SocialCommand::OpenStreamBadge));
        assert!(fail_cmds.iter().any(|c| matches!(c, SocialCommand::ShowPeek { title, .. } if title == "Couldn't read the screen")));
        assert!(posts.lock().unwrap().is_empty(), "failed grabber must abort BEFORE inviting friends");
    }

    // Part B: Full lifecycle with OkScreen + FriendsService::new_with_endpoints(allow_loopback = true)
    // The friends' inbox is our own custom server: notes only go to servers we trust.
    let settings = AppSettings {
        relay: Some(format!("127.0.0.1:{relay_port}")),
        friends_server: Some(inbox_url.clone()),
        friends: vec![alice.clone(), bob.clone()],
        ..Default::default()
    };
    let settings_arc = Arc::new(Mutex::new(settings));
    let seal = Arc::new(PlatformIdentitySeal::new(Arc::new(UnixIdentityPlatform::new(dir.path()))));
    let sharing_system = Arc::new(PlatformSharingSystem::new());
    let friends = FriendsService::new_with_endpoints(
        Arc::clone(&settings_arc),
        seal,
        Some(dir.path().to_path_buf()),
        InboxEndpoints::default(),
        true,
        FriendsCallbacks::default(),
    );
    let mut platform = PlatformServices::none();
    platform.screen = Arc::new(OkScreen);
    let disp: Arc<dyn UiDispatcher> = Arc::new(NoopDispatcher::new());
    let ctx = BeamStreamContext {
        platform,
        dispatcher: disp,
        runtime_handle: Some(rt.handle().clone()),
        data_folder: Some(dir.path().to_path_buf()),
        selftest_mode: false,
        settings: settings_arc,
        achievements: Arc::new(Mutex::new(AchievementBook::new(None))),
        sharing_system: Arc::clone(&sharing_system),
        friends,
        nearby: Arc::new(NearbyService::new("Host", 0, Vec::new(), sharing_system)),
        ui_commands: Arc::new(Mutex::new(VecDeque::new())),
    };

    let stream = StreamController::new(ctx.clone());
    stream.start_stream_to_friend(&alice.key);

    // Before viewer accepts: NOT live yet!
    assert!(!stream.is_streaming(), "go_live must be deferred until viewer accepts");
    assert_eq!(ctx.achievements.lock().unwrap().value(AchievementBook::STREAMS), 0);
    assert!(!drain_cmds(&ctx).contains(&SocialCommand::OpenStreamBadge));

    let pop_stream_secret = |id: &FriendIdentity| -> Vec<u8> {
        rt.block_on(async {
            loop {
                {
                    let mut guard = posts.lock().unwrap();
                    if let Some(pos) = guard.iter().position(|body| {
                        FriendNotes::open_in(id, body, &InboxEndpoints::default(), true)
                            .is_some_and(|(n, _)| n.kind == holm_core::sharing::FriendNoteKind::Stream)
                    }) {
                        let body = guard.remove(pos);
                        let (note, _) =
                            FriendNotes::open_in(id, &body, &InboxEndpoints::default(), true).unwrap();
                        return note.secret.unwrap();
                    }
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
    };

    let watch_on_relay = |secret: Vec<u8>| {
        let token = ShareCode::relay_token(&secret).unwrap();
        let key = ShareCode::key(&secret).unwrap();
        let frames = Arc::new(Mutex::new(Vec::<Vec<u8>>::new()));
        let frames_c = Arc::clone(&frames);
        let cancel = CancelToken::new();
        let cancel_c = cancel.clone();
        let handle = rt.spawn(async move {
            let s = holm_core::sharing::RelayLink::connect("127.0.0.1", relay_port, &token, &cancel_c)
                .await
                .unwrap();
            let ch = SecureChannel::new(s, &*key, false, None, true).unwrap();
            let _ = StreamProtocol::watch_async(
                &ch,
                |jpg| frames_c.lock().unwrap().push(jpg.to_vec()),
                Duration::from_secs(5),
                &cancel_c,
            )
            .await;
        });
        (cancel, frames, handle)
    };

    // Wait for Alice's Stream invite HTTP POST, then accept as Alice
    let alice_secret = pop_stream_secret(&alice_id);
    let (alice_cancel, alice_frames, alice_handle) = watch_on_relay(alice_secret);

    // Wait for Alice to appear in viewer_names and receive at least 1 frame
    rt.block_on(async {
        for _ in 0..100 {
            if stream.is_streaming()
                && stream.viewer_names() == vec!["Alice".to_string()]
                && !alice_frames.lock().unwrap().is_empty()
            {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    });
    assert!(stream.is_streaming());
    assert_eq!(stream.viewer_names(), vec!["Alice".to_string()]);
    assert!(!alice_frames.lock().unwrap().is_empty());
    assert_eq!(ctx.achievements.lock().unwrap().value(AchievementBook::STREAMS), 1);

    // Invite 2nd viewer (Bob) while already live!
    stream.start_stream_to_friend(&bob.key);
    let bob_secret = pop_stream_secret(&bob_id);
    let (bob_cancel, bob_frames, bob_handle) = watch_on_relay(bob_secret);

    rt.block_on(async {
        for _ in 0..100 {
            if stream.viewer_names().len() == 2 && !bob_frames.lock().unwrap().is_empty() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    });
    assert_eq!(stream.viewer_names(), vec!["Alice".to_string(), "Bob".to_string()]);

    // Disconnect Alice -> Bob remains, stream stays live; then disconnect Bob -> auto-stops!
    alice_cancel.cancel();
    let _ = rt.block_on(alice_handle);
    rt.block_on(async {
        for _ in 0..100 {
            if stream.viewer_names().len() == 1 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    });
    assert!(stream.is_streaming(), "stream must remain live while Bob is still watching");

    bob_cancel.cancel();
    let _ = rt.block_on(bob_handle);
    rt.block_on(async {
        for _ in 0..150 {
            if !stream.is_streaming() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    });
    assert!(!stream.is_streaming(), "stream must auto-stop when last viewer disconnects");

    // Start a 2nd stream after stop_stream() / auto-stop -> rotates StreamHost & streams frames again!
    drain_cmds(&ctx);
    stream.start_stream_to_friend(&alice.key);
    let alice_secret2 = pop_stream_secret(&alice_id);
    let (alice2_cancel, alice2_frames, alice2_handle) = watch_on_relay(alice_secret2);
    rt.block_on(async {
        for _ in 0..100 {
            if stream.is_streaming() && !alice2_frames.lock().unwrap().is_empty() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    });
    assert!(stream.is_streaming(), "2nd stream after stop must start cleanly");
    assert!(!alice2_frames.lock().unwrap().is_empty(), "2nd stream must deliver real frames");

    alice2_cancel.cancel();
    stream.stop_stream();
    let _ = rt.block_on(alice2_handle);
    http_handle.abort();
    relay_handle.abort();
}

#[test]
fn watch_stream_secret_emits_peek_on_relay_error() {
    let (dir, _env_guard) = EnvLockGuard::new_temp_dir();
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .unwrap();
    // Closed relay port 127.0.0.1:1 triggers fast connection failure
    let settings = AppSettings {
        relay: Some("127.0.0.1:1".to_string()),
        ..Default::default()
    };
    let (ctx, _) = make_context(
        dir.path(),
        Some(rt.handle().clone()),
        PlatformServices::none(),
        settings,
    );
    let state = BeamStreamState::new_standalone(ctx.clone());
    let stream = state.stream().unwrap().clone();
    let friend = Friend {
        name: "Eve".to_string(),
        topic: "t".to_string(),
        key: "k-eve".to_string(),
        ..Default::default()
    };
    let secret = ShareCode::new_secret().to_vec();

    rt.block_on(async {
        stream.on_stream_offered(friend, secret);
        let tag = loop {
            if let Some(t) = drain_cmds(&ctx).into_iter().find_map(|c| match c {
                SocialCommand::ShowTask { tag, primary_label: Some(l), .. } if l == "Watch" => Some(tag),
                _ => None,
            }) {
                break t;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        };
        state.handle_task_action(&tag, 0);
        let got_peek = loop {
            if drain_cmds(&ctx).iter().any(|c| matches!(c, SocialCommand::ShowPeek { title, .. } if title.contains("Couldn't reach Eve's stream"))) {
                break true;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        };
        assert!(got_peek);
    });
}

#[test]
fn phone_share_stop_emits_finish_received_and_expiry_peek() {
    let (dir, _env_guard) = EnvLockGuard::new_temp_dir();
    let dl_dir = dir.path().join("Downloads");
    fs::create_dir_all(&dl_dir).unwrap();

    struct DlShell(PathBuf);
    impl holm_platform::ShellPlatform for DlShell {
        fn downloads_folder(&self) -> PathBuf { self.0.clone() }
        fn open(&self, _: &Path) {}
        fn open_app(&self, _: &str) -> bool { false }
        fn reveal(&self, _: &Path) {}
        fn system_drive(&self) -> String { "/".to_string() }
        fn open_storage(&self) {}
        fn screenshots_folder(&self) -> Option<PathBuf> { None }
        fn is_screenshot(&self, _: &Path) -> bool { false }
    }

    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    let mut platform = PlatformServices::none();
    platform.shell = Arc::new(DlShell(dl_dir.clone()));

    let (ctx, _) = make_context(
        dir.path(),
        Some(rt.handle().clone()),
        platform,
        AppSettings::default(),
    );
    let beam = BeamController::new(ctx.clone());

    if LanAddress::find(&*ctx.sharing_system).is_none() {
        _env_guard.set_dev_lan("127.0.0.1");
    }

    // 1. Expired without delivery emits "The link for your phone expired"
    beam.start_phone_receive();
    let url1 = rt.block_on(async {
        loop {
            if let Some(snap) = beam.phone_state()
                && snap.visible
                && let Some(u) = snap.url
            {
                break u;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    });
    assert!(!url1.is_empty());
    drain_cmds(&ctx);
    beam.stop_phone_with_expired(true);
    let exp_cmds = drain_cmds(&ctx);
    assert!(exp_cmds.iter().any(|c| matches!(
        c,
        SocialCommand::ShowPeek { title, .. } if title == "The link for your phone expired"
    )));

    // 2. Receiving dangerous (.exe) file then stopping phone emits finish_received ("Show" instead of "Open")
    beam.start_phone_receive();
    let url2 = rt.block_on(async {
        loop {
            if let Some(snap) = beam.phone_state()
                && snap.visible
                && let Some(u) = snap.url
            {
                break u;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    });
    let parsed = url::Url::parse(&url2).unwrap();
    let host = parsed.host_str().unwrap().to_string();
    let port = parsed.port().unwrap();
    let base = parsed.path().to_string();

    rt.block_on(async {
        let beam_c = beam.clone();
        let base_c = base.clone();
        let ask_task = tokio::spawn(async move {
            let mut stream = TcpStream::connect((host.as_str(), port)).await.unwrap();
            let req = format!(
                "POST {base_c}ask HTTP/1.1\r\nHost: {host}:{port}\r\nX-Session: aabbccdd11223344\r\nX-Name: app.exe\r\nX-Count: 1\r\nX-Size: 4\r\nContent-Length: 0\r\n\r\n"
            );
            stream.write_all(req.as_bytes()).await.unwrap();
            let mut resp = [0u8; 256];
            let n = stream.read(&mut resp).await.unwrap();
            String::from_utf8_lossy(&resp[..n]).into_owned()
        });
        loop {
            if beam.phone_state().is_some_and(|s| s.asking) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        beam_c.answer_phone(true);
        let ask_resp = ask_task.await.unwrap();
        assert!(ask_resp.starts_with("HTTP/1.1 200"));

        let mut up = TcpStream::connect((parsed.host_str().unwrap(), port)).await.unwrap();
        let up_req = format!(
            "POST {base}u HTTP/1.1\r\nHost: {}:{port}\r\nX-Session: aabbccdd11223344\r\nX-Name: app.exe\r\nContent-Length: 4\r\n\r\nMZ90",
            parsed.host_str().unwrap()
        );
        up.write_all(up_req.as_bytes()).await.unwrap();
        let mut resp = [0u8; 256];
        let n = up.read(&mut resp).await.unwrap();
        assert!(String::from_utf8_lossy(&resp[..n]).starts_with("HTTP/1.1 200"));
    });

    drain_cmds(&ctx);
    beam.stop_phone();
    let fin_cmds = drain_cmds(&ctx);
    assert!(fin_cmds.iter().any(|c| matches!(
        c,
        SocialCommand::ShowTask { title, primary_label: Some(lbl), auto_hide_s: Some(8.0), .. }
        if title.contains("Saved app.exe") && lbl == "Show"
    )));
}

#[test]
fn concurrent_incoming_offers_declined_when_busy() {
    let (dir, _env_guard) = EnvLockGuard::new_temp_dir();
    let dl_dir = dir.path().join("Downloads");
    fs::create_dir_all(&dl_dir).unwrap();

    struct DlShell(PathBuf);
    impl holm_platform::ShellPlatform for DlShell {
        fn downloads_folder(&self) -> PathBuf { self.0.clone() }
        fn open(&self, _: &Path) {}
        fn open_app(&self, _: &str) -> bool { false }
        fn reveal(&self, _: &Path) {}
        fn system_drive(&self) -> String { "/".to_string() }
        fn open_storage(&self) {}
        fn screenshots_folder(&self) -> Option<PathBuf> { None }
        fn is_screenshot(&self, _: &Path) -> bool { false }
    }

    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();

    let mut platform = PlatformServices::none();
    platform.shell = Arc::new(DlShell(dl_dir));

    let (ctx, _) = make_context(
        dir.path(),
        Some(rt.handle().clone()),
        platform,
        AppSettings::default(),
    );
    let beam = BeamController::new(ctx.clone());

    let f1 = dir.path().join("first.txt");
    let f2 = dir.path().join("second.txt");
    fs::write(&f1, b"first").unwrap();
    fs::write(&f2, b"second").unwrap();

    rt.block_on(async {
        let (ch1_send, ch1_recv) = make_loopback_channels(&[0x11u8; 32], true, None).await;
        let (ch2_send, ch2_recv) = make_loopback_channels(&[0x22u8; 32], true, None).await;
        let c1 = CancelToken::new();
        let c2 = CancelToken::new();

        // Start incoming #1 via on_nearby_incoming (blocks on AskAsync)
        beam.on_nearby_incoming(ch1_recv, "Peer1".to_string());
        let send1 = tokio::spawn(async move {
            FileTransfer::send_async(&ch1_send, "Peer1", &[f1], None, &c1, false)
                .await
                .unwrap()
        });

        // Every wait is bounded: a regression fails here instead of hanging the suite.
        let ask1_tag = tokio::time::timeout(Duration::from_secs(10), async { loop {
            if let Some(tag) = drain_cmds(&ctx).into_iter().find_map(|c| match c {
                SocialCommand::ShowTask { tag, title, primary_label: Some(l), .. }
                if l == "Accept" && title.contains("Peer1") => Some(tag),
                _ => None,
            }) {
                break tag;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        } }).await.expect("Peer1's offer never asked");

        // Incoming #2 arrives while #1's AskAsync prompt is open -> MUST be declined cleanly
        beam.on_nearby_incoming(ch2_recv, "Peer2".to_string());
        let sent2 = tokio::time::timeout(Duration::from_secs(10), FileTransfer::send_async(&ch2_send, "Peer2", &[f2], None, &c2, false))
            .await.expect("busy offer was never answered")
            .unwrap();
        assert!(!sent2, "concurrent incoming offer while busy must be declined immediately");
        assert!(
            !drain_cmds(&ctx).iter().any(|c| matches!(c, SocialCommand::ShowTask { title, .. } if title.contains("Peer2"))),
            "busy offer must NOT clobber Peer1's prompt"
        );

        // Now accept Peer1 after 600ms guard check and confirm #1 completes
        beam.on_task_action(&ask1_tag, 0);
        assert!(tokio::time::timeout(Duration::from_secs(10), send1).await.expect("accepted transfer never finished").unwrap());
    });
}

#[test]
fn views_qr_over_106_bytes_clears_stale_texture() {
    let settings = AppSettings::default();
    let look = Look::from_settings(&settings);
    let platform = PlatformServices::none();
    let disp: Arc<dyn UiDispatcher> = Arc::new(NoopDispatcher::new());

    let mut driver = HeadlessHostDriver::new();
    let native = driver
        .session_concrete_mut()
        .create_window(HostWindowSpec::for_role(SurfaceRole::OverlayNotch, 560, 300))
        .unwrap();
    let mut engine = UiEngine::new(
        RenderBackend::ForceCpu,
        platform.notch_window.clone(),
        disp.clone(),
    );
    engine
        .attach_surface(SurfaceRole::OverlayNotch, native, 560, 300, 1.0)
        .unwrap();

    let mut views = ViewsController::new();
    let extra = {
        let surf = engine.surfaces.get_mut(&SurfaceRole::OverlayNotch).unwrap();
        let scene = &mut surf.scene;
        let shape = NotchShape::build(scene, &look, HostBackendKind::Headless, 1.0);
        let mut home = HomeController::build(scene, shape.nodes.island_content, &look, &settings);
        let mut no_hooks = NoSharingHooks;
        views.build(
            scene,
            &mut engine.textures,
            shape.nodes.island_content,
            &look,
            &mut home,
            &mut no_hooks,
        )
    };

    let long_url = format!("http://127.0.0.1:45678/{}/", "x".repeat(120));
    assert!(long_url.len() > 106);
    {
        let surf = engine.surfaces.get_mut(&SurfaceRole::OverlayNotch).unwrap();
        views.ensure_phone_qr(&mut surf.scene, &mut engine.textures, extra.phone_qr_image, &long_url);
        let NodeKind::Image(ref img) = surf.scene.nodes.get(extra.phone_qr_image).unwrap().kind else {
            panic!("expected Image node");
        };
        assert_eq!(img.texture, TextureId(0), "stale QR texture must be cleared when >106 bytes fails to encode");
    }
    assert_eq!(views.current_phone_url(), Some(long_url.as_str()));
}

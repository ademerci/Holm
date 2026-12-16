//! Opaque-box Tier 3 (Pairwise Cross-Feature Combination) E2E test suite (`T3-01`..`T3-24`).
//!
//! Exercises cross-feature interactions across `holm-core`, `holm-gif`, `holm-platform`,
//! `holm-platform-linux`, `holm-platform-windows`, `holm-ui`, and `holm-app` via public APIs,
//! real `holm-app` subprocesses, `HeadlessHostDriver`/`CustomClipboardDriver`, and ephemeral
//! loopback servers (`127.0.0.1:0`).
// Some imports and values are used only by the Linux-only tests in this file.
#![cfg_attr(not(target_os = "linux"), allow(unused_imports, unused_variables))]

use std::collections::HashMap;
use std::fs;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use holm_app::host::headless::HeadlessHostDriver;
use holm_app::host::{HostBackendKind, HostClipboard, HostEvent, HostEventLoop};
use holm_app::program::SingleInstanceLock;
use holm_app::selftest::invariants;
use holm_app::state::{AI_WING_WIDTH, ActiveTool, NotchState, hit_region_rect};
use holm_app::windows::notch::ai_wings::AiSnapshotBundle;
use holm_app::windows::notch::notify_center::{DownloadSummary, NotifyCenterController};
use holm_app::windows::overlays::{StreamViewerAction, StreamViewerWindow};
use holm_app::windows::settings::start_page::StartPageController;
use holm_app::windows::settings::updates_page::UpdatesPageController;
use holm_app::windows::{AppUiDispatcher, WindowRegistry};
use holm_core::account::{
    AccountCallbacks, AccountFile, AccountKeys, AccountService, AccountVault, FirebaseClient,
};
use holm_core::cover_math::CoverMath;
use holm_core::design::Designs;
use holm_core::diag::{Diag, FormerName};
use holm_core::layout::HomeLayout;
use holm_core::notify::Download;
use holm_core::security::SecurityGuards;
use holm_core::settings::AppSettings;
use holm_core::sharing::{
    CancelToken, ChatState, ChatStore, FileTransfer, FriendMessage, FriendsCallbacks,
    FriendsService, InboxEndpoints, NearbyError, NearbyService, PhoneRequest, PhoneShare,
    PhoneShareCallbacks, RelayLink, SecureChannel, SendLater, ShareCode, StreamHost,
    StreamProtocol, TransferTimeouts, from_typed_gif_url, new_guid_n,
};
use holm_core::system::{
    AiUsage, AppVolumeList, AudioSessionInfo, ClaudeLimits, FocumonLink, FocumonPhase,
    FocumonStatus, FolderPack, QuietHours,
};
use holm_core::tools::achievements::AchievementBook;
use holm_core::tools::clipboard::ClipboardHistory;
use holm_core::tools::reminders::ReminderParser;
use holm_core::tools::today::{IdleStatus, Today};
use holm_core::updates::pe_check::{self, VersionTuple};
use holm_core::updates::update_installer::UpdateInstaller;
use holm_core::updates::update_service::UpdateService;
use holm_gif::{GifCache, GifDecoder, GifInspector};
#[cfg(target_os = "linux")]
use holm_platform::SensorPlatform as _;
use holm_platform::{
    AppVolumeEntry, AppVolumePlatform, ClipPrivacy, ForegroundWindow, IdentityPlatform, MediaState,
    NativeWindow, NotificationSnapshot, PlatformServices, ScreenImage, SensorActivity,
    SystemNotification, UnixIdentityPlatform,
};
#[cfg(target_os = "linux")]
use holm_tests::XvfbDisplay;
use holm_tests::{
    ChildProcessGuard, CustomClipboardDriver, DiagLogGuard, EnvVarGuard, IsolatedHolmEnv,
    LoopbackFirebaseServer, LoopbackGuard, LoopbackHttpServer, LoopbackInboxServer,
    LoopbackRelayServer, MockAppVolumePlatform, MockAudioPlatform, MockClipboardPlatform,
    MockForegroundPlatform, MockMediaPlatform, MockScreenPlatform, MockSensorPlatform,
    MockSoundPlatform, PeFixtureBuilder, ReadOnlyGuard, ScriptedResponse, SpringGlobalGuard,
    TempDir, TestSharingSystem, UnixIdentitySeal, ZipFixtureBuilder, build_multi_frame_gif,
    encode_rgba_png_bytes, holm_app_binary, minimal_1x1_gif, pixel_diff_share_premul,
    read_png_rgba, valid_solid_jpeg, workspace_root,
};
use holm_ui::renderer::RenderError;
use holm_ui::{
    ActiveRenderer, Color32, CpuRenderer, GifPlayer, KeyCode, Look, MediaInfo, MediaService,
    Modifiers, RenderBackend, Scene, SurfaceRole, TextNodeData, TextStyle, UiEngine, WgpuRenderer,
};
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};
use sha2::{Digest, Sha256};
use tokio::net::{TcpListener, UdpSocket};

fn make_registry_with_platform(
    platform: PlatformServices,
    settings: AppSettings,
) -> (HostEventLoop, WindowRegistry) {
    let ev_loop = HostEventLoop::new(Box::new(HeadlessHostDriver::new()));
    let dispatcher = Arc::new(AppUiDispatcher::new(
        std::thread::current().id(),
        ev_loop.wake_queue(),
        ev_loop.waker(),
    ));
    let mut reg = WindowRegistry::new(RenderBackend::ForceCpu, platform, dispatcher, settings, 0);
    reg.set_backend_kind(HostBackendKind::Headless);
    (ev_loop, reg)
}

fn reserve_two_udp_ports() -> (u16, u16) {
    let a = std::net::UdpSocket::bind(SocketAddr::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED), 0))
        .expect("bind udp a");
    let b = std::net::UdpSocket::bind(SocketAddr::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED), 0))
        .expect("bind udp b");
    let pa = a.local_addr().unwrap().port();
    let pb = b.local_addr().unwrap().port();
    drop(a);
    drop(b);
    (pa, pb)
}

async fn tcp_channel_pair(key: &[u8; 32]) -> (SecureChannel, SecureChannel) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let (c, s) = tokio::join!(tokio::net::TcpStream::connect(addr), listener.accept());
    let a = SecureChannel::new(c.unwrap(), key, true, Some("123456".into()), true).unwrap();
    let b = SecureChannel::new(s.unwrap().0, key, false, Some("123456".into()), true).unwrap();
    (a, b)
}

fn poll_until(timeout: Duration, mut cond: impl FnMut() -> bool) -> bool {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        if cond() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    cond()
}

// ============================================================================
// T3-01: Settings + Designs + --restart (#4 x #5 x #21)
// ============================================================================

#[test]
fn t3_01_settings_instrument_design_accent_and_restart_lock_handover() {
    let _ro = ReadOnlyGuard::new(false);
    let env = IsolatedHolmEnv::new("t3-01");

    env.write_settings_json(r##"{"Design":"classic","AccentColor":"#0A84FF"}"##);

    #[cfg(target_os = "linux")]
    let xvfb = XvfbDisplay::start();
    #[cfg(target_os = "linux")]
    let has_display = xvfb.is_some();
    #[cfg(not(target_os = "linux"))]
    let has_display = false;

    if has_display {
        #[cfg(target_os = "linux")]
        let display_str = xvfb.as_ref().unwrap().display().to_string();
        #[cfg(not(target_os = "linux"))]
        let display_str = String::new();

        let mut cmd1 = env.command(holm_app_binary());
        cmd1.env("DISPLAY", &display_str).arg("--diag");
        let mut child1 = ChildProcessGuard::spawn(&mut cmd1);

        assert!(
            poll_until(Duration::from_secs(5), || env.lock_path().is_file()),
            "first holm-app --diag did not acquire holm-app.lock"
        );

        env.write_settings_json(r##"{"Design":"instrument","AccentColor":"#FF375F"}"##);

        let mut cmd2 = env.command(holm_app_binary());
        cmd2.env("DISPLAY", &display_str)
            .args(["--restart", "--diag"]);
        let mut child2 = ChildProcessGuard::spawn(&mut cmd2);

        std::thread::sleep(Duration::from_millis(400));
        assert!(
            child2.try_wait().unwrap().is_none(),
            "--restart replacement must wait for first lock holder"
        );
        child1.terminate();

        assert!(
            poll_until(Duration::from_secs(5), || {
                SingleInstanceLock::acquire_in(&env.data_dir, false).is_none()
            }),
            "--restart replacement did not take over holm-app.lock"
        );
        std::thread::sleep(Duration::from_millis(250));
        assert!(
            child2.try_wait().unwrap().is_none(),
            "--restart replacement exited unexpectedly while running instrument design"
        );
        child2.terminate();
    } else {
        let lock1 = SingleInstanceLock::acquire_in(&env.data_dir, false)
            .expect("lock1 must succeed");
        let st_out = TempDir::new("t3-01-out");
        let mut cmd2 = env.command_headless(holm_app_binary());
        cmd2.env("HOLM_SELFTEST", st_out.path())
            .args(["--restart", "--diag"]);
        let mut child2 = ChildProcessGuard::spawn(&mut cmd2);
        std::thread::sleep(Duration::from_millis(400));
        assert!(
            child2.try_wait().unwrap().is_none(),
            "--restart replacement must wait for first lock holder"
        );
        drop(lock1);
        let st2 = child2.wait_with_timeout(Duration::from_secs(60));
        assert!(st2.success(), "--restart classic selftest failed: {st2:?}");
        assert!(st_out.join("closed.png").is_file());
        env.write_settings_json(r##"{"Design":"instrument","AccentColor":"#FF375F"}"##);
    }

    let _eg = EnvVarGuard::with_holm_data(&env.data_dir);
    let loaded = AppSettings::load_in(&env.data_dir);
    assert_eq!(loaded.design, "instrument");
    assert_eq!(loaded.accent_color, "#FF375F");
    let look = Look::from_settings(&loaded);
    assert!(look.instrument);
    assert_eq!(look.accent, Color32(0xFFFF_375F));
    assert!((look.pick(3.0_f64, 5.0) - 3.0).abs() < 1e-6);

    let (mut ev_loop, mut reg) =
        make_registry_with_platform(PlatformServices::none_in(&env.data_dir), loaded);
    reg.open_notch(ev_loop.session_mut()).unwrap();
    let notch = reg.notch.as_ref().unwrap();
    assert!(
        notch
            .tools
            .tool_buttons
            .iter()
            .any(|(k, _, _)| k == "notes")
    );
}

// ============================================================================
// T3-02: Custom JSON Design + Contrast Guard + HOLM_SELFTEST_HUB (#5 x #20 x #22)
// ============================================================================

#[test]
fn t3_02_custom_json_design_contrast_guard_and_selftest_hub() {
    let _ro = ReadOnlyGuard::new(false);
    let env = IsolatedHolmEnv::new("t3-02");
    let st_out = TempDir::new("t3-02-out");

    let designs_dir = env.data_dir.join("designs");
    SecurityGuards::ensure_private_directory(&designs_dir).unwrap();
    let custom_json = r##"{"name":"Custom","base":"paper","font":"spectral","caps":true,"ink":"#1B1B1B","panel":"#FBF8F2"}"##;
    fs::write(designs_dir.join("custom.json"), custom_json).unwrap();
    let settings_json = r##"{"Design":"custom-custom"}"##;
    env.write_settings_json(settings_json);

    let loaded = AppSettings::load_in(&env.data_dir);
    let design = Designs::current_in(&loaded, &designs_dir);
    assert_eq!(design.id, "custom-custom");
    assert_eq!(design.font, "spectral");
    assert!(design.caps);
    assert!(Designs::contrast(design.ink, design.panel) >= 2.5);
    let look = Look::from_design(design);
    assert_eq!(look.font_key(), "spectral");
    assert_eq!(look.heading("General"), "GENERAL");

    let bad = r##"{"name":"BadContrast","base":"paper","ink":"#FBF8F2","panel":"#FBF8F0"}"##;
    assert!(Designs::parse(bad).is_err());

    let mut cmd = env.command_headless(holm_app_binary());
    cmd.env("HOLM_SELFTEST", st_out.path())
        .env("HOLM_SELFTEST_HUB", "design");
    let out = cmd.output().expect("run holm-app selftest hub");
    assert!(
        out.status.success(),
        "HOLM_SELFTEST_HUB=design failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );

    assert_eq!(read_png_rgba(&st_out.join("closed.png")).0, 1120);
    assert_eq!(read_png_rgba(&st_out.join("closed.png")).1, 74);
    let (ow, oh, _) = read_png_rgba(&st_out.join("open.png"));
    assert_eq!(ow, 1120);
    assert!(oh > 74);
    let (hw, hh, h_rgba) = read_png_rgba(&st_out.join("hub.png"));
    assert_eq!((hw, hh), (980, 740));
    assert!(h_rgba.as_chunks::<4>().0.iter().any(|p| p[3] == 255));

    assert_eq!(
        fs::read_to_string(env.settings_path()).unwrap(),
        settings_json
    );
}

// ============================================================================
// T3-03: Media + CoverMath + Album Design + NotchState::Media (#6 x #20 x #21)
// ============================================================================

#[test]
fn t3_03_media_cover_math_album_design_and_notch_state_media() {
    let _ro = ReadOnlyGuard::enabled();
    let _sg = SpringGlobalGuard::new();
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap();

    let mut rgba = vec![0u8; 400 * 400 * 4];
    for px in rgba.as_chunks_mut::<4>().0 {
        px.copy_from_slice(&[240, 96, 48, 255]);
    }
    let cover_png = encode_rgba_png_bytes(400, 400, &rgba);

    let mock_media = Arc::new(MockMediaPlatform::default());
    *mock_media.state.lock().unwrap() = Some(MediaState {
        title: "Track One".to_string(),
        artist: "Artist Alpha".to_string(),
        album: "Album Beta".to_string(),
        app: "Spotify".to_string(),
        app_id: "spotify".to_string(),
        is_playing: true,
        can_play_pause: true,
        can_next: true,
        can_previous: true,
        ..Default::default()
    });
    *mock_media.cover.lock().unwrap() = Some(cover_png);

    let platform = PlatformServices {
        media: Arc::clone(&mock_media) as Arc<dyn holm_platform::MediaPlatform>,
        ..Default::default()
    };

    let settings = AppSettings {
        design: "album".to_string(),
        animations: false,
        ..Default::default()
    };
    let design = Designs::current(&settings);
    assert!(design.wash, "album design must enable cover wash");

    let ev_loop_tmp = HostEventLoop::new(Box::new(HeadlessHostDriver::new()));
    let disp_tmp = Arc::new(AppUiDispatcher::new(
        std::thread::current().id(),
        ev_loop_tmp.wake_queue(),
        ev_loop_tmp.waker(),
    ));
    let svc = MediaService::new(Arc::clone(&mock_media) as _, disp_tmp);
    rt.block_on(async {
        svc.refresh_now().await;
    });
    let shown = svc.shown().expect("MediaService must publish decoded info");
    let bd = shown.backdrop.as_ref().expect("24x24 backdrop");
    assert_eq!(
        (bd.width as usize, bd.height as usize),
        (CoverMath::BACKDROP_SIZE, CoverMath::BACKDROP_SIZE)
    );
    assert!(shown.backdrop_shade > 0.0 && shown.backdrop_shade <= 1.0);
    assert_ne!(shown.accent, Color32::WHITE);

    let (mut ev_loop, mut reg) = {
        let _rt = rt.enter();
        make_registry_with_platform(platform, settings)
    };
    reg.set_runtime_handle(rt.handle().clone());
    {
        let _rt = rt.enter();
        reg.open_notch(ev_loop.session_mut()).unwrap();
    }
    let t0 = ev_loop.now_s();

    mock_media.emit_changed(true);
    assert!(
        poll_until(Duration::from_secs(3), || {
            reg.notch
                .as_ref()
                .and_then(|n| n.media_eq.media.shown())
                .is_some_and(|i| i.backdrop.is_some())
        }),
        "MediaService debounced refresh did not populate shown info + backdrop"
    );

    let mut t = t0;
    for _ in 0..10 {
        t += 0.1;
        ev_loop.drain_wake_queue();
        reg.step_frame_with_session(Some(ev_loop.session_mut()), t);
    }
    reg.apply_notch_state(Some(ev_loop.session_mut()), false, t);

    assert_eq!(reg.state.notch_state, NotchState::Media);
    let notch = reg.notch.as_ref().unwrap();
    assert!((notch.last_resolved.width - 220.0).abs() < 1e-3);
    assert!((notch.last_resolved.height - 32.0).abs() < 1e-3);
    assert!((notch.last_resolved.radius - 16.0).abs() < 1e-3);
    assert!(notch.shape.cover_wash.lock().unwrap().shown_backdrop.is_some());
    let expected_accent = if notch.winter.media_uses_ice() {
        holm_app::windows::notch::winter::icy_accent_color(shown.accent)
    } else {
        shown.accent
    };
    assert_eq!(notch.media_eq.current_accent(&reg.state.look), expected_accent);
}

// ============================================================================
// T3-04: ShareCode + RelayLink + SecureChannel + FileTransfer (#10 x #11)
// ============================================================================

#[test]
fn t3_04_share_code_relay_link_secure_channel_and_file_transfer() {
    let _lg = LoopbackGuard::enabled();
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap();

    rt.block_on(async {
        let relay = LoopbackRelayServer::start().await;
        let relay_str = format!("127.0.0.1:{}", relay.port());

        let cfg = AppSettings {
            relay: Some(relay_str.clone()),
            ..Default::default()
        };
        let cfg_rt: AppSettings =
            serde_json::from_str(&serde_json::to_string(&cfg).unwrap()).unwrap();
        assert_eq!(cfg_rt.relay.as_deref(), Some(relay_str.as_str()));

        let secret = ShareCode::new_secret();
        let formatted = ShareCode::format(&secret).unwrap();
        let (parsed_secret, _) = ShareCode::try_find(Some(&formatted)).unwrap();
        assert_eq!(parsed_secret, secret);
        let key = ShareCode::key(&secret).unwrap();
        let token = ShareCode::relay_token(&secret).unwrap();

        let src_dir = TempDir::new_private("t3-04-src");
        let dst_dir = TempDir::new_private("t3-04-dst");
        let f_empty = src_dir.join("empty.txt");
        let f_bin = src_dir.join("payload.bin");
        let f_con = src_dir.join("CON.txt");
        fs::write(&f_empty, b"").unwrap();
        let bin_data: Vec<u8> = (0..140_000u32).map(|i| (i % 251) as u8).collect();
        fs::write(&f_bin, &bin_data).unwrap();
        fs::write(&f_con, b"reserved-name-content").unwrap();

        let cancel = CancelToken::new();
        let (s1, s2) = tokio::try_join!(
            RelayLink::connect_with_patience(
                "127.0.0.1",
                relay.port(),
                &token,
                Duration::from_secs(2),
                &cancel
            ),
            RelayLink::connect_with_patience(
                "127.0.0.1",
                relay.port(),
                &token,
                Duration::from_secs(2),
                &cancel
            )
        )
        .expect("both sides pair through LoopbackRelayServer");

        assert_eq!(relay.handshakes().len(), 2);
        let expected_token_hex = hex::encode(token);
        assert!(relay.handshakes().iter().all(|(t, _)| t == &expected_token_hex));
        assert_ne!(relay.handshakes()[0].1, relay.handshakes()[1].1);

        let ch_tx = SecureChannel::new(s1, key.as_ref(), true, None, true).unwrap();
        let ch_rx = SecureChannel::new(s2, key.as_ref(), false, None, true).unwrap();

        let dst_path = dst_dir.path().to_path_buf();
        let sys = Arc::new(TestSharingSystem::with_free_bytes(Some(500 * 1024 * 1024)));
        let paths = vec![f_empty, f_bin, f_con];
        let (send_res, recv_res) = tokio::join!(
            FileTransfer::send_async(&ch_tx, "Alice", &paths, None, &cancel, false),
            FileTransfer::receive_with_options(
                &ch_rx,
                Box::new(|_, _| Box::pin(std::future::ready(true))),
                Box::new(move |_| dst_path.clone()),
                None,
                sys,
                TransferTimeouts::default(),
                &cancel,
            )
        );
        assert!(send_res.expect("send ok"), "receiver should send RECEIVED");
        let saved = recv_res.expect("receive ok").expect("accepted");
        assert_eq!(saved.len(), 3);
        assert_eq!(fs::read(dst_dir.join("empty.txt")).unwrap(), b"");
        assert_eq!(
            Sha256::digest(fs::read(dst_dir.join("payload.bin")).unwrap()),
            Sha256::digest(&bin_data)
        );
        assert_eq!(
            fs::read(dst_dir.join("_CON.txt")).unwrap(),
            b"reserved-name-content"
        );
    });
}

// ============================================================================
// T3-05: NearbyService IP Pinning + P-256 ECDH + SAS + ScreenStream (#11 x #18/#19)
// ============================================================================

#[test]
fn t3_05_nearby_ip_pinning_sas_and_screen_stream_viewer() {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap();

    let sys = Arc::new(TestSharingSystem::with_free_bytes(Some(1024 * 1024 * 1024)));
    let received_sas_b: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));
    let incoming_done = Arc::new(tokio::sync::Notify::new());

    rt.block_on(async {
        let (port_a, _port_b, svc_a, svc_b) = {
            let mut attempt = 0u8;
            loop {
                let (port_a, port_b) = reserve_two_udp_ports();
                let sa = Arc::new(NearbyService::new(
                    "Alice",
                    port_a,
                    vec![SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), port_b)],
                    Arc::clone(&sys) as _,
                ));
                let sb = Arc::new(NearbyService::new(
                    "Bob",
                    port_b,
                    vec![SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), port_a)],
                    Arc::clone(&sys) as _,
                ));

                let sas_b_cl = Arc::clone(&received_sas_b);
                let done_cl = Arc::clone(&incoming_done);
                sb.set_incoming(Some(Arc::new(move |ch, _peer_name| {
                    let sas_b = Arc::clone(&sas_b_cl);
                    let done = Arc::clone(&done_cl);
                    Box::pin(async move {
                        *sas_b.lock().unwrap() = ch.verification_code().map(str::to_string);
                        let offer = ch.receive().await.expect("buffered offer");
                        FileTransfer::parse_offer_frame(&offer).expect("valid offer");
                        ch.send(b"offer-ok").await.expect("offer ack");
                        done.notify_one();
                    })
                })));

                match sa.start() {
                    Ok(()) => match sb.start() {
                        Ok(()) => break (port_a, port_b, sa, sb),
                        Err(NearbyError::Io(ref e))
                            if e.kind() == std::io::ErrorKind::AddrInUse && attempt < 4 =>
                        {
                            sa.stop();
                            attempt += 1;
                            continue;
                        }
                        Err(e) => {
                            sa.stop();
                            panic!("svc_b.start failed: {e}");
                        }
                    },
                    Err(NearbyError::Io(ref e))
                        if e.kind() == std::io::ErrorKind::AddrInUse && attempt < 4 =>
                    {
                        attempt += 1;
                        continue;
                    }
                    Err(e) => panic!("svc_a.start failed: {e}"),
                }
            }
        };

        let spoof = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let _ = spoof
            .send_to(
                b"{\"App\":\"WinNotch\",\"V\":1,\"T\":\"hello\",\"Id\":\"bad-id\",\"Name\":\"Mallory\",\"Port\":99999}",
                SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), port_a),
            )
            .await;

        let deadline = Instant::now() + Duration::from_secs(5);
        let mut bob_peer = None;
        while Instant::now() < deadline {
            svc_a.refresh(&CancelToken::new()).await;
            if let Some(p) = svc_a.peers().into_iter().find(|p| p.id == svc_b.id()) {
                bob_peer = Some(p);
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        let bob = bob_peer.expect("Alice must discover Bob on loopback");
        assert!(svc_a.peers().iter().all(|p| p.name != "Mallory"));

        let ch_a = NearbyService::connect(&bob, &CancelToken::new())
            .await
            .expect("P-256 ECDH connect");
        let sas_a = ch_a.verification_code().unwrap().to_string();
        let mut offer_frame = vec![FileTransfer::OFFER];
        offer_frame.extend_from_slice(br#"{"Sender":"Alice","Files":[{"Name":"hello.txt","Size":1}]}"#);
        ch_a.send(&offer_frame).await.expect("send Offer frame");
        assert_eq!(ch_a.receive().await.unwrap(), b"offer-ok");

        tokio::time::timeout(Duration::from_secs(5), incoming_done.notified())
            .await
            .expect("Nearby incoming Offer processed");
        assert_eq!(
            received_sas_b.lock().unwrap().as_deref(),
            Some(sas_a.as_str())
        );

        // ScreenStream runs over a SecureChannel (RelayLink/ShareCode); test full PACED + StreamViewerWindow
        let (s_view, s_host) = tokio::io::duplex(64 * 1024);
        let stream_key = ShareCode::key(&ShareCode::new_secret()).unwrap();
        let ch_view = SecureChannel::new(s_view, stream_key.as_ref(), true, None, true).unwrap();
        let ch_host = SecureChannel::new(s_host, stream_key.as_ref(), false, None, true).unwrap();
        let host_holder: Arc<Mutex<Option<Arc<StreamHost>>>> = Arc::new(Mutex::new(None));
        let host_cl = Arc::clone(&host_holder);
        let stream_ready = Arc::new(tokio::sync::Notify::new());
        let ready_cl = Arc::clone(&stream_ready);
        let ans_task = tokio::spawn(async move {
            let cancel = CancelToken::new();
            let (watch, receipts) = StreamProtocol::answer_async(&ch_host, &cancel)
                .await
                .expect("answer_async");
            assert!(watch && receipts);
            let host = Arc::new(StreamHost::new());
            host.add("alice", "Alice", ch_host, receipts);
            *host_cl.lock().unwrap() = Some(host);
            ready_cl.notify_one();
        });

        let (tx_frames, mut rx_frames) = tokio::sync::mpsc::unbounded_channel::<Vec<u8>>();
        let watch_cancel = CancelToken::new();
        let watch_cancel_cl = watch_cancel.clone();
        let watch_handle = tokio::spawn(async move {
            StreamProtocol::watch_async(
                &ch_view,
                move |jpeg| {
                    let _ = tx_frames.send(jpeg.to_vec());
                },
                Duration::from_secs(5),
                &watch_cancel_cl,
            )
            .await
        });

        tokio::time::timeout(Duration::from_secs(5), stream_ready.notified())
            .await
            .expect("StreamHost attached");
        ans_task.await.unwrap();

        let host = host_holder.lock().unwrap().clone().unwrap();
        let real_jpeg = valid_solid_jpeg(640, 360);

        let ready_deadline = Instant::now() + Duration::from_secs(3);
        while Instant::now() < ready_deadline && (!host.has("alice") || !host.any_ready()) {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert!(
            host.has("alice") && host.any_ready(),
            "StreamHost viewer must finish PACED handshake"
        );
        host.publish(&real_jpeg);
        let received_jpeg = tokio::time::timeout(Duration::from_secs(3), rx_frames.recv())
            .await
            .expect("frame timeout")
            .expect("frame bytes");

        let mut engine = UiEngine::new_headless(RenderBackend::ForceCpu);
        engine
            .attach_surface(
                SurfaceRole::StreamViewer,
                NativeWindow::Headless,
                1100,
                700,
                1.0,
            )
            .unwrap();
        let mut viewer = StreamViewerWindow::build(&mut engine, "Alice", Color32(0xFF0A_84FF), 0.0);
        viewer
            .submit_frame_sync(&received_jpeg, &mut engine, 0.5)
            .unwrap();
        viewer.step(&mut engine, 2.7);
        assert!(viewer.got_frame);
        assert_eq!(viewer.frame_size, Some((640, 360)));
        viewer.on_key_down(KeyCode::Escape);
        let actions = viewer.step(&mut engine, 2.8);
        assert_eq!(actions, vec![StreamViewerAction::Close]);

        host.shutdown().await;
        let ended = tokio::time::timeout(Duration::from_secs(3), watch_handle)
            .await
            .expect("watch ends")
            .unwrap()
            .unwrap();
        assert!(ended, "watch_async should exit cleanly on StreamProtocol::END");

        svc_a.stop();
        svc_b.stop();
    });
}

// ============================================================================
// T3-06: Friends + UnixIdentityPlatform (secret.key) + FriendInvite + Chat (#12 x #16)
// ============================================================================

#[test]
fn t3_06_friends_unix_identity_secret_key_invite_and_chat_replay() {
    let _ro = ReadOnlyGuard::new(false);
    let _lg = LoopbackGuard::enabled();
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap();

    rt.block_on(async {
        let srv = LoopbackInboxServer::start().await;
        let dir_a = TempDir::new_private("t3-06-alice");
        let dir_b = TempDir::new_private("t3-06-bob");

        let seal_a: Arc<dyn holm_core::sharing::IdentitySeal> =
            Arc::new(UnixIdentitySeal::new(dir_a.path()));
        let seal_b: Arc<dyn holm_core::sharing::IdentitySeal> =
            Arc::new(UnixIdentitySeal::new(dir_b.path()));

        let settings_a = Arc::new(Mutex::new(AppSettings {
            friends_server: Some(srv.base_url()),
            friends_relay: false,
            ..Default::default()
        }));
        let settings_b = Arc::new(Mutex::new(AppSettings {
            friends_server: Some(srv.base_url()),
            friends_relay: false,
            ..Default::default()
        }));

        let received_msgs = Arc::new(Mutex::new(Vec::<(String, String)>::new()));
        let recv_cl = Arc::clone(&received_msgs);
        let ep = InboxEndpoints {
            default_server: srv.base_url(),
            relay_server: srv.base_url(),
        };
        let svc_a = FriendsService::new_with_endpoints(
            Arc::clone(&settings_a),
            Arc::clone(&seal_a),
            Some(dir_a.path().to_path_buf()),
            ep.clone(),
            true,
            FriendsCallbacks::default(),
        );
        let svc_b = FriendsService::new_with_endpoints(
            Arc::clone(&settings_b),
            Arc::clone(&seal_b),
            Some(dir_b.path().to_path_buf()),
            ep,
            true,
            FriendsCallbacks {
                on_chat_received: Some(Arc::new(move |_f, id, text, _sent| {
                    recv_cl.lock().unwrap().push((id, text));
                })),
                ..Default::default()
            },
        );

        let id_a = svc_a.ensure_me().unwrap();
        let _id_b = svc_b.ensure_me().unwrap();

        let secret_key_path = dir_a.join("secret.key");
        assert!(secret_key_path.is_file());
        let raw_secret = fs::read(&secret_key_path).unwrap();
        assert_eq!(raw_secret.len(), 32);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(&secret_key_path)
                .unwrap()
                .permissions()
                .mode()
                & 0o777;
            assert_eq!(mode, 0o600);
        }
        let sealed_priv_b64 = settings_a.lock().unwrap().friends_key.clone().unwrap();
        let sealed_priv = STANDARD.decode(&sealed_priv_b64).unwrap();
        assert_eq!(sealed_priv[0], 0x01);
        let unsealed = UnixIdentityPlatform::new(dir_a.path())
            .unprotect(&sealed_priv, FriendsService::KEY_ENTROPY)
            .unwrap();
        assert!(!unsealed.is_empty());

        svc_a.restart();
        svc_b.restart();

        let cancel = CancelToken::new();
        let invite = svc_a.invite_async(false, &cancel).await.expect("create invite");
        assert!(invite.code.starts_with("HOLM-"));
        let (_status, added) = svc_b
            .use_invite_async(&invite.code, Duration::from_secs(5), &cancel)
            .await
            .expect("Bob redeems Alice invite");
        assert_eq!(added.unwrap().key, id_a.public_key);

        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline {
            if !svc_a.friends().is_empty() && !svc_b.friends().is_empty() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(40)).await;
        }
        assert!(!svc_a.friends().is_empty());
        assert!(!svc_b.friends().is_empty());

        let bob_friend = svc_a.friends()[0].clone();
        let msg_id = new_guid_n();
        svc_a
            .send_chat_async(
                &bob_friend,
                &msg_id,
                "Hello over wnf1!",
                Timestamp::now().as_second(),
                None,
                &cancel,
            )
            .await
            .expect("send_chat_async");

        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline {
            if !received_msgs.lock().unwrap().is_empty() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(30)).await;
        }
        assert_eq!(received_msgs.lock().unwrap().len(), 1);
        assert_eq!(received_msgs.lock().unwrap()[0].1, "Hello over wnf1!");

        let chats_path = dir_b.join("chats.json");
        let mut store = ChatStore::open(Some(&chats_path));
        store.add(
            &id_a.public_key,
            FriendMessage {
                id: msg_id,
                mine: false,
                text: "Hello over wnf1!".into(),
                sent: Timestamp::now().as_second(),
                state: ChatState::Received,
                ..Default::default()
            },
            true,
        );
        let reloaded = ChatStore::open(Some(&chats_path));
        assert_eq!(reloaded.with(&id_a.public_key).len(), 1);

        let last_post = srv
            .recorded_requests()
            .into_iter()
            .rev()
            .find(|r| r.method == "POST" && r.body.starts_with(b"wnf1 "))
            .expect("recorded wnf1 post");
        let topic = last_post.path.trim_start_matches('/');
        let body_str = String::from_utf8_lossy(&last_post.body);
        srv.push_event(topic, "replay-id", Timestamp::now().as_second(), &body_str);
        tokio::time::sleep(Duration::from_millis(200)).await;
        assert_eq!(
            received_msgs.lock().unwrap().len(),
            1,
            "replayed wnf1 note must be deduplicated"
        );

        svc_a.stop();
        svc_b.stop();
    });
}

// ============================================================================
// T3-07: Chat + holm-gif Hardened Decoder + GifCache + Achievements (#7 x #12 x #15)
// ============================================================================

#[test]
fn t3_07_chat_gif_hardened_decoder_cache_player_and_achievements() {
    let _ro = ReadOnlyGuard::new(false);
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap();

    let valid_gif = build_multi_frame_gif(4, 4, 2, 10);
    let mut bomb_gif = minimal_1x1_gif(255, 0, 0);
    bomb_gif[6..10].copy_from_slice(&[0xFF, 0xFF, 0xFF, 0xFF]);

    let valid_cl = valid_gif.clone();
    let bomb_cl = bomb_gif.clone();
    let srv = rt.block_on(async move {
        LoopbackHttpServer::start_with_handler(move |req| match req.path.as_str() {
            "/good.gif" => {
                ScriptedResponse::ok(valid_cl.clone()).with_header("Content-Type", "image/gif")
            }
            "/bomb.gif" => {
                ScriptedResponse::ok(bomb_cl.clone()).with_header("Content-Type", "image/gif")
            }
            _ => ScriptedResponse::status(404),
        })
        .await
    });

    let td = TempDir::new_private("t3-07");
    let chat_path = td.join("chats.json");
    let mut store = ChatStore::open(Some(&chat_path));
    let gif_url = format!("{}/good.gif", srv.base_url());
    assert_eq!(
        from_typed_gif_url(Some(&gif_url)).as_deref(),
        None,
        "loopback HTTP GIF URL is untrusted outside GIPHY/Tenor/Klipy allowlist"
    );
    let trusted_url = "https://media.giphy.com/media/abc/giphy.gif";
    assert_eq!(
        from_typed_gif_url(Some(trusted_url)).as_deref(),
        Some(trusted_url)
    );
    store.add(
        "friend-1",
        FriendMessage {
            id: new_guid_n(),
            mine: true,
            text: trusted_url.into(),
            gif: Some(trusted_url.into()),
            state: ChatState::Sent,
            ..Default::default()
        },
        false,
    );

    let mut book = AchievementBook::new(Some(td.join("achievements.json")));
    let _ = book.add(AchievementBook::MESSAGES, 1);
    assert_eq!(book.value(AchievementBook::MESSAGES), 1);

    let (fetched_good, fetched_bomb) = rt.block_on(async {
        holm_core::ensure_rustls_provider();
        let client = reqwest::Client::new();
        let good = client
            .get(&gif_url)
            .send()
            .await
            .unwrap()
            .bytes()
            .await
            .unwrap()
            .to_vec();
        let bomb = client
            .get(format!("{}/bomb.gif", srv.base_url()))
            .send()
            .await
            .unwrap()
            .bytes()
            .await
            .unwrap()
            .to_vec();
        (good, bomb)
    });

    let info = GifInspector::check(&fetched_good).expect("valid GIF inspects");
    assert_eq!((info.width, info.height), (4, 4));
    let decoded = Arc::new(
        GifDecoder::decode(&fetched_good, 240, 120).expect("valid GIF decodes"),
    );

    let cache = GifCache::with_folder(td.join("gifs"));
    let disk_path = cache.file_for(trusted_url);
    fs::create_dir_all(disk_path.parent().unwrap()).unwrap();
    fs::write(&disk_path, &fetched_good).unwrap();
    let cached_anim = rt
        .block_on(cache.load(trusted_url, 240, 120))
        .expect("GifCache::load decodes from disk cache");
    assert_eq!(cached_anim.frames.len(), 2);
    cache.release_decoded();

    let mut tex = holm_ui::TextureStore::new();
    let player = GifPlayer::new(120.0, 90.0, 8.0, Color32::BLACK, Color32::WHITE);
    player.set_animation(Some(Arc::clone(&decoded)), 0);
    player.set_attached(true, 0);
    player.set_visible(true, 0);
    player.set_window_active(true, 0);
    let _ = player.tick(0, &mut tex);
    let _ = player.tick(150, &mut tex);

    player.set_window_active(false, 200);
    assert!(
        !player.tick(350, &mut tex),
        "inactive window must gate playback"
    );

    assert!(GifInspector::check(&fetched_bomb).is_none());
    assert!(GifDecoder::decode(&fetched_bomb, 240, 120).is_none());
    assert!(GifDecoder::decode(&valid_gif[..12], 240, 120).is_none());
}

// ============================================================================
// T3-08: QuietHours + Messengers + NotificationBadges + Inbox Restart (#9 x #17/#18 x #22)
// ============================================================================

#[test]
fn t3_08_quiet_hours_vip_popout_and_inbox_restart_persistence() {
    let _ro = ReadOnlyGuard::new(false);
    let env = IsolatedHolmEnv::new("t3-08");
    let now = Timestamp::now();
    let mut settings = AppSettings {
        quiet_hours: true,
        quiet_from: "22:00".to_string(),
        quiet_until: "07:00".to_string(),
        quiet_vips: vec![format!("{}Alice", QuietHours::PERSON_PREFIX)],
        all_notifications: true,
        ..Default::default()
    };

    let mut nc = NotifyCenterController::new();
    nc.quiet_time_override = Some((23, 30));
    assert!(QuietHours::is_quiet((22, 0), (7, 0), (23, 30)));
    nc.inbox.start_watching(now - SignedDuration::from_secs(10));

    let mut motion = holm_ui::MotionScheduler::new();
    let platform = PlatformServices::default();

    let snap_non_vip = NotificationSnapshot {
        toasts: Some(vec![SystemNotification {
            id: 101,
            app_id: Some("Discord".to_string()),
            app_name: Some("Discord".to_string()),
            lines: vec!["Bob".to_string(), "Late ping".to_string()],
            time: now,
        }]),
        badges: Some(HashMap::from([("discord".to_string(), "1".to_string())])),
        revisions: None,
    };
    nc.apply_notifications_snapshot(&snap_non_vip, &settings, &platform, 1.0, &mut motion);
    assert!(nc.is_message_silenced("Discord", "Discord", "Bob", Some(&settings)));
    assert!(nc.popup_message.is_none());
    // The badge's one message is the notification's: counted once.
    assert_eq!(nc.inbox.unread_count(), 1);

    let snap_vip = NotificationSnapshot {
        toasts: Some(vec![
            snap_non_vip.toasts.as_ref().unwrap()[0].clone(),
            SystemNotification {
                id: 102,
                app_id: Some("Discord".to_string()),
                app_name: Some("Discord".to_string()),
                lines: vec!["Alice".to_string(), "Urgent".to_string()],
                time: now + SignedDuration::from_secs(1),
            },
        ]),
        badges: Some(HashMap::from([("discord".to_string(), "2".to_string())])),
        revisions: None,
    };
    nc.apply_notifications_snapshot(&snap_vip, &settings, &platform, 2.0, &mut motion);
    assert!(nc.popup_message.is_some());
    assert!(nc.is_badge_pop_active(2.0));

    nc.inbox
        .mark_read(Some("discord"), &[], Some(&mut settings.read_toasts));
    settings.save_in(&env.data_dir);
    let raw_json = fs::read_to_string(env.settings_path()).unwrap();
    assert!(!raw_json.contains("Urgent") && !raw_json.contains("Late ping"));

    let reloaded = AppSettings::load_in(&env.data_dir);
    let mut nc2 = NotifyCenterController::new();
    nc2.quiet_time_override = Some((23, 30));
    nc2.inbox.start_watching(now + SignedDuration::from_secs(5));
    let snap_reloaded_toasts = NotificationSnapshot {
        toasts: snap_vip.toasts.clone(),
        badges: None,
        revisions: None,
    };
    nc2.apply_notifications_snapshot(&snap_reloaded_toasts, &reloaded, &platform, 10.0, &mut motion);
    assert_eq!(nc2.inbox.unread_count(), 0);
    assert!(nc2.popup_message.is_none());

    let snap_reused = NotificationSnapshot {
        toasts: Some(vec![SystemNotification {
            id: 102,
            app_id: Some("Discord".to_string()),
            app_name: Some("Discord".to_string()),
            lines: vec!["Alice".to_string(), "Fresh update".to_string()],
            time: now + SignedDuration::from_secs(10),
        }]),
        badges: None,
        revisions: None,
    };
    nc2.apply_notifications_snapshot(&snap_reused, &reloaded, &platform, 12.0, &mut motion);
    assert_eq!(nc2.inbox.unread_count(), 1);
    assert!(nc2.popup_message.is_some());
}

// ============================================================================
// T3-09: ClipboardHistory + ClipboardFormats Privacy + 30s Password Wipe (#7 x #16 x #21)
// ============================================================================

#[test]
fn t3_09_clipboard_history_privacy_formats_and_30s_password_wipe() {
    let _ro = ReadOnlyGuard::enabled();
    let _sg = SpringGlobalGuard::new();

    {
        let (driver, host_clip) = CustomClipboardDriver::new();
        let mut ev_loop = HostEventLoop::new(Box::new(driver));
        let dispatcher = Arc::new(AppUiDispatcher::new(
            std::thread::current().id(),
            ev_loop.wake_queue(),
            ev_loop.waker(),
        ));
        let mock_clip = Arc::new(MockClipboardPlatform::default());
        *mock_clip.owner.lock().unwrap() = Some("keepassxc".to_string());
        let platform = PlatformServices {
            clipboard: mock_clip as _,
            ..Default::default()
        };

        let settings = AppSettings {
            clipboard_history: true,
            clear_passwords: true,
            animations: false,
            ..Default::default()
        };
        let mut reg = WindowRegistry::new(RenderBackend::ForceCpu, platform, dispatcher, settings, 0);
        reg.set_backend_kind(HostBackendKind::Headless);
        reg.open_notch(ev_loop.session_mut()).unwrap();

        let t0 = ev_loop.now_s();
        host_clip.set(Some("normal clipboard entry".to_string()), ClipPrivacy::Keep);
        reg.handle_event(ev_loop.session_mut(), HostEvent::ClipboardReady, t0);
        assert_eq!(reg.notch.as_ref().unwrap().tools.clips.items().len(), 1);

        host_clip.set(Some("hunter2-secret".to_string()), ClipPrivacy::Private);
        reg.handle_event(ev_loop.session_mut(), HostEvent::ClipboardReady, t0 + 1.0);
        let notch = reg.notch.as_ref().unwrap();
        assert_eq!(notch.tools.clips.items().len(), 1);
        assert!(
            !notch
                .tools
                .clips
                .items()
                .iter()
                .any(|e| e.text.as_deref() == Some("hunter2-secret"))
        );
        assert!(notch.notify.clipboard_wipe.armed());
        assert_eq!(ClipboardHistory::MAX, 20);

        reg.step_frame_with_session(Some(ev_loop.session_mut()), t0 + 31.2);
        let notch = reg.notch.as_ref().unwrap();
        assert!(!notch.notify.clipboard_wipe.armed());
        assert_eq!(
            notch.notify.peek.as_ref().map(|p| p.title.as_str()),
            Some("Password cleared from the clipboard")
        );
    }

    {
        let (driver, host_clip) = CustomClipboardDriver::new();
        let mut ev_loop = HostEventLoop::new(Box::new(driver));
        let dispatcher = Arc::new(AppUiDispatcher::new(
            std::thread::current().id(),
            ev_loop.wake_queue(),
            ev_loop.waker(),
        ));
        let mut reg = WindowRegistry::new(
            RenderBackend::ForceCpu,
            PlatformServices::default(),
            dispatcher,
            AppSettings {
                clipboard_history: true,
                clear_passwords: true,
                ..Default::default()
            },
            0,
        );
        reg.set_backend_kind(HostBackendKind::Headless);
        reg.open_notch(ev_loop.session_mut()).unwrap();

        let t0 = ev_loop.now_s();
        host_clip.set(Some("secret".to_string()), ClipPrivacy::Private);
        reg.handle_event(ev_loop.session_mut(), HostEvent::ClipboardReady, t0);
        assert!(reg.notch.as_ref().unwrap().notify.clipboard_wipe.armed());

        host_clip.set(Some("safe text".to_string()), ClipPrivacy::Keep);
        reg.handle_event(ev_loop.session_mut(), HostEvent::ClipboardReady, t0 + 5.0);
        assert!(!reg.notch.as_ref().unwrap().notify.clipboard_wipe.armed());

        reg.step_frame_with_session(Some(ev_loop.session_mut()), t0 + 35.0);
        assert!(reg.notch.as_ref().unwrap().notify.peek.is_none());
    }
}

// ============================================================================
// T3-10: PhoneShare + DiskSpace Guard + SafeFileName + Zone.Identifier (#3 x #8 x #13)
// ============================================================================

#[test]
fn t3_10_phone_share_disk_space_safe_file_name_and_range() {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap();

    rt.block_on(async {
        let recv_dir = TempDir::new_private("t3-10-recv");
        let sys = Arc::new(TestSharingSystem::with_free_bytes(Some(60 * 1024 * 1024)));
        let seen_req: Arc<Mutex<Option<PhoneRequest>>> = Arc::new(Mutex::new(None));
        let seen_cl = Arc::clone(&seen_req);

        let rx_srv = PhoneShare::start_receiving(
            IpAddr::V4(Ipv4Addr::LOCALHOST),
            recv_dir.path().to_path_buf(),
            sys,
            PhoneShareCallbacks {
                ask: Some(Arc::new(move |req| {
                    *seen_cl.lock().unwrap() = Some(req);
                    Box::pin(std::future::ready(true))
                })),
                ..Default::default()
            },
        )
        .await
        .expect("start_receiving");

        holm_core::ensure_rustls_provider();
        let client = reqwest::Client::new();
        let base = rx_srv.url().trim_end_matches('/');

        let ask_res = client
            .post(format!("{base}/ask"))
            .header("X-Session", "sess000000000001")
            .header("X-Name", "..%2F..%2FCON%3Cscript%3E.txt")
            .header("X-Count", "2")
            .header("X-Size", "20000000")
            .send()
            .await
            .unwrap();
        assert_eq!(ask_res.status().as_u16(), 200);
        assert_eq!(
            seen_req.lock().unwrap().as_ref().unwrap().first_name,
            "CON_script_.txt"
        );
        assert_eq!(FileTransfer::safe_file_name(Some("CON.txt")), "_CON.txt");

        let body = b"0123456789ABCDEFGHIJ".to_vec();
        let up_res = client
            .post(format!("{base}/u"))
            .header("X-Session", "sess000000000001")
            .header("X-Name", "..%2F..%2FCON%3Cscript%3E.txt")
            .body(body.clone())
            .send()
            .await
            .unwrap();
        assert_eq!(up_res.status().as_u16(), 200);
        let saved_path = recv_dir.join("CON_script_.txt");
        assert_eq!(fs::read(&saved_path).unwrap(), body);
        #[cfg(windows)]
        {
            let ads = fs::read_to_string(format!("{}:Zone.Identifier", saved_path.display())).unwrap();
            assert!(ads.contains("ZoneId=3"));
        }

        let too_big = vec![0xAAu8; 11 * 1024 * 1024];
        let big_res = client
            .post(format!("{base}/u"))
            .header("X-Session", "sess000000000001")
            .header("X-Name", "huge.bin")
            .body(too_big)
            .send()
            .await;
        // As C# 2.9.2 (IsAllowedFollowUpFile): a risky `.bin` may not follow an approved `.txt`, and
        // that is checked before the space check, so this is 403. 507 is covered in phone_share's tests.
        if let Ok(resp) = big_res {
            assert_eq!(resp.status().as_u16(), 403);
        }
        assert!(!recv_dir.join("huge.bin").exists());
        rx_srv.stop();

        let tx_srv = PhoneShare::start(
            &[saved_path],
            IpAddr::V4(Ipv4Addr::LOCALHOST),
            PhoneShareCallbacks::default(),
        )
        .await
        .expect("start share");
        let range_res = client
            .get(format!("{}f/0", tx_srv.url()))
            .header("Range", "bytes=0-9")
            .send()
            .await
            .unwrap();
        assert_eq!(range_res.status().as_u16(), 206);
        assert_eq!(range_res.bytes().await.unwrap().as_ref(), b"0123456789");
        tx_srv.stop();
    });
}

// ============================================================================
// T3-11: AccountSync + AccountKeys/Vault + AppSettings + Friends Merge (#4 x #12 x #14)
// ============================================================================

#[test]
fn t3_11_account_sync_nfc_vault_settings_and_friends_merge() {
    let _ro = ReadOnlyGuard::new(false);
    let _lg = LoopbackGuard::enabled();
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap();

    rt.block_on(async {
        let fb = LoopbackFirebaseServer::start().await;
        let inbox = LoopbackInboxServer::start().await;

        let dir_a = TempDir::new_private("t3-11-a");
        let dir_b = TempDir::new_private("t3-11-b");

        let keys_nfc = AccountKeys::derive("user@example.com", "pásswörd");
        let keys_nfd = AccountKeys::derive(" User@Example.COM ", "pa\u{0301}sswo\u{0308}rd");
        assert_eq!(keys_nfc.sign_in_secret(), keys_nfd.sign_in_secret());
        // Verify NFD/NFC vault_key equivalence via public wrap/unwrap
        let probe_dk = AccountVault::new_data_key();
        let probe_wrapped = AccountVault::wrap_data_key(&keys_nfc, "uid-probe", &*probe_dk).unwrap();
        assert_eq!(
            &*AccountVault::unwrap_data_key(&keys_nfd, "uid-probe", &probe_wrapped).unwrap(),
            &*probe_dk
        );

        let sa = Arc::new(Mutex::new(AppSettings {
            friends_server: Some(inbox.base_url()),
            friends_relay: false,
            bounce_level: 1.4,
            clock_style: "mono".to_string(),
            clock_color: "#FF375F".to_string(),
            ..Default::default()
        }));
        let aa = Arc::new(Mutex::new(AchievementBook::new(Some(dir_a.join("ach.json")))));
        let _ = aa.lock().unwrap().add(AchievementBook::MESSAGES, 7);
        let seal_a: Arc<dyn holm_core::sharing::IdentitySeal> =
            Arc::new(UnixIdentitySeal::new(dir_a.path()));
        let ep = InboxEndpoints {
            default_server: inbox.base_url(),
            relay_server: inbox.base_url(),
        };
        let fa = FriendsService::new_with_endpoints(
            Arc::clone(&sa),
            Arc::clone(&seal_a),
            Some(dir_a.path().to_path_buf()),
            ep.clone(),
            true,
            FriendsCallbacks::default(),
        );
        fa.ensure_me().unwrap();
        let fb_a = FirebaseClient::with_endpoints_for_tests(
            "test-api-key",
            "test-proj",
            fb.endpoints(),
            true,
        )
        .unwrap();
        let acct_a = AccountService::new(
            Arc::clone(&sa),
            Arc::clone(&aa),
            fa,
            seal_a,
            dir_a.path().to_path_buf(),
            AccountCallbacks::default(),
            Some(fb_a),
        )
        .unwrap();

        acct_a
            .sign_up_async(" User@Example.COM ", "pásswörd")
            .await
            .expect("sign_up_async");
        acct_a.sync_async().await;

        for req in fb.recorded_requests() {
            let body_str = String::from_utf8_lossy(&req.body);
            assert!(
                !body_str.contains("pásswörd"),
                "plaintext password leaked to HTTP"
            );
        }
        let uid = AccountFile::load(&dir_a.join("account.json"))
            .uid
            .expect("signed in uid");
        assert!(fb.doc_keys().iter().any(|k| k == &format!("users/{uid}")));
        let settings_doc = fb
            .doc_keys()
            .into_iter()
            .find(|k| k.ends_with("/sync/settings"))
            .and_then(|k| fb.doc_fields(&k))
            .expect("sync/settings doc");
        let data_blob = settings_doc.get("data").expect("data field").clone();
        assert!(data_blob.starts_with("v1."));

        let sb = Arc::new(Mutex::new(AppSettings {
            friends_server: Some(inbox.base_url()),
            friends_relay: false,
            ..Default::default()
        }));
        let ab = Arc::new(Mutex::new(AchievementBook::new(Some(dir_b.join("ach.json")))));
        let seal_b: Arc<dyn holm_core::sharing::IdentitySeal> =
            Arc::new(UnixIdentitySeal::new(dir_b.path()));
        let fb_svc = FriendsService::new_with_endpoints(
            Arc::clone(&sb),
            Arc::clone(&seal_b),
            Some(dir_b.path().to_path_buf()),
            ep,
            true,
            FriendsCallbacks::default(),
        );
        let fb_b = FirebaseClient::with_endpoints_for_tests(
            "test-api-key",
            "test-proj",
            fb.endpoints(),
            true,
        )
        .unwrap();
        let acct_b = AccountService::new(
            Arc::clone(&sb),
            Arc::clone(&ab),
            fb_svc,
            seal_b,
            dir_b.path().to_path_buf(),
            AccountCallbacks::default(),
            Some(fb_b),
        )
        .unwrap();

        acct_b
            .sign_in_async("user@example.com", "pa\u{0301}sswo\u{0308}rd")
            .await
            .expect("sign_in_async B");
        acct_b.sync_async().await;

        assert_eq!(sb.lock().unwrap().clock_color, "#FF375F");
        assert_eq!(sb.lock().unwrap().clock_style, "mono");
        assert!((sb.lock().unwrap().bounce_level - 1.4).abs() < 1e-6);
        assert_eq!(ab.lock().unwrap().value(AchievementBook::MESSAGES), 7);

        let vault_doc_key = fb
            .doc_keys()
            .into_iter()
            .find(|k| k == &format!("users/{uid}"))
            .unwrap();
        let wrapped = fb
            .doc_fields(&vault_doc_key)
            .unwrap()
            .get("vault")
            .unwrap()
            .clone();
        let dk = AccountVault::unwrap_data_key(&keys_nfc, &uid, &wrapped).unwrap();
        let dec = AccountVault::open_section(&dk, &uid, "settings", &data_blob).unwrap();
        assert!(String::from_utf8(dec).unwrap().contains("#FF375F"));
    });
}

// ============================================================================
// T3-12: NotchState Priority + SpringValue + UpdateHitRegion + Scale (#6 x #19 x #21)
// ============================================================================

#[test]
fn t3_12_notch_state_priority_springs_hit_regions_and_scale() {
    let _ro = ReadOnlyGuard::enabled();
    let _sg = SpringGlobalGuard::new();

    let settings = AppSettings {
        collapsed_scale: 1.25,
        expanded_scale: 0.9,
        bounce: true,
        bounce_level: 1.2,
        animations: true,
        media_controls: true,
        ..Default::default()
    };
    let (mut ev_loop, mut reg) = make_registry_with_platform(PlatformServices::default(), settings);
    reg.open_notch(ev_loop.session_mut()).unwrap();

    let mut t = ev_loop.now_s();
    reg.apply_notch_state(Some(ev_loop.session_mut()), false, t);
    assert_eq!(reg.state.notch_state, NotchState::Idle);
    assert!((reg.notch.as_ref().unwrap().last_resolved.scale - 1.25).abs() < 1e-6);

    reg.notch.as_mut().unwrap().media_eq.info = Some(Arc::new(MediaInfo {
        title: "Song".into(),
        artist: "Artist".into(),
        is_playing: true,
        ..Default::default()
    }));
    t += 0.05;
    reg.apply_notch_state(Some(ev_loop.session_mut()), true, t);
    assert_eq!(reg.state.notch_state, NotchState::Media);

    {
        let notch = reg.notch.as_mut().unwrap();
        notch.notify.active_downloads.push(Download {
            temp_path: std::path::PathBuf::from("archive.zip.part"),
            name: "archive.zip".into(),
            bytes: 1024,
            bytes_per_second: 512.0,
            started: Timestamp::now(),
            deleted_at: None,
            last_bytes: 1024,
            last_sample: Timestamp::now(),
        });
        notch.notify.download_popup = Some(DownloadSummary {
            name: "archive.zip".into(),
            bytes: 1024,
            bytes_per_second: 512.0,
            finished_path: None,
        });
        notch.notify.download_until_s = t + 10.0;
    }
    t += 0.05;
    reg.apply_notch_state(Some(ev_loop.session_mut()), true, t);
    assert_eq!(reg.state.notch_state, NotchState::Download);

    reg.notch.as_mut().unwrap().hovered = true;
    t += 0.05;
    reg.apply_notch_state(Some(ev_loop.session_mut()), true, t);
    assert_eq!(reg.state.notch_state, NotchState::Expanded);
    assert!((reg.notch.as_ref().unwrap().last_resolved.scale - 0.9).abs() < 1e-6);

    for _ in 0..90 {
        t += 1.0 / 60.0;
        reg.step_frame_with_session(Some(ev_loop.session_mut()), t);
    }
    let exp_hit = reg.notch.as_ref().unwrap().shape.last_hit_rects.clone();
    assert!(!exp_hit.is_empty());

    {
        let notch = reg.notch.as_mut().unwrap();
        notch.hovered = false;
        notch.notify.active_downloads.clear();
        notch.notify.download_popup = None;
        notch.notify.download_until_s = 0.0;
        notch.media_eq.info = None;
    }
    t += 0.05;
    reg.apply_notch_state(Some(ev_loop.session_mut()), true, t);
    assert_eq!(reg.state.notch_state, NotchState::Idle);

    for _ in 0..180 {
        t += 1.0 / 60.0;
        reg.step_frame_with_session(Some(ev_loop.session_mut()), t);
        if !reg.notch.as_ref().unwrap().motion.motion_running {
            break;
        }
    }
    let notch = reg.notch.as_ref().unwrap();
    assert!(!notch.motion.motion_running, "motion must stop once settled");
    let expected_rect = hit_region_rect(
        notch.shape.window_width,
        notch.last_resolved.width,
        notch.last_resolved.height,
        notch.last_resolved.scale,
        notch.shape.render_scale,
    );
    assert_eq!(notch.shape.last_hit_rects[0], expected_rect);
    assert!(notch.shape.last_hit_rects[0].height < exp_hit[0].height);
}

// ============================================================================
// T3-13: HomeLayout + StartPage + NotchWindow.Home + VerityLane (#7 x #20 x #21)
// ============================================================================

#[test]
fn t3_13_home_layout_start_page_notch_home_and_verity_lane() {
    let _ro = ReadOnlyGuard::enabled();
    let _sg = SpringGlobalGuard::new();

    let settings = AppSettings {
        show_verity: true,
        media_controls: true,
        animations: true,
        ..Default::default()
    };
    let (mut ev_loop, mut reg) = make_registry_with_platform(PlatformServices::default(), settings);
    reg.open_notch(ev_loop.session_mut()).unwrap();
    reg.open_settings(ev_loop.session_mut(), Some("start")).unwrap();

    let updated_layout = HomeLayout::read(&reg.state.settings)
        .move_section(HomeLayout::STATUS, 0)
        .hide(HomeLayout::TODAY, true)
        .swap(HomeLayout::MAIN, true)
        .hide_tool(HomeLayout::CALCULATOR, true);
    updated_layout.write(&mut reg.state.settings);

    if let Some(scene) = reg.engine.scene_mut(SurfaceRole::HubWindow) {
        let root = scene.root;
        let theme = holm_ui::HubTheme::from_look(reg.state.look.clone());
        let _sp = StartPageController::build(scene, root, &theme, &reg.state.settings);
    }

    let mut t = ev_loop.now_s();
    {
        let notch = reg.notch.as_mut().unwrap();
        let surf = reg
            .engine
            .surfaces
            .get_mut(&SurfaceRole::OverlayNotch)
            .unwrap();
        notch.tools.rebuild_toolbar(
            &mut surf.scene,
            &reg.state.look,
            &reg.state.settings,
            &updated_layout,
            false,
        );
        notch.home.apply_home_layout(
            &mut surf.scene,
            &reg.state.settings,
            ActiveTool::None,
            &reg.state.look,
            notch.media_eq.media_panel,
            notch.media_eq.player_texts,
            notch.media_eq.big_art_box,
        );
        notch.hovered = true;
    }
    reg.apply_notch_state(Some(ev_loop.session_mut()), false, t);
    for _ in 0..90 {
        t += 1.0 / 60.0;
        reg.step_frame_with_session(Some(ev_loop.session_mut()), t);
        if !reg.notch.as_ref().unwrap().motion.motion_running {
            break;
        }
    }

    {
        let notch = reg.notch.as_ref().unwrap();
        let scene = reg.engine.scene(SurfaceRole::OverlayNotch).unwrap();
        let exp_children = &scene.nodes.get(notch.home.expanded_panel).unwrap().children;
        let status_idx = exp_children
            .iter()
            .position(|&id| id == notch.home.status_section)
            .unwrap();
        let main_idx = exp_children
            .iter()
            .position(|&id| id == notch.home.main_section)
            .unwrap();
        assert!(status_idx < main_idx, "Status must precede Main");
        assert!(!scene.nodes.get(notch.home.today_section).unwrap().visible);
        assert!(
            !notch
                .tools
                .tool_buttons
                .iter()
                .any(|(k, _, _)| k == "calculator")
        );

        let clk_children = &scene.nodes.get(notch.home.clock_header).unwrap().children;
        let w_idx = clk_children
            .iter()
            .position(|&col_id| {
                col_id == notch.home.weather_box
                    || scene
                        .nodes
                        .get(col_id)
                        .is_some_and(|n| n.children.contains(&notch.home.weather_box))
            })
            .unwrap();
        let c_idx = clk_children
            .iter()
            .position(|&id| id == notch.home.clock_stack)
            .unwrap();
        assert!(
            w_idx < c_idx,
            "Main swapped: weather_box must precede clock_stack"
        );
    }

    invariants::check_verity_placement(&mut reg, ev_loop.session_mut(), t + 0.1, |_, _| Ok(()))
        .expect("check_verity_placement must pass");

    {
        let notch = reg.notch.as_mut().unwrap();
        let surf = reg
            .engine
            .surfaces
            .get_mut(&SurfaceRole::OverlayNotch)
            .unwrap();
        notch.media_eq.apply_media_info(
            &mut surf.scene,
            &mut reg.engine.textures,
            &reg.state.look,
            &reg.state.settings,
            Some(Arc::new(MediaInfo {
                title: "Track".into(),
                artist: "Artist".into(),
                is_playing: true,
                can_play_pause: true,
                can_next: true,
                can_previous: true,
                ..Default::default()
            })),
            false,
        );
    }
    reg.apply_notch_state(Some(ev_loop.session_mut()), false, t + 0.2);
    assert!(reg.notch.as_ref().unwrap().verity.lane_in_media);
}

// ============================================================================
// T3-14: GPU (wgpu) vs CPU (tiny-skia) Renderer + HOLM_SELFTEST + compare.py (#19 x #22)
// ============================================================================

#[test]
fn t3_14_gpu_vs_cpu_renderer_selftest_and_compare_py() {
    WgpuRenderer::validate_wgsl_shaders().expect("all 4 WGSL shaders must validate");

    let mut scene = Scene::new();
    let root = scene.root;
    let bar = scene.add_node(
        root,
        taffy::Style {
            size: taffy::Size {
                width: taffy::prelude::length(220.0),
                height: taffy::prelude::length(32.0),
            },
            ..Default::default()
        },
        holm_ui::NodeKind::Container {
            bg: Some(holm_ui::display_list::Brush::Solid(Color32(0xFF14_161A))),
            border: None,
            radii: [16.0; 4],
            shadow: None,
        },
    );
    scene.add_node(
        bar,
        taffy::Style::default(),
        holm_ui::NodeKind::Text(Box::new(TextNodeData::new(
            "Holm Parity",
            TextStyle {
                font_family: "inter".into(),
                font_size: 12.0,
                color: Color32::WHITE,
                ..TextStyle::default()
            },
        ))),
    );
    let mut text = holm_ui::TextEngine::new(false);
    scene.layout(560.0, 220.0, &mut text);
    let textures = holm_ui::TextureStore::new();
    let list = scene.paint(&mut text);

    let mut cpu = CpuRenderer::new(NativeWindow::Headless, 560, 220, 2.0);
    cpu.render_to_pixmap(&list, &text.atlas, &textures);
    let cpu_png =
        CpuRenderer::render_offscreen_png(&list, &text.atlas, &textures, 560, 220, 2.0).unwrap();
    assert!(!cpu_png.is_empty());

    match WgpuRenderer::new_offscreen(560, 220, 2.0) {
        Ok(mut gpu) => {
            let (gw, gh, gpu_rgba) = gpu
                .render_offscreen_to_rgba(&list, &text.atlas, &textures)
                .expect("gpu offscreen readback");
            assert_eq!((gw, gh), (1120, 440));
            let share = pixel_diff_share_premul(cpu.pixmap().data(), &gpu_rgba, 24);
            assert!(
                share <= 0.01,
                "GPU vs CPU pixel diff share too high: {share:.4}"
            );
        }
        Err(RenderError::NoHardwareAdapter) => {
            let active = ActiveRenderer::new_for_window(
                RenderBackend::AutoGpuWithCpuFallback,
                NativeWindow::Headless,
                560,
                220,
                2.0,
            )
            .expect("CPU fallback must succeed");
            assert!(!active.is_gpu());
        }
        Err(e) => panic!("unexpected WgpuRenderer::new_offscreen error: {e}"),
    }

    let env_cpu = IsolatedHolmEnv::new("t3-14-cpu");
    let env_gpu = IsolatedHolmEnv::new("t3-14-gpu");
    let pair_dir = TempDir::new("t3-14-pair");
    let st_cpu = pair_dir.join("selftest-CPU");
    let st_gpu = pair_dir.join("selftest-GPU");
    let cmp_out = pair_dir.join("cmp-out");

    let out_cpu = env_cpu
        .command_headless(holm_app_binary())
        .env("HOLM_SELFTEST", &st_cpu)
        .env("HOLM_CPU", "1")
        .output()
        .expect("run CPU selftest");
    assert!(out_cpu.status.success());

    let out_gpu = env_gpu
        .command_headless(holm_app_binary())
        .env("HOLM_SELFTEST", &st_gpu)
        .env("HOLM_GPU", "1")
        .output()
        .expect("run GPU selftest");
    assert!(out_gpu.status.success());

    assert_eq!(read_png_rgba(&st_cpu.join("closed.png")).0, 1120);
    assert_eq!(read_png_rgba(&st_cpu.join("closed.png")).1, 74);
    assert_eq!(read_png_rgba(&st_gpu.join("closed.png")).0, 1120);
    assert_eq!(read_png_rgba(&st_gpu.join("closed.png")).1, 74);

    #[cfg(target_os = "linux")]
    {
        let pycache = workspace_root().join("tools/selftest/__pycache__");
        let before = fs::metadata(&pycache).and_then(|m| m.modified()).ok();
        let cmp = std::process::Command::new("python3")
            .current_dir(workspace_root())
            .env("PYTHONDONTWRITEBYTECODE", "1")
            .args(["-B", "tools/selftest/compare.py"])
            .arg(pair_dir.path())
            .arg(&cmp_out)
            .output()
            .expect("run compare.py");
        assert!(
            cmp.status.success(),
            "compare.py failed: {}",
            String::from_utf8_lossy(&cmp.stdout)
        );
        assert_eq!(fs::metadata(&pycache).and_then(|m| m.modified()).ok(), before);
    }
}

// ============================================================================
// T3-15: SingleInstanceLock + --diag + FormerName Migration + 0700/0600 (#3 x #21)
// ============================================================================

#[test]
fn t3_15_single_instance_lock_diag_migration_and_permissions() {
    let _ro = ReadOnlyGuard::new(false);
    let env = IsolatedHolmEnv::new("t3-15");
    let legacy_dir = env.config_dir.join("WinNotch");
    let holm_dir = env.config_dir.join("Holm");
    fs::create_dir_all(&legacy_dir).unwrap();
    fs::write(
        legacy_dir.join("settings.json"),
        r#"{"Bounce":false,"Design":"paper"}"#,
    )
    .unwrap();
    assert!(!holm_dir.exists());

    #[cfg(target_os = "linux")]
    let xvfb = XvfbDisplay::start();
    #[cfg(target_os = "linux")]
    let has_display = xvfb.is_some();
    #[cfg(not(target_os = "linux"))]
    let has_display = false;

    if has_display {
        #[cfg(target_os = "linux")]
        let display_str = xvfb.as_ref().unwrap().display().to_string();
        #[cfg(not(target_os = "linux"))]
        let display_str = String::new();

        let mut cmd1 = env.command(holm_app_binary());
        cmd1.env_remove("HOLM_DATA")
            .env("DISPLAY", &display_str)
            .arg("--diag");
        let mut child1 = ChildProcessGuard::spawn(&mut cmd1);

        assert!(
            poll_until(Duration::from_secs(5), || holm_dir.join("holm-app.lock").is_file()),
            "holm-app did not migrate/boot into config_dir/Holm"
        );

        let mut cmd2 = env.command(holm_app_binary());
        cmd2.env_remove("HOLM_DATA")
            .env("DISPLAY", &display_str)
            .arg("--diag");
        let mut child2 = ChildProcessGuard::spawn(&mut cmd2);
        let s2 = child2.wait_with_timeout(Duration::from_secs(5));
        assert!(s2.success());
        assert!(
            child1.try_wait().unwrap().is_none(),
            "first instance must stay alive"
        );
        child1.terminate();
    } else {
        let _eg = EnvVarGuard::with_holm_data(&holm_dir);
        let _dg = DiagLogGuard::new(true);
        FormerName::migrate_dirs(&legacy_dir, &holm_dir).unwrap();
        let _lock = SingleInstanceLock::acquire_in(&holm_dir, false)
            .expect("initial lock must succeed");
        assert!(SingleInstanceLock::acquire_in(&holm_dir, false).is_none());
        Diag::log("boot test");
    }

    assert!(holm_dir.join("settings.json").is_file());
    let migrated = AppSettings::load_in(&holm_dir);
    assert!(!migrated.bounce);
    assert_eq!(migrated.design, "paper");
    assert!(!fs::read_to_string(holm_dir.join("diag.log")).unwrap().is_empty());

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            fs::metadata(&holm_dir).unwrap().permissions().mode() & 0o777,
            0o700
        );
        assert_eq!(
            fs::metadata(holm_dir.join("holm-app.lock"))
                .unwrap()
                .permissions()
                .mode()
                & 0o777,
            0o600
        );
        assert_eq!(
            fs::metadata(holm_dir.join("diag.log"))
                .unwrap()
                .permissions()
                .mode()
                & 0o777,
            0o600
        );
    }
}

// ============================================================================
// T3-16: FocumonLink + NotchState::Focumon + Browser Auto-Hide (#8 x #21)
// ============================================================================

#[test]
fn t3_16_focumon_link_notch_state_and_browser_auto_hide() {
    let _ro = ReadOnlyGuard::enabled();
    let _sg = SpringGlobalGuard::new();
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap();

    let (link, received) = rt.block_on(async {
        let link = FocumonLink::try_start(0).expect("FocumonLink try_start(0)");
        let received = Arc::new(Mutex::new(None::<FocumonStatus>));
        let rec_cl = Arc::clone(&received);
        link.on_updated(move |status| {
            *rec_cl.lock().unwrap() = Some(status);
        });

        let client = reqwest::Client::new();
        let res = client
            .post(format!("http://127.0.0.1:{}/focumon", link.port()))
            .header("Origin", "chrome-extension://abcdefghijklmnop")
            .header("X-Holm-Focumon", "1")
            .body(r#"{"v":1,"phase":"focus","down":true,"seconds":1500,"monster":"Pikachu"}"#)
            .send()
            .await
            .unwrap();
        assert_eq!(res.status().as_u16(), 204);
        (link, received)
    });

    let status = received
        .lock()
        .unwrap()
        .clone()
        .expect("FocumonStatus parsed");
    assert_eq!(status.phase, FocumonPhase::Focus);
    assert_eq!(status.monster, "Pikachu");

    let mock_fg = Arc::new(MockForegroundPlatform::default());
    let platform = PlatformServices {
        foreground: Arc::clone(&mock_fg) as _,
        ..Default::default()
    };

    let settings = AppSettings {
        focumon: true,
        hide_over_browsers: true,
        animations: false,
        ..Default::default()
    };
    let (mut ev_loop, mut reg) = make_registry_with_platform(platform, settings);
    reg.open_notch(ev_loop.session_mut()).unwrap();
    let t = ev_loop.now_s();

    reg.notch.as_mut().unwrap().home.focumon = Some(status.clone());
    reg.apply_notch_state(Some(ev_loop.session_mut()), false, t);
    assert_eq!(reg.state.notch_state, NotchState::Focumon);
    assert!((reg.notch.as_ref().unwrap().last_resolved.width - 190.0).abs() < 1e-3);
    assert!((reg.notch.as_ref().unwrap().last_resolved.height - 30.0).abs() < 1e-3);

    *mock_fg.window.lock().unwrap() = ForegroundWindow {
        process_name: "chrome".into(),
        maximized: true,
        fullscreen: false,
    };
    reg.notch
        .as_mut()
        .unwrap()
        .refresh_platform_once(&reg.state.settings, &reg.platform);
    reg.apply_notch_state(Some(ev_loop.session_mut()), false, t + 0.5);
    assert_eq!(reg.state.notch_state, NotchState::Idle);
    assert!(reg.state.mini);
    assert!((reg.notch.as_ref().unwrap().last_resolved.width - 96.0).abs() < 1e-3);
    assert!((reg.notch.as_ref().unwrap().last_resolved.height - 6.0).abs() < 1e-3);
    assert!((reg.notch.as_ref().unwrap().last_resolved.ear - 0.0).abs() < 1e-3);

    assert!(status.is_stale(status.received + SignedDuration::from_secs(151)));
    *mock_fg.window.lock().unwrap() = ForegroundWindow::default();
    {
        let notch = reg.notch.as_mut().unwrap();
        notch.home.focumon = None;
        notch.refresh_platform_once(&reg.state.settings, &reg.platform);
    }
    reg.apply_notch_state(Some(ev_loop.session_mut()), false, t + 1.0);
    assert!(!reg.state.mini);
    assert!((reg.notch.as_ref().unwrap().last_resolved.width - 150.0).abs() < 1e-3);
    drop(link);
}

// ============================================================================
// T3-17: Reminders (EN/DE Parser) + Today + SoundPlatform Alarm (#7 x #17/#18 x #21)
// ============================================================================

#[test]
fn t3_17_reminders_en_de_parser_today_and_sound_alarm() {
    let _ro = ReadOnlyGuard::enabled();
    let _sg = SpringGlobalGuard::new();

    let mock_sound = Arc::new(MockSoundPlatform::default());
    let platform = PlatformServices {
        sound: Arc::clone(&mock_sound) as _,
        ..Default::default()
    };

    let settings = AppSettings {
        reminders: true,
        animations: false,
        ..Default::default()
    };
    let (mut ev_loop, mut reg) = make_registry_with_platform(platform, settings);
    reg.open_notch(ev_loop.session_mut()).unwrap();
    let t = ev_loop.now_s();

    let now_utc = Timestamp::now();
    let en = ReminderParser::try_parse(Some("in 1 min stretch"), now_utc, &TimeZone::UTC)
        .expect("EN reminder");
    let de = ReminderParser::try_parse(Some("in 1 sec Tee prüfen"), now_utc, &TimeZone::UTC)
        .expect("DE reminder");
    assert_eq!(en.text, "Stretch");
    assert_eq!(de.text, "Tee prüfen");
    assert_eq!(Today::pick(Some(en.due), now_utc, 0), IdleStatus::Reminder);

    {
        let notch = reg.notch.as_mut().unwrap();
        {
            let surf = reg
                .engine
                .surfaces
                .get_mut(&SurfaceRole::OverlayNotch)
                .unwrap();
            notch.tools.add_reminder(
                &mut surf.scene,
                &mut reg.state.settings,
                &reg.state.look,
                "in 1 min stretch",
                now_utc,
            );
            for i in 0..8 {
                notch.tools.add_reminder(
                    &mut surf.scene,
                    &mut reg.state.settings,
                    &reg.state.look,
                    &format!("in {} min task {i}", i + 5),
                    now_utc,
                );
            }
        }
        notch.hovered = true;
        notch.expanded_request = true;
    }
    reg.apply_notch_state(Some(ev_loop.session_mut()), false, t);
    reg.step_frame_with_session(Some(ev_loop.session_mut()), t + 0.02);
    invariants::check_reminder_list_scrolls(&mut reg, ev_loop.session_mut(), t + 0.05)
        .expect("check_reminder_list_scrolls must pass");

    {
        let notch = reg.notch.as_mut().unwrap();
        notch
            .tools
            .reminders
            .add("Tee prüfen", now_utc - SignedDuration::from_secs(1));
        assert_eq!(notch.tools.reminders.take_due(now_utc).len(), 1);
        notch.notify.countdown = Some(
            holm_core::tools::countdown::Countdown::new(
                SignedDuration::from_millis(10),
                now_utc - SignedDuration::from_secs(1),
            )
            .unwrap(),
        );
        let _ = notch.on_timer_tick(&reg.platform, false, &mut reg.engine.motion, t + 1.0);
        notch.expanded_request = false;
        notch.hovered = false;
        notch.tools.show_tool(
            &mut reg.engine,
            &mut reg.state,
            &mut notch.motion,
            &reg.platform,
            &mut *reg.sharing,
            &notch.ai_wings,
            &mut Some(ev_loop.session_mut()),
            ActiveTool::None,
            now_utc,
            t,
        );
    }
    reg.step_frame_with_session(Some(ev_loop.session_mut()), t + 0.6);
    assert!(
        mock_sound.alarm_calls.load(Ordering::Relaxed) >= 1,
        "due reminder must trigger SoundPlatform::play_alarm"
    );
}

// ============================================================================
// T3-18: AudioPlatform + LevelEnvelope Equalizer + AppVolumeList Mixer (#6 x #8 x #17/#18)
// ============================================================================

#[test]
fn t3_18_audio_level_envelope_and_app_volume_mixer() {
    let _ro = ReadOnlyGuard::enabled();
    let _sg = SpringGlobalGuard::new();

    let mock_audio = Arc::new(MockAudioPlatform::default());
    *mock_audio.meter.lock().unwrap() = 0.85;
    let mock_app_vol = Arc::new(MockAppVolumePlatform::default());
    *mock_app_vol.entries.lock().unwrap() = vec![
        AppVolumeEntry {
            key: "ff-1".into(),
            name: "Firefox".into(),
            volume: 0.7,
            muted: false,
            playing: true,
        },
        AppVolumeEntry {
            key: "sp-1".into(),
            name: "Spotify".into(),
            volume: 0.8,
            muted: false,
            playing: true,
        },
    ];

    let grouped = AppVolumeList::build(
        &[
            AudioSessionInfo {
                process_id: 1001,
                name: "Firefox".into(),
                exe_path: String::new(),
                state: AudioSessionInfo::ACTIVE,
                volume: 0.7,
                muted: false,
                is_system_sounds: false,
            },
            AudioSessionInfo {
                process_id: 1001,
                name: "Firefox".into(),
                exe_path: String::new(),
                state: AudioSessionInfo::ACTIVE,
                volume: 0.9,
                muted: false,
                is_system_sounds: false,
            },
            AudioSessionInfo {
                process_id: 2002,
                name: "Spotify".into(),
                exe_path: String::new(),
                state: AudioSessionInfo::ACTIVE,
                volume: 0.8,
                muted: false,
                is_system_sounds: false,
            },
            AudioSessionInfo {
                process_id: 3003,
                name: "event".into(),
                exe_path: String::new(),
                state: AudioSessionInfo::ACTIVE,
                volume: 1.0,
                muted: false,
                is_system_sounds: true,
            },
        ],
        9999,
    );
    assert_eq!(grouped.len(), 2);
    assert!(
        grouped
            .iter()
            .any(|g| g.name == "Firefox" && g.sessions.len() == 2)
    );
    assert!(!grouped.iter().any(|g| g.name == "event"));
    assert_eq!(mock_app_vol.read().len(), 2);

    let platform = PlatformServices {
        audio: Arc::clone(&mock_audio) as _,
        app_volumes: Arc::clone(&mock_app_vol) as _,
        ..Default::default()
    };

    let (mut ev_loop, mut reg) = make_registry_with_platform(
        platform,
        AppSettings {
            media_controls: true,
            animations: true,
            reactive_equalizer: true,
            ..Default::default()
        },
    );
    reg.open_notch(ev_loop.session_mut()).unwrap();
    let mut t = ev_loop.now_s();

    {
        let notch = reg.notch.as_mut().unwrap();
        notch.hovered = true;
        notch.expanded_request = true;
        notch.tools.show_tool(
            &mut reg.engine,
            &mut reg.state,
            &mut notch.motion,
            &reg.platform,
            &mut *reg.sharing,
            &notch.ai_wings,
            &mut Some(ev_loop.session_mut()),
            ActiveTool::Mixer,
            Timestamp::now(),
            t,
        );
        assert!(!notch.tools.mixer_rows.is_empty());
    }
    reg.apply_notch_state(Some(ev_loop.session_mut()), false, t);
    for _ in 0..90 {
        t += 1.0 / 60.0;
        reg.step_frame_with_session(Some(ev_loop.session_mut()), t);
        if !reg.notch.as_ref().unwrap().motion.motion_running {
            break;
        }
    }

    let click_pt = {
        let notch = reg.notch.as_ref().unwrap();
        let scene = reg.engine.scene(SurfaceRole::OverlayNotch).unwrap();
        let rows = &scene.nodes.get(notch.tools.mixer_list).unwrap().children;
        let last_row = *rows.last().expect("mixer rows rendered");
        let mute_node = *scene.nodes.get(last_row).unwrap().children.last().unwrap();
        let b = scene.nodes.get(mute_node).unwrap().window_rect;
        (f64::from(b.x + b.width * 0.5), f64::from(b.y + b.height * 0.5))
    };
    reg.handle_event(
        ev_loop.session_mut(),
        HostEvent::PointerDown {
            role: SurfaceRole::OverlayNotch,
            x: click_pt.0,
            y: click_pt.1,
            button: holm_ui::PointerButton::Left,
            click_count: 1,
        },
        t + 0.06,
    );
    reg.handle_event(
        ev_loop.session_mut(),
        HostEvent::PointerUp {
            role: SurfaceRole::OverlayNotch,
            x: click_pt.0,
            y: click_pt.1,
            button: holm_ui::PointerButton::Left,
        },
        t + 0.07,
    );
    reg.step_frame_with_session(Some(ev_loop.session_mut()), t + 0.08);
    assert!(
        !mock_app_vol.mute_calls.lock().unwrap().is_empty(),
        "clicking mixer mute button must invoke AppVolumePlatform::set_mute"
    );

    {
        let notch = reg.notch.as_mut().unwrap();
        notch.hovered = false;
        notch.expanded_request = false;
        notch.tools.show_tool(
            &mut reg.engine,
            &mut reg.state,
            &mut notch.motion,
            &reg.platform,
            &mut *reg.sharing,
            &notch.ai_wings,
            &mut Some(ev_loop.session_mut()),
            ActiveTool::None,
            Timestamp::now(),
            t + 0.1,
        );
        let surf = reg
            .engine
            .surfaces
            .get_mut(&SurfaceRole::OverlayNotch)
            .unwrap();
        notch.media_eq.apply_media_info(
            &mut surf.scene,
            &mut reg.engine.textures,
            &reg.state.look,
            &reg.state.settings,
            Some(Arc::new(MediaInfo {
                title: "Beat".into(),
                artist: "DJ".into(),
                is_playing: true,
                ..Default::default()
            })),
            false,
        );
    }
    t += 0.2;
    reg.apply_notch_state(Some(ev_loop.session_mut()), false, t);
    for _ in 0..120 {
        t += 1.0 / 60.0;
        reg.step_frame_with_session(Some(ev_loop.session_mut()), t);
        if !reg.notch.as_ref().unwrap().motion.motion_running {
            break;
        }
    }
    reg.apply_notch_state(Some(ev_loop.session_mut()), false, t);
    assert_eq!(reg.state.notch_state, NotchState::Media);
    assert!(
        reg.notch.as_ref().unwrap().media_eq.eq_running,
        "equalizer must be active after spring settles in Media state"
    );
    for _ in 0..15 {
        t += 0.045;
        reg.step_frame_with_session(Some(ev_loop.session_mut()), t);
    }
    let peak = reg.notch.as_ref().unwrap().media_eq.eq_shown[0];
    assert!(
        peak > 0.75,
        "equalizer bar should rise near 0.883 with 0.85 meter (got {peak})"
    );

    *mock_audio.meter.lock().unwrap() = 0.0;
    for _ in 0..20 {
        t += 0.045;
        reg.step_frame_with_session(Some(ev_loop.session_mut()), t);
    }
    let settled = reg.notch.as_ref().unwrap().media_eq.eq_shown[0];
    assert!(
        settled < peak && settled < 0.30,
        "equalizer bar should decay toward BAR_FLOOR=0.22 (peak={peak}, settled={settled})"
    );
}

// ============================================================================
// T3-19: ScreenGrabber + ColorPickerWindow + Clipboard Copy (#7 x #17/#18 x #21)
// ============================================================================

#[test]
fn t3_19_screen_grabber_color_picker_and_clipboard_copy() {
    let _ro = ReadOnlyGuard::enabled();
    let _sg = SpringGlobalGuard::new();

    let (w, h) = (1920i32, 1080i32);
    let mut bgra = vec![0x20u8; (w * h * 4) as usize];
    let set_px = |buf: &mut [u8], x: i32, y: i32, r: u8, g: u8, b: u8| {
        let idx = ((y * w + x) * 4) as usize;
        buf[idx] = b;
        buf[idx + 1] = g;
        buf[idx + 2] = r;
        buf[idx + 3] = 255;
    };
    set_px(&mut bgra, 960, 540, 0x11, 0x22, 0x33);
    set_px(&mut bgra, 961, 540, 0xAA, 0xBB, 0xCC);

    let mock_screen = Arc::new(MockScreenPlatform::default());
    *mock_screen.shot.lock().unwrap() = Some(ScreenImage {
        width: w,
        height: h,
        bgra,
    });
    let platform = PlatformServices {
        screen: mock_screen as _,
        ..Default::default()
    };

    let (driver, host_clip) = CustomClipboardDriver::new();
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
        AppSettings::default(),
        0,
    );
    reg.set_backend_kind(HostBackendKind::Headless);
    reg.open_notch(ev_loop.session_mut()).unwrap();

    let t = ev_loop.now_s();
    reg.trigger_color_picker(ev_loop.session_mut(), false).unwrap();
    assert!(reg.color_picker.is_some());
    {
        let cp = reg.color_picker.as_ref().unwrap();
        assert_eq!((cp.x, cp.y), (960, 540));
        assert_eq!(cp.current_pixel(), (0x11, 0x22, 0x33));
    }

    reg.handle_event(
        ev_loop.session_mut(),
        HostEvent::KeyDown {
            role: SurfaceRole::ColorPickerOverlay,
            key: KeyCode::Right,
            modifiers: Modifiers::default(),
        },
        t + 0.05,
    );
    {
        let cp = reg.color_picker.as_ref().unwrap();
        assert_eq!((cp.x, cp.y), (961, 540));
        assert_eq!(cp.current_pixel(), (0xAA, 0xBB, 0xCC));
    }

    reg.handle_event(
        ev_loop.session_mut(),
        HostEvent::KeyDown {
            role: SurfaceRole::ColorPickerOverlay,
            key: KeyCode::Enter,
            modifiers: Modifiers::default(),
        },
        t + 0.1,
    );
    reg.step_frame_with_session(Some(ev_loop.session_mut()), t + 0.15);

    assert!(reg.color_picker.is_none());
    assert_eq!(host_clip.read_text().as_deref(), Some("#AABBCC"));
    assert!(reg.achievements.lock().unwrap().value(AchievementBook::COLORS) >= 1);
    assert_eq!(
        reg.notch
            .as_ref()
            .unwrap()
            .notify
            .peek
            .as_ref()
            .map(|p| p.title.as_str()),
        Some("\u{EA3B} #AABBCC")
    );
}

// ============================================================================
// T3-20: UpdateService + UpdateInstaller + PE Check + Badge (#9 x #18 x #22)
// ============================================================================

#[test]
fn t3_20_update_service_installer_pe_check_and_badge() {
    let _ro = ReadOnlyGuard::enabled();
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap();

    let v250 = VersionTuple::new(2, 5, 0, 0);
    let pe_good = PeFixtureBuilder::for_holm(v250).build();
    let zip_good = ZipFixtureBuilder::valid_holm_zip(&pe_good);
    let sha_good = hex::encode(Sha256::digest(&zip_good));

    let pe_bad_prod = PeFixtureBuilder::for_holm(v250)
        .product_name("OtherApp")
        .build();
    let zip_bad_prod = ZipFixtureBuilder::valid_holm_zip(&pe_bad_prod);
    let sha_bad_prod = hex::encode(Sha256::digest(&zip_bad_prod));

    let pe_bad_ver = PeFixtureBuilder::for_holm(VersionTuple::new(2, 4, 2, 0)).build();
    let zip_bad_ver = ZipFixtureBuilder::valid_holm_zip(&pe_bad_ver);
    let sha_bad_ver = hex::encode(Sha256::digest(&zip_bad_ver));

    let zip_slip = ZipFixtureBuilder::zip_slip(&pe_good);
    let sha_slip = hex::encode(Sha256::digest(&zip_slip));

    let srv = rt.block_on(async {
        let base_holder: Arc<Mutex<String>> = Arc::new(Mutex::new(String::new()));
        let bh = Arc::clone(&base_holder);
        let z_good = zip_good.clone();
        let z_bp = zip_bad_prod.clone();
        let z_bv = zip_bad_ver.clone();
        let z_sl = zip_slip.clone();
        let sg = sha_good.clone();
        let srv = LoopbackHttpServer::start_with_handler(move |req| {
            let base = bh.lock().unwrap().clone();
            match req.path.as_str() {
                "/releases/latest" => {
                    let body = serde_json::json!({
                        "tag_name": "v2.5.0",
                        "draft": false,
                        "prerelease": false,
                        "html_url": format!("{base}/releases/tag/v2.5.0"),
                        "assets": [{
                            "name": "Holm-2.5.0-win-x64.zip",
                            "browser_download_url": format!("{base}/releases/download/v2.5.0/Holm-2.5.0-win-x64.zip"),
                            "size": z_good.len(),
                            "state": "uploaded",
                            "digest": format!("sha256:{sg}")
                        }]
                    })
                    .to_string();
                    ScriptedResponse::json(200, body)
                }
                "/releases/download/v2.5.0/Holm-2.5.0-win-x64.zip" => {
                    ScriptedResponse::ok(z_good.clone()).with_header("Content-Type", "application/zip")
                }
                "/download/bad_prod.zip" => {
                    ScriptedResponse::ok(z_bp.clone()).with_header("Content-Type", "application/zip")
                }
                "/download/bad_ver.zip" => {
                    ScriptedResponse::ok(z_bv.clone()).with_header("Content-Type", "application/zip")
                }
                "/download/slip.zip" => {
                    ScriptedResponse::ok(z_sl.clone()).with_header("Content-Type", "application/zip")
                }
                _ => ScriptedResponse::status(404),
            }
        })
        .await;
        *base_holder.lock().unwrap() = srv.base_url();
        srv
    });

    let upd = UpdateService::with_endpoints(srv.base_url(), srv.url("/releases/latest"));
    let release = rt
        .block_on(upd.check_async(&VersionTuple::new(2, 4, 2, 0)))
        .expect("check_async ok")
        .expect("update v2.5.0 available");

    let stage = TempDir::new_private("t3-20-stage");
    let exe_out = rt
        .block_on(upd.download_async(&release, stage.path(), None))
        .expect("valid download & PE verification must succeed");
    assert_eq!(
        pe_check::inspect_pe_bytes(&fs::read(&exe_out).unwrap())
            .unwrap()
            .file_version,
        v250
    );

    let mut bad_sha_rel = release.clone();
    bad_sha_rel.sha256 = "0".repeat(64);
    assert!(
        rt.block_on(upd.download_async(&bad_sha_rel, stage.path(), None))
            .is_err()
    );

    let mut bad_prod_rel = release.clone();
    bad_prod_rel.download_url = srv.url("/download/bad_prod.zip");
    bad_prod_rel.sha256 = sha_bad_prod;
    assert!(
        rt.block_on(upd.download_async(&bad_prod_rel, stage.path(), None))
            .is_err()
    );

    let mut bad_ver_rel = release.clone();
    bad_ver_rel.download_url = srv.url("/download/bad_ver.zip");
    bad_ver_rel.sha256 = sha_bad_ver;
    assert!(
        rt.block_on(upd.download_async(&bad_ver_rel, stage.path(), None))
            .is_err()
    );

    let mut slip_rel = release.clone();
    slip_rel.download_url = srv.url("/download/slip.zip");
    slip_rel.sha256 = sha_slip;
    assert!(
        rt.block_on(upd.download_async(&slip_rel, stage.path(), None))
            .is_err()
    );

    let (mut ev_loop, mut reg) =
        make_registry_with_platform(PlatformServices::default(), AppSettings::default());
    reg.open_notch(ev_loop.session_mut()).unwrap();
    reg.notch.as_mut().unwrap().notify.available_update = Some(release);
    let t_now = ev_loop.now_s();
    reg.apply_notch_state(Some(ev_loop.session_mut()), false, t_now);
    assert_eq!(reg.state.notch_state, NotchState::Badge);
    assert_eq!(
        UpdatesPageController::installs_itself(),
        cfg!(target_os = "windows")
    );

    let target_exe = stage.join("Holm.exe");
    fs::write(&target_exe, &pe_bad_ver).unwrap();
    assert!(
        UpdateInstaller::create_plan(&target_exe, &exe_out, &v250, 9999, 1, stage.path(), false)
            .is_ok()
    );
    assert!(
        UpdateInstaller::create_plan(
            &target_exe,
            &exe_out,
            &VersionTuple::new(2, 4, 2, 0),
            9999,
            1,
            stage.path(),
            false
        )
        .is_err()
    );
}

// ============================================================================
// T3-21: SensorPlatform + SensorUse + Privacy Dots (#8 x #17 x #21)
// ============================================================================

#[test]
fn t3_21_sensor_platform_sensor_use_and_privacy_dots() {
    let _ro = ReadOnlyGuard::enabled();
    let _sg = SpringGlobalGuard::new();

    let mock_sensors = Arc::new(MockSensorPlatform::default());
    let mock_fg = Arc::new(MockForegroundPlatform::default());
    *mock_fg.window.lock().unwrap() = ForegroundWindow {
        process_name: "firefox".into(),
        maximized: true,
        fullscreen: false,
    };

    let platform = PlatformServices {
        sensors: Arc::clone(&mock_sensors) as _,
        foreground: Arc::clone(&mock_fg) as _,
        ..Default::default()
    };

    let settings = AppSettings {
        privacy: true,
        mini_idle: true,
        hide_over_browsers: true,
        verity_in_closed_notch: false,
        animations: false,
        ..Default::default()
    };
    let (mut ev_loop, mut reg) = make_registry_with_platform(platform, settings);
    reg.open_notch(ev_loop.session_mut()).unwrap();
    let t = ev_loop.now_s();

    reg.notch
        .as_mut()
        .unwrap()
        .refresh_platform_once(&reg.state.settings, &reg.platform);
    reg.apply_notch_state(Some(ev_loop.session_mut()), false, t);
    assert_eq!(reg.state.notch_state, NotchState::Idle);
    assert!(reg.state.mini);
    assert!((reg.notch.as_ref().unwrap().last_resolved.width - 96.0).abs() < 1e-3);

    let now = Timestamp::now();
    *mock_sensors.activities.lock().unwrap() = vec![
        SensorActivity {
            camera: true,
            name: "OBS".into(),
            key: "obs".into(),
            since: now,
        },
        SensorActivity {
            camera: false,
            name: "Audacity".into(),
            key: "audacity".into(),
            since: now,
        },
    ];
    reg.notch
        .as_mut()
        .unwrap()
        .refresh_platform_once(&reg.state.settings, &reg.platform);
    reg.apply_notch_state(Some(ev_loop.session_mut()), false, t + 0.5);
    assert!(!reg.state.mini);
    assert_eq!(reg.state.inputs.sensors_in_use, 2);
    assert!((reg.notch.as_ref().unwrap().last_resolved.width - 150.0).abs() < 1e-3);
    let nodes = reg.notch.as_ref().unwrap().notify.nodes.as_ref().unwrap();
    let scene = reg.engine.scene(SurfaceRole::OverlayNotch).unwrap();
    assert!(scene.nodes.get(nodes.privacy_host).unwrap().visible);
    assert!(scene.nodes.get(nodes.cam_dot).unwrap().visible);
    assert!(scene.nodes.get(nodes.mic_dot).unwrap().visible);

    #[cfg(target_os = "linux")]
    {
        let linux_sensors = holm_platform_linux::LinuxSensorPlatform::new();
        let _ = linux_sensors.in_use();
        let _ = linux_sensors.try_get_microphone_mute();
    }
}

// ============================================================================
// T3-22: Calls / CallPause + MediaPlatform + NotchState::Call (#8 x #17 x #21)
// ============================================================================

#[test]
fn t3_22_calls_call_pause_media_and_notch_state_call() {
    let _ro = ReadOnlyGuard::enabled();
    let _sg = SpringGlobalGuard::new();

    let mock_media = Arc::new(MockMediaPlatform::default());
    *mock_media.state.lock().unwrap() = Some(MediaState {
        title: "Focus Beat".into(),
        artist: "Artist".into(),
        app: "Spotify".into(),
        app_id: "spotify".into(),
        is_playing: true,
        can_play_pause: true,
        ..Default::default()
    });
    let mock_sensors = Arc::new(MockSensorPlatform::default());
    let platform = PlatformServices {
        media: Arc::clone(&mock_media) as _,
        sensors: Arc::clone(&mock_sensors) as _,
        ..Default::default()
    };

    let settings = AppSettings {
        calls: true,
        pause_for_calls: true,
        media_controls: true,
        animations: false,
        ..Default::default()
    };
    let (mut ev_loop, mut reg) = make_registry_with_platform(platform, settings);
    reg.open_notch(ev_loop.session_mut()).unwrap();
    let t = ev_loop.now_s();

    {
        let notch = reg.notch.as_mut().unwrap();
        let surf = reg
            .engine
            .surfaces
            .get_mut(&SurfaceRole::OverlayNotch)
            .unwrap();
        notch.media_eq.apply_media_info(
            &mut surf.scene,
            &mut reg.engine.textures,
            &reg.state.look,
            &reg.state.settings,
            Some(Arc::new(MediaInfo {
                title: "Focus Beat".into(),
                artist: "Artist".into(),
                app: "Spotify".into(),
                is_playing: true,
                can_play_pause: true,
                ..Default::default()
            })),
            false,
        );
    }
    reg.apply_notch_state(Some(ev_loop.session_mut()), false, t);
    assert_eq!(reg.state.notch_state, NotchState::Media);

    mock_sensors.set(vec![SensorActivity {
        camera: false,
        name: "Discord".into(),
        key: "discord".into(),
        since: Timestamp::now(),
    }]);
    reg.notch
        .as_mut()
        .unwrap()
        .refresh_platform_once(&reg.state.settings, &reg.platform);
    reg.apply_notch_state(Some(ev_loop.session_mut()), false, t + 1.0);
    // Pausing music for the call shows a brief "Music paused for the call" peek (C# `NotchWindow.Call.cs:165`);
    // once that 3s peek clears, the notch rests in Call.
    reg.step_frame_with_session(Some(ev_loop.session_mut()), t + 1.05);
    reg.step_frame_with_session(Some(ev_loop.session_mut()), t + 4.5);
    assert_eq!(reg.state.notch_state, NotchState::Call);
    assert!((reg.notch.as_ref().unwrap().last_resolved.width - 190.0).abs() < 1e-3);
    assert!((reg.notch.as_ref().unwrap().last_resolved.height - 32.0).abs() < 1e-3);
    assert!(
        mock_media.pause_calls.load(Ordering::Relaxed)
            + mock_media.play_pause_calls.load(Ordering::Relaxed)
            >= 1,
        "NotchWindow must pause active media via MediaPlatform when a call begins"
    );

    mock_sensors.set(Vec::new());
    reg.notch
        .as_mut()
        .unwrap()
        .refresh_platform_once(&reg.state.settings, &reg.platform);
    reg.apply_notch_state(Some(ev_loop.session_mut()), false, t + 2.0);
    reg.step_frame_with_session(Some(ev_loop.session_mut()), t + 2.05);
    assert!(reg.notch.as_ref().unwrap().notify.active_call.is_none());
    assert!(
        mock_media.play_calls.load(Ordering::Relaxed)
            + mock_media.play_pause_calls.load(Ordering::Relaxed)
            >= 1,
        "NotchWindow must resume paused media via MediaPlatform when call ends"
    );
}

// ============================================================================
// T3-23: AiUsage + ClaudeLimits + AiWings + UsageRing + HitRect (#8 x #20 x #21)
// ============================================================================

#[test]
fn t3_23_ai_usage_claude_limits_wings_usage_ring_and_hit_rects() {
    let _ro = ReadOnlyGuard::enabled();
    let _sg = SpringGlobalGuard::new();
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap();

    let td = TempDir::new_private("t3-23");
    let claude_dir = td.join("claude");
    let codex_dir = td.join("codex");
    let now = Timestamp::now();
    let ts_iso = now.to_string();
    let future_ms = (now + SignedDuration::from_hours(2)).as_millisecond();

    fs::create_dir_all(claude_dir.join("projects/proj-a")).unwrap();
    fs::write(
        claude_dir.join(".credentials.json"),
        serde_json::json!({
            "claudeAiOauth": {
                "accessToken": "tok-test-123",
                "expiresAt": future_ms
            }
        })
        .to_string(),
    )
    .unwrap();
    fs::write(
        claude_dir.join("projects/proj-a/s1.jsonl"),
        format!(
            "{{\"timestamp\":\"{ts_iso}\",\"type\":\"assistant\",\"message\":{{\"usage\":{{\"input_tokens\":1200,\"output_tokens\":300,\"cache_creation_input_tokens\":0,\"cache_read_input_tokens\":0}}}}}}\n"
        ),
    )
    .unwrap();

    fs::create_dir_all(codex_dir.join("sessions/2026/12/01")).unwrap();
    fs::write(
        codex_dir.join("sessions/2026/12/01/rollout-2026-12-01.jsonl"),
        format!(
            "{{\"timestamp\":\"{ts_iso}\",\"type\":\"event_msg\",\"payload\":{{\"type\":\"token_count\",\"info\":{{\"total_token_usage\":{{\"total_tokens\":4500}}}},\"rate_limits\":{{\"primary\":{{\"used_percent\":82.0,\"window_minutes\":300}},\"secondary\":{{\"used_percent\":18.0,\"window_minutes\":10080}}}}}}}}\n"
        ),
    )
    .unwrap();

    let srv = rt.block_on(async {
        let reset = (now + SignedDuration::from_hours(3)).to_string();
        LoopbackHttpServer::start_with_handler(move |_| {
            ScriptedResponse::json(
                200,
                serde_json::json!({
                    "five_hour": {"utilization": 42.0, "resets_at": reset},
                    "seven_day": {"utilization": 18.0, "resets_at": reset}
                })
                .to_string(),
            )
        })
        .await
    });

    let mut limits = ClaudeLimits::new(&claude_dir).with_endpoint(srv.url("/usage"));
    rt.block_on(limits.refresh_async(now));
    assert_eq!(limits.limits.len(), 2);
    assert!((limits.limits[0].used_percent - 42.0).abs() < 1e-6);

    let mut claude_snap = AiUsage::read_claude_code(&claude_dir, now).expect("claude snap");
    claude_snap.percent = Some(limits.limits[0].used_percent);
    claude_snap.limits = limits.limits.clone();
    let codex_snap = AiUsage::read_codex(&codex_dir, now).expect("codex snap");

    let settings = AppSettings {
        ai_usage: true,
        ai_rings: true,
        animations: false,
        ..Default::default()
    };
    let (mut ev_loop, mut reg) = make_registry_with_platform(PlatformServices::default(), settings);
    reg.open_notch(ev_loop.session_mut()).unwrap();
    let t = ev_loop.now_s();

    {
        let notch = reg.notch.as_mut().unwrap();
        let surf = reg
            .engine
            .surfaces
            .get_mut(&SurfaceRole::OverlayNotch)
            .unwrap();
        notch.ai_wings.set_snapshots(
            &mut surf.scene,
            &reg.state.look,
            &reg.state.settings,
            AiSnapshotBundle {
                claude: Some(claude_snap),
                codex: Some(codex_snap),
            },
        );
    }
    reg.apply_notch_state(Some(ev_loop.session_mut()), false, t);

    let notch = reg.notch.as_ref().unwrap();
    assert!(notch.last_resolved.ai_left && notch.last_resolved.ai_right);
    let expected_w = 150.0 + 2.0 * AI_WING_WIDTH;
    assert!((notch.last_resolved.width - expected_w).abs() < 1e-3);
    assert!(f64::from(notch.shape.last_hit_rects[0].width) >= expected_w);

    {
        let notch = reg.notch.as_mut().unwrap();
        notch.hovered = true;
        notch.tools.show_tool(
            &mut reg.engine,
            &mut reg.state,
            &mut notch.motion,
            &reg.platform,
            &mut *reg.sharing,
            &notch.ai_wings,
            &mut Some(ev_loop.session_mut()),
            ActiveTool::Ai,
            now,
            t + 0.1,
        );
    }
    reg.apply_notch_state(Some(ev_loop.session_mut()), false, t + 0.1);
    let scene = reg.engine.scene(SurfaceRole::OverlayNotch).unwrap();
    assert!(
        !scene
            .nodes
            .get(reg.notch.as_ref().unwrap().ai_wings.ai_page_node)
            .unwrap()
            .children
            .is_empty()
    );
}

// ============================================================================
// T3-24: SendLater + FolderPack + FriendsService + PrivateTempDir (#3 x #8 x #12)
// ============================================================================

#[test]
fn t3_24_send_later_folder_pack_friends_and_private_temp_dir() {
    let _ro = ReadOnlyGuard::new(false);
    let _lg = LoopbackGuard::enabled();
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap();

    let priv_root = TempDir::new_private("t3-24");
    let alice_dir = priv_root.join("alice");
    let bob_dir = priv_root.join("bob");
    let src_folder = priv_root.join("src_folder");
    SecurityGuards::ensure_private_directory(&alice_dir).unwrap();
    SecurityGuards::ensure_private_directory(&bob_dir).unwrap();
    fs::create_dir_all(src_folder.join("sub")).unwrap();
    fs::write(src_folder.join("a.txt"), b"hello a").unwrap();
    fs::write(src_folder.join("sub/b.bin"), b"\x01\x02\x03\x04").unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink("/etc/hosts", src_folder.join("evil_link")).unwrap();

    let runtime_dir = priv_root.join("runtime");
    SecurityGuards::ensure_private_directory(&runtime_dir).unwrap();
    let later_dir = {
        let mut env = EnvVarGuard::new();
        env.set("XDG_RUNTIME_DIR", &runtime_dir);
        SendLater::folder_in(&alice_dir).unwrap()
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            fs::metadata(&later_dir).unwrap().permissions().mode() & 0o777,
            0o700
        );
    }
    let (packed, _file_count) =
        FolderPack::pack(&src_folder, &later_dir, None, None).expect("FolderPack::pack");
    assert!(SendLater::is_holms_own(&packed, &later_dir));
    assert!(!SendLater::is_holms_own(
        &later_dir.join("../outside.zip"),
        &later_dir
    ));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            fs::metadata(&packed).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }
    {
        let mut archive = zip::ZipArchive::new(fs::File::open(&packed).unwrap()).unwrap();
        let names: Vec<String> = (0..archive.len())
            .map(|i| archive.by_index(i).unwrap().name().unwrap().to_string())
            .collect();
        assert!(!names.iter().any(|n| n.contains("evil_link")));
        assert!(names.iter().any(|n| n.ends_with("a.txt")));
    }

    let now = Timestamp::now();
    let queued = holm_core::settings::QueuedSend {
        id: "q1".into(),
        friend_key: "bob".into(),
        friend_name: "Bob".into(),
        paths: vec![packed.to_string_lossy().into_owned()],
        text: false,
        queued_utc: now.to_string(),
        asked_utc: None,
        noted_utc: None,
    };
    assert!(SendLater::ask_due(&queued, now));
    assert!(!SendLater::expired(&queued, now));
    assert!(SendLater::expired(
        &queued,
        now + SignedDuration::from_secs(7 * 24 * 3600 + 1)
    ));

    rt.block_on(async {
        let srv = LoopbackInboxServer::start().await;
        let sa = Arc::new(Mutex::new(AppSettings {
            friends_server: Some(srv.base_url()),
            friends_relay: false,
            ..Default::default()
        }));
        let sb = Arc::new(Mutex::new(AppSettings {
            friends_server: Some(srv.base_url()),
            friends_relay: false,
            ..Default::default()
        }));
        let seal_a: Arc<dyn holm_core::sharing::IdentitySeal> =
            Arc::new(UnixIdentitySeal::new(&alice_dir));
        let seal_b: Arc<dyn holm_core::sharing::IdentitySeal> =
            Arc::new(UnixIdentitySeal::new(&bob_dir));
        let ep = InboxEndpoints {
            default_server: srv.base_url(),
            relay_server: srv.base_url(),
        };
        let svc_a = FriendsService::new_with_endpoints(
            sa,
            seal_a,
            Some(alice_dir.clone()),
            ep.clone(),
            true,
            FriendsCallbacks::default(),
        );
        let svc_b = FriendsService::new_with_endpoints(
            sb,
            seal_b,
            Some(bob_dir.clone()),
            ep,
            true,
            FriendsCallbacks::default(),
        );
        svc_a.ensure_me().unwrap();
        svc_b.ensure_me().unwrap();
        svc_a.restart();
        svc_b.restart();

        let cancel = CancelToken::new();
        let inv = svc_a.invite_async(false, &cancel).await.unwrap();
        svc_b
            .use_invite_async(&inv.code, Duration::from_secs(5), &cancel)
            .await
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline && svc_a.friends().is_empty() {
            tokio::time::sleep(Duration::from_millis(30)).await;
        }
        assert!(!svc_a.friends().is_empty());

        let key = [0x42u8; 32];
        let (ch_tx, ch_rx) = tcp_channel_pair(&key).await;
        let dl_dir = bob_dir.join("dl");
        fs::create_dir_all(&dl_dir).unwrap();
        let sys = Arc::new(TestSharingSystem::with_free_bytes(Some(1024 * 1024 * 1024)));
        let send_paths = [packed.clone()];
        let (sr, rr) = tokio::join!(
            FileTransfer::send_async(&ch_tx, "Alice", &send_paths, None, &cancel, false),
            FileTransfer::receive_with_options(
                &ch_rx,
                Box::new(|_, _| Box::pin(std::future::ready(true))),
                Box::new(move |_| dl_dir.clone()),
                None,
                sys,
                TransferTimeouts::default(),
                &cancel,
            )
        );
        assert!(sr.unwrap());
        let received = rr.unwrap().unwrap();
        assert_eq!(fs::read(&received[0]).unwrap(), fs::read(&packed).unwrap());

        FolderPack::forget(std::slice::from_ref(&packed), &later_dir);
        assert!(!packed.exists());
        svc_a.stop();
        svc_b.stop();
    });
}

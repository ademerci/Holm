//! Opaque-box Tier 4 (Real-World End-to-End Scenarios) suite (`T4-01`..`T4-12`).
//!
//! Executes full multi-step user workflows via public crate entrypoints, real `holm-app`
//! subprocesses (`IsolatedHolmEnv` + `ChildProcessGuard`), `XvfbDisplay` (on Linux),
//! `compare.py`, `measure-footprint.sh`, and ephemeral `127.0.0.1:0` loopback servers.
// Some imports and values are used only by the Linux-only tests in this file.
#![cfg_attr(not(target_os = "linux"), allow(unused_imports, unused_variables))]

use std::fs;
use std::io::Write as _;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpStream, UdpSocket};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use holm_app::host::headless::HeadlessHostDriver;
use holm_app::host::{HostBackendKind, HostClipboard as _, HostEvent, HostEventLoop};
use holm_app::program::SingleInstanceLock;
use holm_app::selftest::invariants;
use holm_app::state::{ActiveTool, NotchState};
use holm_app::windows::notch::ai_wings::AiSnapshotBundle;
use holm_app::windows::overlays::{StreamViewerAction, decode_bounded_jpeg};
use holm_app::windows::settings::updates_page::UpdatesPageController;
use holm_app::windows::{AppUiDispatcher, WindowRegistry};
use holm_core::account::{AccountCallbacks, AccountFile, AccountService, FirebaseClient};
use holm_core::design::Designs;
use holm_core::diag::{Diag, FormerName};
use holm_core::security::SecurityGuards;
use holm_core::settings::{AppSettings, Friend};
use holm_core::sharing::{
    CancelToken, ChatState, ChatStore, FileTransfer, FriendInvite, FriendMessage,
    FriendsCallbacks, FriendsService, InboxEndpoints, NearbyError, NearbyService, PhoneShare,
    PhoneShareCallbacks, RelayLink, SecureChannel, ShareCode, StreamHost, StreamProtocol,
    TransferTimeouts, WaveLimit, from_typed_gif_url, new_guid_n,
};
use holm_core::system::{AiUsage, FocumonLink, FocumonPhase, FocumonStatus, FolderPack};
use holm_core::tools::achievements::AchievementBook;
use holm_core::tools::clipboard::{ClipEntry, ClipboardHistory};
use holm_core::tools::notepad::Notepad;
use holm_core::updates::pe_check::VersionTuple;
use holm_core::updates::update_installer::UpdateInstaller;
use holm_core::updates::update_service::UpdateService;
use holm_gif::{GifCache, GifDecoder, GifInspector};
#[cfg(target_os = "linux")]
use holm_tests::XvfbDisplay;
use holm_platform::{
    ClipPrivacy, ForegroundWindow, IdentityPlatform, NativeWindow, PlatformServices,
    SensorActivity, UnixIdentityPlatform,
};
use holm_tests::{
    ChildProcessGuard, CustomClipboardDriver, EnvVarGuard, IsolatedHolmEnv, LoopbackFirebaseServer,
    LoopbackGuard, LoopbackHttpServer, LoopbackInboxServer, LoopbackRelayServer,
    MockForegroundPlatform, MockSensorPlatform, PeFixtureBuilder, ReadOnlyGuard,
    ScriptedResponse, SpringGlobalGuard, TempDir, TestSharingSystem, UnixIdentitySeal,
    ZipFixtureBuilder, build_multi_frame_gif, encode_rgba_png_bytes, holm_app_binary,
    jpeg_with_sof0_dimensions, load_golden_core, load_golden_crypto, minimal_1x1_gif,
    pixel_diff_share_premul, read_png_rgba, valid_solid_jpeg, workspace_root,
};
use holm_ui::display_list::Color32;
use holm_ui::renderer::RenderError;
use holm_ui::theme::{HubTheme, Look};
use holm_ui::{
    ActiveRenderer, CpuRenderer, GifPlayer, KeyCode, RenderBackend, SurfaceRole, WgpuRenderer,
    decode_cover,
};
use jiff::{SignedDuration, Timestamp};
use sha2::{Digest, Sha256};

fn make_registry(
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

fn reserve_two_udp_ports() -> (u16, u16) {
    let s1 = UdpSocket::bind(SocketAddr::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED), 0)).unwrap();
    let p1 = s1.local_addr().unwrap().port();
    let s2 = UdpSocket::bind(SocketAddr::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED), 0)).unwrap();
    let p2 = s2.local_addr().unwrap().port();
    drop(s1);
    drop(s2);
    (p1, p2)
}

fn port_from_url(url: &str) -> u16 {
    url.split(':')
        .nth(2)
        .unwrap()
        .split('/')
        .next()
        .unwrap()
        .parse::<u16>()
        .unwrap()
}

// ============================================================================
// T4-01: Headless holm-app Boot, Single-Instance Lock, Restart & Full HOLM_SELFTEST
// ============================================================================

#[test]
fn t4_01_headless_holm_app_boot_lock_restart_and_selftest() {
    let _ro = ReadOnlyGuard::new(false);
    let env = IsolatedHolmEnv::new("t4-01");
    let st_restart = TempDir::new("t4-01-restart");
    let st_full = TempDir::new("t4-01-full");

    let sentinel =
        r##"{"Design":"classic","Animations":true,"ShowVerity":true,"AccentColor":"#0A84FF"}"##;
    env.write_settings_json(sentinel);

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

        // 1. Boot primary instance with --diag under Xvfb
        let mut cmd1 = env.command(holm_app_binary());
        cmd1.env("DISPLAY", &display_str).arg("--diag");
        let mut child1 = ChildProcessGuard::spawn(&mut cmd1);

        assert!(
            poll_until(Duration::from_secs(5), || env.lock_path().is_file()),
            "primary holm-app --diag must acquire holm-app.lock"
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let lock_mode = fs::metadata(env.lock_path()).unwrap().permissions().mode() & 0o777;
            assert_eq!(lock_mode, 0o600);
        }

        // 2. Second instance exits immediately without disrupting primary (also writes diag.log)
        let mut cmd2 = env.command(holm_app_binary());
        cmd2.env("DISPLAY", &display_str).arg("--diag");
        let mut child2 = ChildProcessGuard::spawn(&mut cmd2);
        let st2 = child2.wait_with_timeout(Duration::from_secs(5));
        assert!(st2.success(), "second instance must exit 0 immediately");
        assert!(
            child1.try_wait().unwrap().is_none(),
            "first instance must stay alive when second exits"
        );
        assert!(
            poll_until(Duration::from_secs(2), || env.diag_log_path().is_file()),
            "diag.log should exist after diagnostic events"
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let log_mode = fs::metadata(env.diag_log_path())
                .unwrap()
                .permissions()
                .mode()
                & 0o777;
            assert_eq!(log_mode, 0o600);
        }

        // 3. Third instance with --restart waits for lock handover then executes selftest
        let mut cmd3 = env.command(holm_app_binary());
        cmd3.env("DISPLAY", &display_str)
            .env("HOLM_SELFTEST", st_restart.path())
            .args(["--restart", "--diag"]);
        let mut child3 = ChildProcessGuard::spawn(&mut cmd3);
        std::thread::sleep(Duration::from_millis(500));
        assert!(
            child3.try_wait().unwrap().is_none(),
            "--restart must wait for first instance lock release"
        );
        child1.terminate();
        // Unoptimized debug `holm-app --restart --diag` executing full 2.9.1
        // `HOLM_SELFTEST` (21 PNGs + invariants) under parallel test load needs >=90s headroom.
        let st3 = child3.wait_with_timeout(Duration::from_secs(90));
        assert!(st3.success(), "--restart selftest failed: {st3:?}");
        assert_eq!(read_png_rgba(&st_restart.join("closed.png")).0, 1120);
        assert_eq!(read_png_rgba(&st_restart.join("closed.png")).1, 74);
    } else {
        let lock1 = SingleInstanceLock::acquire_in(&env.data_dir, false).unwrap();
        assert!(SingleInstanceLock::acquire_in(&env.data_dir, false).is_none());
        let mut cmd3 = env.command_headless(holm_app_binary());
        cmd3.env("HOLM_SELFTEST", st_restart.path())
            .args(["--restart", "--diag"]);
        let mut child3 = ChildProcessGuard::spawn(&mut cmd3);
        std::thread::sleep(Duration::from_millis(400));
        drop(lock1);
        assert!(child3.wait_with_timeout(Duration::from_secs(90)).success());
    }

    // 4. Full 2.9.1 HOLM_SELFTEST + HOLM_SELFTEST_HUB=design with ReadOnly settings check
    let mut cmd_full = if has_display {
        #[cfg(target_os = "linux")]
        {
            let mut c = env.command(holm_app_binary());
            c.env("DISPLAY", xvfb.as_ref().unwrap().display());
            c
        }
        #[cfg(not(target_os = "linux"))]
        {
            env.command_headless(holm_app_binary())
        }
    } else {
        env.command_headless(holm_app_binary())
    };
    cmd_full
        .env("HOLM_SELFTEST", st_full.path())
        .env("HOLM_SELFTEST_HUB", "design");
    let out = cmd_full.output().expect("run full HOLM_SELFTEST");
    assert!(
        out.status.success(),
        "full HOLM_SELFTEST failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );

    let required_pngs = [
        "closed.png",
        "open.png",
        "notification-badges.png",
        "ai-launcher-icons.png",
        "ai-usage.png",
        "ai-usage-scrolled.png",
        "verity.png",
        "verity-moves.png",
        "verity-open.png",
        "verity-open-music.png",
        "beam.png",
        "search.png",
        "calculator.png",
        "calculator-scientific.png",
        "calculator-keypad.png",
        "calculator-keypad-scientific.png",
        "snow.png",
        "winter-verity-compact.png",
        "winter-clock.png",
        "winter-settings.png",
        "account.png",
        "hub.png",
    ];
    for name in required_pngs {
        let p = st_full.join(name);
        assert!(p.is_file(), "missing selftest artifact {name}");
        assert!(fs::metadata(&p).unwrap().len() > 0, "{name} is empty");
    }
    let report = fs::read_to_string(st_full.join("report.txt")).expect("report.txt");
    assert!(!report.trim().is_empty());

    let (cw, ch, _) = read_png_rgba(&st_full.join("closed.png"));
    assert_eq!((cw, ch), (1120, 74));
    let (ow, oh, _) = read_png_rgba(&st_full.join("open.png"));
    assert_eq!(ow, 1120);
    assert!(oh > 74);
    invariants::verify_png_corners(&st_full.join("closed.png"), &st_full.join("open.png"))
        .expect("PNG corners must be transparent");

    assert_eq!(
        fs::read_to_string(env.settings_path()).unwrap(),
        sentinel,
        "ReadOnly=true in selftest must preserve settings.json unmodified"
    );
}

// ============================================================================
// T4-02: Full C# Legacy Profile, Settings, Friends, Chats, Designs & Vault Migration
// ============================================================================

#[test]
fn t4_02_legacy_csharp_profile_settings_friends_chats_designs_migration() {
    let _ro = ReadOnlyGuard::new(false);
    let core_v = load_golden_core();
    let crypto_v = load_golden_crypto();

    let td = TempDir::new_private("t4-02");
    let legacy_dir = td.join("WinNotch");
    let holm_dir = td.join("Holm");
    SecurityGuards::ensure_private_directory(&legacy_dir).unwrap();

    // Seed legacy WinNotch settings.json with sealed FriendsKey
    let uip = &crypto_v["unix_identity_platform"];
    let fk = &uip["friends_key_wrap"];
    let legacy_raw = core_v["settings"]["legacy_winnotch_payload"]["input_json"]
        .as_str()
        .unwrap();
    let mut legacy_obj: serde_json::Value = serde_json::from_str(legacy_raw).unwrap();
    legacy_obj["FriendsKey"] =
        serde_json::Value::String(fk["envelope_base64"].as_str().unwrap().to_string());
    fs::write(
        legacy_dir.join("settings.json"),
        serde_json::to_string_pretty(&legacy_obj).unwrap(),
    )
    .unwrap();

    let ach_json = &core_v["achievements"]["golden_achievements_json"];
    SecurityGuards::ensure_private_directory(&holm_dir).unwrap();
    fs::write(
        holm_dir.join("achievements.json"),
        serde_json::to_string_pretty(ach_json).unwrap(),
    )
    .unwrap();
    let sk_bytes = hex::decode(uip["secret_key_hex"].as_str().unwrap()).unwrap();
    fs::write(holm_dir.join("secret.key"), &sk_bytes).unwrap();
    SecurityGuards::set_private_permissions(&holm_dir.join("secret.key"));
    fs::write(
        holm_dir.join("account.json"),
        crypto_v["account"]["account_json_sample"].as_str().unwrap(),
    )
    .unwrap();
    fs::create_dir_all(holm_dir.join("designs")).unwrap();
    let ocean_raw = core_v["designs"]["valid_custom_ocean_night"]["raw_json"]
        .as_str()
        .unwrap();
    fs::write(holm_dir.join("designs/legacy-custom.json"), ocean_raw).unwrap();

    {
        let mut chat_seed = ChatStore::open(Some(&holm_dir.join("chats.json")));
        chat_seed.add(
            "peer-key-1",
            FriendMessage {
                id: new_guid_n(),
                mine: false,
                text: "Legacy message".into(),
                gif: Some("https://media.giphy.com/media/1/giphy.gif".into()),
                my_reaction: Some("❤️".into()),
                state: ChatState::Sent,
                ..Default::default()
            },
            false,
        );
    }

    // 1. Migrate WinNotch/settings.json -> Holm/settings.json
    assert!(FormerName::migrate_dirs(&legacy_dir, &holm_dir).unwrap());
    assert!(holm_dir.join("settings.json").is_file());

    // 2. Load migrated settings & check legacy field mapping
    let mut loaded = AppSettings::load_in(&holm_dir);
    let legacy_exp = &core_v["settings"]["legacy_winnotch_payload"]["expected"];
    assert_eq!(loaded.messages, legacy_exp["Messages"].as_bool().unwrap());
    assert_eq!(loaded.beam, legacy_exp["Beam"].as_bool().unwrap());
    assert!(
        (loaded.collapsed_scale - legacy_exp["CollapsedScale"].as_f64().unwrap()).abs() < 1e-6
    );
    assert!(
        (loaded.expanded_scale - legacy_exp["ExpandedScale"].as_f64().unwrap()).abs() < 1e-6
    );

    // 3. Unseal FriendsKey and account.json DataKey via UnixIdentityPlatform
    let plat = UnixIdentityPlatform::new(&holm_dir);
    let fk_env = STANDARD
        .decode(loaded.friends_key.as_deref().unwrap())
        .unwrap();
    let fk_plain = plat.unprotect(&fk_env, FriendsService::KEY_ENTROPY).unwrap();
    assert_eq!(
        hex::encode(&fk_plain),
        fk["plaintext_pkcs8_hex"].as_str().unwrap()
    );

    let acc_file = AccountFile::load(&holm_dir.join("account.json"));
    let dk_env = STANDARD
        .decode(acc_file.data_key.as_deref().unwrap())
        .unwrap();
    let dk_plain = plat.unprotect(&dk_env, AccountService::ENTROPY).unwrap();
    assert_eq!(
        hex::encode(&dk_plain),
        uip["data_key_wrap"]["plaintext_hex"].as_str().unwrap()
    );

    // 4. Verify chats, achievements, and imported design survive
    let chats = ChatStore::open(Some(&holm_dir.join("chats.json")));
    let conv = chats.with("peer-key-1");
    assert_eq!(conv.len(), 1);
    assert_eq!(conv[0].text, "Legacy message");
    assert_eq!(conv[0].my_reaction.as_deref(), Some("❤️"));
    assert_eq!(
        conv[0].gif.as_deref(),
        Some("https://media.giphy.com/media/1/giphy.gif")
    );

    let book = AchievementBook::new(Some(holm_dir.join("achievements.json")));
    for (k, v) in ach_json["Counters"].as_object().unwrap() {
        assert_eq!(book.value(k), v.as_i64().unwrap());
    }

    let imported = Designs::load_imported_in(&holm_dir.join("designs"));
    assert_eq!(imported.len(), 1);
    assert!(Designs::contrast(imported[0].ink, imported[0].panel) >= 2.5);

    // 5. Mutate + atomic save + reload + 0600 check on Unix
    let flipped = !loaded.bounce;
    loaded.bounce = flipped;
    loaded.save_in(&holm_dir);
    let reloaded = AppSettings::load_in(&holm_dir);
    assert_eq!(reloaded.bounce, flipped);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(holm_dir.join("settings.json"))
            .unwrap()
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(mode, 0o600);
    }
}

// ============================================================================
// T4-03: End-to-End P2P Encrypted File + Folder Transfer via Relay & Nearby
// ============================================================================

#[test]
fn t4_03_e2e_encrypted_file_and_folder_transfer_relay_and_nearby() {
    let _lg = LoopbackGuard::enabled();
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap();

    rt.block_on(async {
        let relay = LoopbackRelayServer::start().await;
        let td = TempDir::new_private("t4-03");
        let src_dir = td.join("src_folder");
        let pack_dir = td.join("pack");
        let rx_relay_dir = td.join("rx_relay");
        let rx_lan_dir = td.join("rx_lan");
        fs::create_dir_all(src_dir.join("nested")).unwrap();
        fs::create_dir_all(&pack_dir).unwrap();
        fs::create_dir_all(&rx_relay_dir).unwrap();
        fs::create_dir_all(&rx_lan_dir).unwrap();

        let doc_bytes: Vec<u8> = (0..32_768).map(|i| ((i * 37) % 251) as u8).collect();
        fs::write(src_dir.join("nested/doc.bin"), &doc_bytes).unwrap();
        fs::write(src_dir.join("CON.txt"), b"reserved-name").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink("/etc/hosts", src_dir.join("escape")).unwrap();

        let (packed_zip, _) = FolderPack::pack(&src_dir, &pack_dir, None, None).expect("pack");
        {
            let f = fs::File::open(&packed_zip).unwrap();
            let mut archive = zip::ZipArchive::new(f).unwrap();
            let names: Vec<String> = (0..archive.len())
                .map(|i| archive.by_index(i).unwrap().name().unwrap().to_string())
                .collect();
            assert!(!names.iter().any(|n| n.contains("escape")));
            assert!(names.iter().any(|n| n.ends_with("nested/doc.bin")));
        }

        // 1. Relay transfer path
        let secret = ShareCode::new_secret();
        let code = ShareCode::format(&secret).unwrap();
        let (parsed, _) = ShareCode::try_find(Some(&code)).unwrap();
        let key = ShareCode::key(&parsed).unwrap();
        let token = ShareCode::relay_token(&parsed).unwrap();
        let cancel = CancelToken::new();

        let (s_stream, r_stream) = tokio::join!(
            RelayLink::connect_with_patience(
                "127.0.0.1",
                relay.port(),
                &token,
                Duration::from_secs(3),
                &cancel
            ),
            RelayLink::connect_with_patience(
                "127.0.0.1",
                relay.port(),
                &token,
                Duration::from_secs(3),
                &cancel
            )
        );
        let ch_tx = SecureChannel::new(s_stream.unwrap(), &*key, true, None, true).unwrap();
        let ch_rx = SecureChannel::new(r_stream.unwrap(), &*key, false, None, true).unwrap();

        let rx_sys = Arc::new(TestSharingSystem::with_free_bytes(Some(1024 * 1024 * 1024)));
        let rx_dir_cl = rx_relay_dir.clone();
        let send_paths = [packed_zip.clone(), src_dir.join("CON.txt")];
        let (send_res, recv_res) = tokio::join!(
            FileTransfer::send_async(&ch_tx, "Sender", &send_paths, None, &cancel, false),
            FileTransfer::receive_with_options(
                &ch_rx,
                Box::new(|_, _| Box::pin(std::future::ready(true))),
                Box::new(move |_| rx_dir_cl.clone()),
                None,
                rx_sys,
                TransferTimeouts::default(),
                &cancel,
            )
        );
        assert!(send_res.unwrap());
        assert!(recv_res.unwrap().is_some());
        assert_eq!(FileTransfer::safe_file_name(Some("CON.txt")), "_CON.txt");
        let saved_con = rx_relay_dir.join("_CON.txt");
        assert_eq!(fs::read(&saved_con).unwrap(), b"reserved-name");
        assert_eq!(
            Sha256::digest(fs::read(rx_relay_dir.join(packed_zip.file_name().unwrap())).unwrap()),
            Sha256::digest(fs::read(&packed_zip).unwrap())
        );
        #[cfg(windows)]
        {
            let ads = fs::read_to_string(format!("{}:Zone.Identifier", saved_con.display())).unwrap();
            assert!(ads.contains("ZoneId=3"));
        }

        // 2. LAN Nearby path (5 MiB deterministic payload + matching 6-digit SAS)
        let sys_lan = Arc::new(TestSharingSystem::with_free_bytes(Some(1024 * 1024 * 1024)));
        let sas_b: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));
        let (svc_a, svc_b) = {
            let mut attempt = 0u8;
            loop {
                let (port_a, port_b) = reserve_two_udp_ports();
                let sa = Arc::new(NearbyService::new(
                    "Sender",
                    port_a,
                    vec![SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), port_b)],
                    Arc::clone(&sys_lan) as _,
                ));
                let sb = Arc::new(NearbyService::new(
                    "Receiver",
                    port_b,
                    vec![SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), port_a)],
                    Arc::clone(&sys_lan) as _,
                ));

                let sas_b_cl = Arc::clone(&sas_b);
                let rx_lan_cl = rx_lan_dir.clone();
                let sys_lan_cl = Arc::clone(&sys_lan);
                sb.set_incoming(Some(Arc::new(move |ch, _peer| {
                    *sas_b_cl.lock().unwrap() = ch.verification_code().map(str::to_string);
                    let dir = rx_lan_cl.clone();
                    let sys = Arc::clone(&sys_lan_cl);
                    let cancel_in = CancelToken::new();
                    Box::pin(async move {
                        let _ = FileTransfer::receive_with_options(
                            &ch,
                            Box::new(|_, _| Box::pin(std::future::ready(true))),
                            Box::new(move |_| dir.clone()),
                            None,
                            sys,
                            TransferTimeouts::default(),
                            &cancel_in,
                        )
                        .await;
                    })
                })));

                match sa.start() {
                    Ok(()) => match sb.start() {
                        Ok(()) => break (sa, sb),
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

        let deadline = Instant::now() + Duration::from_secs(5);
        let mut rx_peer = None;
        while Instant::now() < deadline {
            svc_a.refresh(&cancel).await;
            if let Some(p) = svc_a.peers().into_iter().find(|p| p.id == svc_b.id()) {
                rx_peer = Some(p);
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        let rx_peer = rx_peer.expect("Sender must discover Receiver on loopback");
        let big_file = td.join("payload_5m.bin");
        let big_bytes: Vec<u8> = (0..(5 * 1024 * 1024))
            .map(|i| ((i * 131 + 17) % 256) as u8)
            .collect();
        fs::write(&big_file, &big_bytes).unwrap();

        let ch_a = NearbyService::connect(&rx_peer, &cancel)
            .await
            .expect("nearby connect");
        let sas_a = ch_a.verification_code().unwrap().to_string();
        assert!(
            FileTransfer::send_async(
                &ch_a,
                "Sender",
                std::slice::from_ref(&big_file),
                None,
                &cancel,
                false
            )
            .await
            .unwrap()
        );
        assert_eq!(sas_b.lock().unwrap().as_deref(), Some(sas_a.as_str()));
        assert_eq!(sas_a.len(), 6);
        assert!(sas_a.chars().all(|c| c.is_ascii_digit()));
        assert_eq!(
            Sha256::digest(fs::read(rx_lan_dir.join("payload_5m.bin")).unwrap()),
            Sha256::digest(&big_bytes)
        );

        FolderPack::forget(std::slice::from_ref(&packed_zip), &pack_dir);
        assert!(!packed_zip.exists());
        svc_a.stop();
        svc_b.stop();
    });
}

// ============================================================================
// T4-04: LAN PhoneShare Bidirectional Upload, Preview, Range & Card Fit
// ============================================================================

#[test]
fn t4_04_phone_share_bidirectional_upload_preview_range_and_card_fit() {
    let _ro = ReadOnlyGuard::enabled();
    let _sg = SpringGlobalGuard::new();
    holm_core::ensure_rustls_provider();

    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap();

    rt.block_on(async {
        let td = TempDir::new_private("t4-04");
        let pic = td.join("pic.jpg");
        let clip = td.join("clip.mp4");
        let note = td.join("note.txt");
        let rx_dir = td.join("inbox");
        fs::create_dir_all(&rx_dir).unwrap();

        fs::write(&pic, valid_solid_jpeg(32, 32)).unwrap();
        let clip_bytes: Vec<u8> = (0..2048).map(|i| (i % 256) as u8).collect();
        fs::write(&clip, &clip_bytes).unwrap();
        fs::write(&note, b"hello-note").unwrap();

        let tx_srv = PhoneShare::start(
            &[pic, clip, note],
            IpAddr::V4(Ipv4Addr::LOCALHOST),
            PhoneShareCallbacks::default(),
        )
        .await
        .unwrap();

        let client = reqwest::Client::new();
        let port = port_from_url(tx_srv.url());
        let wrong_res = client
            .get(format!("http://127.0.0.1:{port}/wrongtoken000000/"))
            .send()
            .await
            .unwrap();
        assert!(matches!(wrong_res.status().as_u16(), 403 | 404));

        let page_res = client.get(tx_srv.url()).send().await.unwrap();
        assert_eq!(page_res.status().as_u16(), 200);
        assert!(page_res.headers().contains_key("content-security-policy"));
        assert_eq!(
            page_res
                .headers()
                .get("x-content-type-options")
                .and_then(|v| v.to_str().ok()),
            Some("nosniff")
        );

        let view_res = client
            .get(format!("{}v/0", tx_srv.url()))
            .send()
            .await
            .unwrap();
        assert_eq!(view_res.status().as_u16(), 200);
        assert_eq!(
            view_res
                .headers()
                .get("content-type")
                .and_then(|v| v.to_str().ok()),
            Some("image/jpeg")
        );
        let disp = view_res
            .headers()
            .get("content-disposition")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("");
        assert!(disp.starts_with("inline"));

        let range_res = client
            .get(format!("{}f/1", tx_srv.url()))
            .header("Range", "bytes=100-199")
            .send()
            .await
            .unwrap();
        assert_eq!(range_res.status().as_u16(), 206);
        assert_eq!(
            range_res
                .headers()
                .get("content-range")
                .and_then(|v| v.to_str().ok()),
            Some("bytes 100-199/2048")
        );
        let slice = range_res.bytes().await.unwrap();
        assert_eq!(slice.as_ref(), &clip_bytes[100..200]);
        tx_srv.stop();

        // Receive mode + quota + per-IP flood cap
        let sys = Arc::new(TestSharingSystem::with_free_bytes(Some(1024 * 1024 * 1024)));
        let rx_srv = PhoneShare::start_receiving(
            IpAddr::V4(Ipv4Addr::LOCALHOST),
            rx_dir.clone(),
            sys,
            PhoneShareCallbacks {
                ask: Some(Arc::new(|_| Box::pin(std::future::ready(true)))),
                ..Default::default()
            },
        )
        .await
        .unwrap();
        let rx_port = port_from_url(rx_srv.url());
        let base = rx_srv.url().trim_end_matches('/').to_string();

        let ask_res = client
            .post(format!("{base}/ask"))
            .header("X-Session", "phone-session-0001")
            .header("X-Name", "evil.png")
            .header("X-Count", "2")
            .header("X-Size", "1024")
            .send()
            .await
            .unwrap();
        assert_eq!(ask_res.status().as_u16(), 200);

        let r1 = client
            .post(format!("{base}/u"))
            .header("X-Session", "phone-session-0001")
            .header("X-Name", "..%2F..%2Fevil.png")
            .body(vec![1u8; 512])
            .send()
            .await
            .unwrap();
        assert_eq!(r1.status().as_u16(), 200);
        assert!(rx_dir.join("evil.png").is_file());

        let r2 = client
            .post(format!("{base}/u"))
            .header("X-Session", "phone-session-0001")
            .header("X-Name", "ok.txt")
            .body(b"ok".to_vec())
            .send()
            .await
            .unwrap();
        assert_eq!(r2.status().as_u16(), 200);
        assert_eq!(fs::read(rx_dir.join("ok.txt")).unwrap(), b"ok");

        let r3 = client
            .post(format!("{base}/u"))
            .header("X-Session", "phone-session-0001")
            .header("X-Name", "third.txt")
            .body(b"quota-exceeded".to_vec())
            .send()
            .await
            .unwrap();
        assert!(r3.status().is_client_error());

        // Hold MAX_CLIENTS_PER_IP raw TCP connections from 127.0.0.1 and verify flood cap
        let mut held = Vec::new();
        for _ in 0..PhoneShare::MAX_CLIENTS_PER_IP {
            let mut s = TcpStream::connect((Ipv4Addr::LOCALHOST, rx_port)).unwrap();
            let _ = s.write_all(b"POST /");
            held.push(s);
        }
        std::thread::sleep(Duration::from_millis(40));
        let tok = base.rsplit('/').next().unwrap();
        let extra = client
            .get(format!("http://127.0.0.1:{rx_port}/{tok}/"))
            .timeout(Duration::from_secs(2))
            .send()
            .await;
        if let Ok(resp) = extra {
            assert!(resp.status().is_client_error() || resp.status().as_u16() == 503);
        }
        drop(held);
        rx_srv.stop();
    });

    let (mut ev_loop, mut reg) = make_registry(PlatformServices::default(), AppSettings::default());
    reg.open_notch(ev_loop.session_mut()).unwrap();
    let t = ev_loop.now_s();
    invariants::check_phone_actions_fit(&mut reg, ev_loop.session_mut(), t)
        .expect("check_phone_actions_fit must pass");
}

// ============================================================================
// T4-05: Complete Friend Lifecycle: Invite, Chat, Reactions, GIF, Waves & Stream
// ============================================================================

#[test]
fn t4_05_friend_lifecycle_invite_chat_gif_wave_and_screen_stream() {
    let _ro = ReadOnlyGuard::enabled();
    let _sg = SpringGlobalGuard::new();
    let _lg = LoopbackGuard::enabled();
    holm_core::ensure_rustls_provider();

    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap();

    rt.block_on(async {
        let inbox = LoopbackInboxServer::start().await;
        let gif_bytes = build_multi_frame_gif(4, 4, 2, 60);
        let gif_cl = gif_bytes.clone();
        let gif_srv = LoopbackHttpServer::start_with_handler(move |req| {
            if req.path == "/anim.gif" {
                ScriptedResponse::ok(gif_cl.clone()).with_header("Content-Type", "image/gif")
            } else {
                ScriptedResponse::status(404)
            }
        })
        .await;

        let td = TempDir::new_private("t4-05");
        let dir_a = td.join("alice");
        let dir_b = td.join("bob");
        fs::create_dir_all(&dir_a).unwrap();
        fs::create_dir_all(&dir_b).unwrap();

        let sa = Arc::new(Mutex::new(AppSettings {
            friends_server: Some(inbox.base_url()),
            friends_relay: false,
            waves: true,
            ..Default::default()
        }));
        let sb = Arc::new(Mutex::new(AppSettings {
            friends_server: Some(inbox.base_url()),
            friends_relay: false,
            waves: true,
            ..Default::default()
        }));
        let chats_b = Arc::new(Mutex::new(ChatStore::open(Some(&dir_b.join("chats.json")))));
        let chats_b_cl = Arc::clone(&chats_b);
        let reactions_b: Arc<Mutex<Vec<(String, String)>>> = Arc::new(Mutex::new(Vec::new()));
        let react_cl = Arc::clone(&reactions_b);

        let seal_a: Arc<dyn holm_core::sharing::IdentitySeal> =
            Arc::new(UnixIdentitySeal::new(&dir_a));
        let seal_b: Arc<dyn holm_core::sharing::IdentitySeal> =
            Arc::new(UnixIdentitySeal::new(&dir_b));
        let ep = InboxEndpoints {
            default_server: inbox.base_url(),
            relay_server: inbox.base_url(),
        };

        let svc_a = FriendsService::new_with_endpoints(
            Arc::clone(&sa),
            seal_a,
            Some(dir_a.clone()),
            ep.clone(),
            true,
            FriendsCallbacks::default(),
        );
        let svc_b = FriendsService::new_with_endpoints(
            Arc::clone(&sb),
            seal_b,
            Some(dir_b.clone()),
            ep,
            true,
            FriendsCallbacks {
                on_chat_received: Some(Arc::new(move |f, id, text, sent| {
                    chats_b_cl.lock().unwrap().add(
                        &f.key,
                        FriendMessage {
                            id,
                            mine: false,
                            text: text.clone(),
                            gif: from_typed_gif_url(Some(&text)),
                            sent,
                            state: ChatState::Sent,
                            ..Default::default()
                        },
                        false,
                    );
                })),
                on_reaction_received: Some(Arc::new(move |_f, id, emoji| {
                    if let Some(e) = emoji {
                        react_cl.lock().unwrap().push((id, e));
                    }
                })),
                ..Default::default()
            },
        );
        svc_a.ensure_me().unwrap();
        svc_b.ensure_me().unwrap();
        svc_a.restart();
        svc_b.restart();

        let cancel = CancelToken::new();
        let invite = svc_a.invite_async(false, &cancel).await.unwrap();
        assert!(invite.code.starts_with("HOLM-"));
        let (_, added_a) = svc_b
            .use_invite_async(&invite.code, Duration::from_secs(5), &cancel)
            .await
            .unwrap();
        let alice_card = added_a.unwrap();

        assert!(poll_until(Duration::from_secs(5), || {
            !svc_a.friends().is_empty() && !svc_b.friends().is_empty()
        }));
        let bob_card = svc_a.friends()[0].clone();

        // Replay checks on invite & note
        svc_b.handle_note_for_test("hinv1-dup", 1, &format!("{}replayed", FriendInvite::PREFIX));
        svc_b.handle_note_for_test("wnf1-dup", 1, "wnf1 replayed");
        svc_b.handle_note_for_test("wnf1-dup", 1, "wnf1 replayed");

        // Text, reaction, GIF URL & WaveLimit
        let msg_id = new_guid_n();
        svc_a
            .send_chat_async(&bob_card, &msg_id, "Hi Bob!", Timestamp::now().as_second(), None, &cancel)
            .await
            .unwrap();
        svc_a
            .send_reaction_async(&bob_card, &msg_id, Some("❤️"), &cancel)
            .await
            .unwrap();
        assert!(svc_a.wave(&bob_card));
        assert!(
            !svc_a.wave(&bob_card),
            "second immediate wave within 30s must be blocked"
        );

        let t0 = Timestamp::from_second(1_700_000_000).unwrap();
        let mut wl = WaveLimit::with_per_hour(20);
        assert!(wl.allow("bob", t0));
        assert!(!wl.allow("bob", t0 + SignedDuration::from_secs(10)));
        for i in 1..20 {
            assert!(wl.allow(&format!("f{i}"), t0 + SignedDuration::from_secs(i as i64)));
        }
        assert!(!wl.allow("f21", t0 + SignedDuration::from_secs(25)));

        assert!(poll_until(Duration::from_secs(5), || {
            !chats_b.lock().unwrap().with(&alice_card.key).is_empty()
                && !reactions_b.lock().unwrap().is_empty()
        }));
        assert_eq!(reactions_b.lock().unwrap()[0], (msg_id, "❤️".to_string()));

        // Fetch, inspect, decode, cache & step animated GIF
        let fetched = reqwest::get(format!("{}/anim.gif", gif_srv.base_url()))
            .await
            .unwrap()
            .bytes()
            .await
            .unwrap()
            .to_vec();
        assert!(GifInspector::check(&fetched).is_some());
        let anim = Arc::new(GifDecoder::decode(&fetched, 120, 120).unwrap());
        let cache = GifCache::with_folder(td.join("gif_cache"));
        let fake_url = "https://media.giphy.com/media/t405/giphy.gif";
        let cached_path = cache.file_for(fake_url);
        fs::create_dir_all(cached_path.parent().unwrap()).unwrap();
        fs::write(&cached_path, &fetched).unwrap();
        assert_eq!(cache.load(fake_url, 120, 120).await.unwrap().frames.len(), 2);

        let mut tex = holm_ui::TextureStore::new();
        let player = GifPlayer::new(64.0, 64.0, 4.0, Color32::BLACK, Color32::WHITE);
        player.set_animation(Some(anim), 0);
        player.set_attached(true, 0);
        player.set_visible(true, 0);
        player.set_window_active(true, 0);
        let _ = player.tick(0, &mut tex);
        let _ = player.tick(80, &mut tex);

        // StreamHost + StreamProtocol + StreamViewerWindow + StreamBadge + Esc close
        let (a_stream, b_stream) = tokio::io::duplex(64 * 1024);
        let ch_host = SecureChannel::new(a_stream, &[0x42u8; 32], true, None, true).unwrap();
        let ch_view =
            Arc::new(SecureChannel::new(b_stream, &[0x42u8; 32], false, None, true).unwrap());
        let host = Arc::new(StreamHost::new());
        let host_cl = Arc::clone(&host);
        let ans_task = tokio::spawn(async move {
            let (watch, receipts) = StreamProtocol::answer_async(&ch_host, &cancel)
                .await
                .unwrap();
            if watch {
                host_cl.add("bob", "Bob", ch_host, receipts);
            }
        });
        let seen_frames: Arc<Mutex<Vec<Vec<u8>>>> = Arc::new(Mutex::new(Vec::new()));
        let seen_cl = Arc::clone(&seen_frames);
        let watch_cancel = CancelToken::new();
        let wc_cl = watch_cancel.clone();
        let watch_task = tokio::spawn(async move {
            StreamProtocol::watch_async(
                &ch_view,
                move |jpeg| {
                    seen_cl.lock().unwrap().push(jpeg.to_vec());
                },
                Duration::from_secs(3),
                &wc_cl,
            )
            .await
        });
        ans_task.await.unwrap();
        assert_eq!(host.names(), vec!["Bob".to_string()]);
        let ready_deadline = Instant::now() + Duration::from_secs(3);
        while Instant::now() < ready_deadline && (!host.has("bob") || !host.any_ready()) {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert!(
            host.has("bob") && host.any_ready(),
            "StreamHost viewer must finish PACED handshake"
        );
        host.publish(&valid_solid_jpeg(320, 240));
        let frame_deadline = Instant::now() + Duration::from_secs(3);
        while Instant::now() < frame_deadline && seen_frames.lock().unwrap().is_empty() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert!(
            !seen_frames.lock().unwrap().is_empty(),
            "viewer must receive published frame"
        );

        let (mut ev_loop, mut reg) = make_registry(PlatformServices::default(), AppSettings::default());
        reg.open_stream_viewer(ev_loop.session_mut(), "Alice")
            .unwrap();
        reg.open_stream_badge(ev_loop.session_mut()).unwrap();
        reg.stream_viewer
            .as_mut()
            .unwrap()
            .submit_frame_sync(&seen_frames.lock().unwrap()[0], &mut reg.engine, 0.1)
            .unwrap();
        {
            let v = reg.stream_viewer.as_mut().unwrap();
            v.on_key_down(KeyCode::Escape);
            let acts = v.step(&mut reg.engine, 0.2);
            assert_eq!(acts, vec![StreamViewerAction::Close]);
        }

        watch_cancel.cancel();
        let _ = watch_task.await;
        host.shutdown().await;
        svc_a.stop();
        svc_b.stop();
    });
}

// ============================================================================
// T4-06: Live FocumonLink Focus Session, Maximized Browser Auto-Hide & Sensor Override
// ============================================================================

#[test]
fn t4_06_live_focumon_link_browser_autohide_and_sensor_override() {
    let _ro = ReadOnlyGuard::enabled();
    let _sg = SpringGlobalGuard::new();
    holm_core::ensure_rustls_provider();

    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap();

    let link = FocumonLink::try_start(0).expect("FocumonLink::try_start(0)");
    let port = link.port();
    let last_status: Arc<Mutex<Option<FocumonStatus>>> = Arc::new(Mutex::new(None));
    let ls_cl = Arc::clone(&last_status);
    link.on_updated(move |st| {
        *ls_cl.lock().unwrap() = Some(st);
    });

    rt.block_on(async {
        let client = reqwest::Client::new();
        let r_no_hdr = client
            .post(format!("http://127.0.0.1:{port}/focumon"))
            .header("Origin", "chrome-extension://test")
            .body(r#"{"v":1,"phase":"focus","down":true,"seconds":1200}"#)
            .send()
            .await
            .unwrap();
        assert_eq!(r_no_hdr.status().as_u16(), 403);

        let r_bad_orig = client
            .post(format!("http://127.0.0.1:{port}/focumon"))
            .header("Origin", "https://evil.com")
            .header("X-Holm-Focumon", "1")
            .body(r#"{"v":1,"phase":"focus","down":true,"seconds":1200}"#)
            .send()
            .await
            .unwrap();
        assert_eq!(r_bad_orig.status().as_u16(), 403);

        let r_ok = client
            .post(format!("http://127.0.0.1:{port}/focumon"))
            .header("Origin", "chrome-extension://test")
            .header("X-Holm-Focumon", "1")
            .body(r#"{"v":1,"phase":"focus","down":true,"seconds":1200,"monster":"Pikachu"}"#)
            .send()
            .await
            .unwrap();
        assert_eq!(r_ok.status().as_u16(), 204);
    });

    assert!(poll_until(Duration::from_secs(2), || {
        last_status.lock().unwrap().is_some()
    }));
    let st = last_status.lock().unwrap().clone().unwrap();
    assert_eq!(st.phase, FocumonPhase::Focus);
    assert_eq!(st.monster, "Pikachu");

    let mock_fg = Arc::new(MockForegroundPlatform::default());
    let mock_sensors = Arc::new(MockSensorPlatform::default());
    let platform = PlatformServices {
        foreground: Arc::clone(&mock_fg) as _,
        sensors: Arc::clone(&mock_sensors) as _,
        ..Default::default()
    };

    let settings = AppSettings {
        focumon: true,
        hide_over_browsers: true,
        privacy: true,
        verity_in_closed_notch: false,
        animations: false,
        ..Default::default()
    };
    let (mut ev_loop, mut reg) = make_registry(platform, settings);
    reg.open_notch(ev_loop.session_mut()).unwrap();
    let t = ev_loop.now_s();

    reg.notch.as_mut().unwrap().home.focumon = Some(st.clone());
    reg.apply_notch_state(Some(ev_loop.session_mut()), false, t);
    assert_eq!(reg.state.notch_state, NotchState::Focumon);
    assert!((reg.notch.as_ref().unwrap().last_resolved.width - 190.0).abs() < 1e-3);
    assert!((reg.notch.as_ref().unwrap().last_resolved.height - 30.0).abs() < 1e-3);

    *mock_fg.window.lock().unwrap() = ForegroundWindow {
        process_name: "firefox".into(),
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

    *mock_sensors.activities.lock().unwrap() = vec![SensorActivity {
        camera: true,
        name: "OBS".into(),
        key: "obs".into(),
        since: Timestamp::now(),
    }];
    reg.notch
        .as_mut()
        .unwrap()
        .refresh_platform_once(&reg.state.settings, &reg.platform);
    reg.apply_notch_state(Some(ev_loop.session_mut()), false, t + 1.0);
    assert!(!reg.state.mini);
    assert_eq!(reg.state.notch_state, NotchState::Focumon);
    assert!((reg.notch.as_ref().unwrap().last_resolved.width - 190.0).abs() < 1e-3);
    let nodes = reg.notch.as_ref().unwrap().notify.nodes.as_ref().unwrap();
    let scene = reg.engine.scene(SurfaceRole::OverlayNotch).unwrap();
    assert!(scene.nodes.get(nodes.cam_dot).unwrap().visible);

    assert!(st.is_stale(st.received + SignedDuration::from_secs(151)));
    *mock_fg.window.lock().unwrap() = ForegroundWindow::default();
    mock_sensors.activities.lock().unwrap().clear();
    {
        let notch = reg.notch.as_mut().unwrap();
        notch.home.focumon = None;
        notch.refresh_platform_once(&reg.state.settings, &reg.platform);
    }
    reg.apply_notch_state(Some(ev_loop.session_mut()), false, t + 1.5);
    assert_eq!(reg.state.notch_state, NotchState::Idle);
    drop(link);
}

// ============================================================================
// T4-07: GitHub Release Check, SHA-256 Verification, PE Validation & OS Gating
// ============================================================================

#[test]
fn t4_07_github_release_check_sha256_pe_validation_and_os_gating() {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap();

    let v250 = VersionTuple::new(2, 5, 0, 0);
    let pe_good = PeFixtureBuilder::for_holm(v250).build();
    let pe_wrong_prod = PeFixtureBuilder::for_holm(v250)
        .product_name("Wrong")
        .build();
    let pe_wrong_ver = PeFixtureBuilder::for_holm(VersionTuple::new(2, 4, 2, 0)).build();

    let zip_good = ZipFixtureBuilder::valid_holm_zip(&pe_good);
    let zip_wrong_prod = ZipFixtureBuilder::valid_holm_zip(&pe_wrong_prod);
    let zip_wrong_ver = ZipFixtureBuilder::valid_holm_zip(&pe_wrong_ver);
    let sha_good = hex::encode(Sha256::digest(&zip_good));

    let srv = rt.block_on(async {
        let base_holder: Arc<Mutex<String>> = Arc::new(Mutex::new(String::new()));
        let bh = Arc::clone(&base_holder);
        let zg = zip_good.clone();
        let zp = zip_wrong_prod.clone();
        let zv = zip_wrong_ver.clone();
        let sg = sha_good.clone();
        let srv = LoopbackHttpServer::start_with_handler(move |req| {
            let base = bh.lock().unwrap().clone();
            match req.path.as_str() {
                "/releases/latest" => ScriptedResponse::json(
                    200,
                    serde_json::json!({
                        "tag_name": "v2.5.0",
                        "draft": false,
                        "prerelease": false,
                        "html_url": format!("{base}/releases/tag/v2.5.0"),
                        "assets": [{
                            "name": "Holm-2.5.0-win-x64.zip",
                            "browser_download_url": format!("{base}/releases/download/v2.5.0/Holm-2.5.0-win-x64.zip"),
                            "size": zg.len(),
                            "state": "uploaded",
                            "digest": format!("sha256:{sg}")
                        }]
                    })
                    .to_string(),
                ),
                "/releases/download/v2.5.0/Holm-2.5.0-win-x64.zip" => {
                    ScriptedResponse::ok(zg.clone()).with_header("Content-Type", "application/zip")
                }
                "/releases/download/v2.5.0/wrong_prod.zip" => {
                    ScriptedResponse::ok(zp.clone()).with_header("Content-Type", "application/zip")
                }
                "/releases/download/v2.5.0/wrong_ver.zip" => {
                    ScriptedResponse::ok(zv.clone()).with_header("Content-Type", "application/zip")
                }
                _ => ScriptedResponse::status(404),
            }
        })
        .await;
        *base_holder.lock().unwrap() = srv.base_url();
        srv
    });

    let upd = UpdateService::with_endpoints(srv.base_url(), srv.url("/releases/latest"));
    let rel = rt
        .block_on(upd.check_async(&VersionTuple::new(2, 4, 2, 0)))
        .expect("check_async")
        .expect("newer release found");
    assert_eq!(rel.version, v250);

    let td = TempDir::new_private("t4-07");
    let stage = td.join("stage_dl");
    fs::create_dir_all(&stage).unwrap();
    let exe_out = rt
        .block_on(upd.download_async(&rel, &stage, None))
        .expect("valid download must succeed");
    assert!(exe_out.is_file());

    let mut bad_sha = rel.clone();
    bad_sha.sha256 = "0".repeat(64);
    assert!(
        rt.block_on(upd.download_async(&bad_sha, &td.join("stage_bad_sha"), None))
            .is_err()
    );

    let mut bad_prod_rel = rel.clone();
    bad_prod_rel.download_url = srv.url("/releases/download/v2.5.0/wrong_prod.zip");
    bad_prod_rel.sha256 = hex::encode(Sha256::digest(&zip_wrong_prod));
    assert!(
        rt.block_on(upd.download_async(&bad_prod_rel, &td.join("stage_bad_prod"), None))
            .is_err()
    );

    let mut bad_ver_rel = rel.clone();
    bad_ver_rel.download_url = srv.url("/releases/download/v2.5.0/wrong_ver.zip");
    bad_ver_rel.sha256 = hex::encode(Sha256::digest(&zip_wrong_ver));
    assert!(
        rt.block_on(upd.download_async(&bad_ver_rel, &td.join("stage_bad_ver"), None))
            .is_err()
    );

    #[cfg(target_os = "windows")]
    {
        assert!(UpdatesPageController::installs_itself());
        assert!(UpdateInstaller::unavailable_reason().is_none());
    }
    #[cfg(not(target_os = "windows"))]
    {
        assert!(!UpdatesPageController::installs_itself());
        assert!(UpdateInstaller::unavailable_reason().is_some());
    }

    let running_exe = td.join("Holm.exe");
    fs::write(&running_exe, &pe_wrong_ver).unwrap();
    let plan = UpdateInstaller::create_plan(
        &running_exe,
        &exe_out,
        &v250,
        9999,
        1,
        td.join("plan_work").as_path(),
        false,
    )
    .expect("create_plan on valid staged exe");
    assert!(std::path::Path::new(&plan.source_path).is_file());
    assert!(
        UpdateInstaller::create_plan(
            &running_exe,
            &exe_out,
            &VersionTuple::new(9, 9, 9, 9),
            9999,
            1,
            td.join("plan_bad").as_path(),
            false,
        )
        .is_err()
    );
}

// ============================================================================
// T4-08: Malformed GIF Storm, Pixel Bomb Resilience & Cache Bounds
// ============================================================================

#[test]
fn t4_08_malformed_gif_storm_and_pixel_bomb_resilience() {
    let _ro = ReadOnlyGuard::enabled();
    let _sg = SpringGlobalGuard::new();
    let crypto_v = load_golden_crypto();
    let gif_v = &crypto_v["gif"];

    // 1. All golden rejected GIF vectors fail cleanly
    for case in gif_v["rejected"].as_array().unwrap() {
        let name = case["name"].as_str().unwrap();
        let bytes = hex::decode(case["hex"].as_str().unwrap()).unwrap();
        assert!(GifInspector::check(&bytes).is_none(), "{name} check");
        assert!(GifDecoder::decode(&bytes, 320, 120).is_none(), "{name} decode");
    }

    // (a) Truncated LZW GIF
    let mut trunc = build_multi_frame_gif(4, 4, 2, 50);
    trunc.truncate(24);
    assert!(GifInspector::check(&trunc).is_none());
    assert!(GifDecoder::decode(&trunc, 120, 120).is_none());

    // (b) 65535x65535 logical screen GIF
    let mut bomb_dim = minimal_1x1_gif(1, 2, 3);
    bomb_dim[6] = 0xFF;
    bomb_dim[7] = 0xFF;
    bomb_dim[8] = 0xFF;
    bomb_dim[9] = 0xFF;
    assert!(GifInspector::check(&bomb_dim).is_none());
    assert!(GifDecoder::decode(&bomb_dim, 120, 120).is_none());

    // (c) 2500-frame GIF capped/rejected cleanly without panic
    let many_frames = build_multi_frame_gif(2, 2, 2500, 20);
    if let Some(insp) = GifInspector::check(&many_frames) {
        assert!(insp.frames <= GifInspector::MAX_FRAMES);
    }

    // (d) >120M pixel-work GIF trimmed below budget cleanly, and >MAX_SIDE rejected before alloc
    let big_work = build_multi_frame_gif(2048, 2048, 30, 30);
    if let Some(insp) = GifInspector::check(&big_work) {
        assert!(insp.frames < 30);
        assert!(
            (insp.width as u64) * (insp.height as u64) * (insp.frames as u64)
                <= GifInspector::MAX_WORK + (2048 * 2048)
        );
    }
    let over_side = build_multi_frame_gif(4096, 4096, 1, 30);
    assert!(GifInspector::check(&over_side).is_none());
    assert!(GifDecoder::decode(&over_side, 120, 120).is_none());

    // (e) >8 MiB / oversized PNG cover rejected by holm_ui::decode_cover
    let mut padded_png = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    padded_png.resize(8 * 1024 * 1024 + 64, 0);
    assert!(decode_cover(&padded_png).is_none());
    let wide_rgba = vec![200u8; 8200 * 4];
    let wide_png = encode_rgba_png_bytes(8200, 1, &wide_rgba);
    assert!(decode_cover(&wide_png).is_none());

    // (f) 10000x10000 JPEG rejected by decode_bounded_jpeg & StreamViewerWindow::submit_frame_sync
    let huge_jpeg = jpeg_with_sof0_dimensions(10_000, 10_000);
    assert!(decode_bounded_jpeg(&huge_jpeg).is_err());
    let (mut ev_loop, mut reg) = make_registry(PlatformServices::default(), AppSettings::default());
    reg.open_stream_viewer(ev_loop.session_mut(), "Peer")
        .unwrap();
    assert!(
        reg.stream_viewer
            .as_mut()
            .unwrap()
            .submit_frame_sync(&huge_jpeg, &mut reg.engine, 0.1)
            .is_err()
    );

    // 2. GifCache constants & release_decoded on Hub close
    assert_eq!(GifCache::KEEP_FILES, 150);
    assert_eq!(GifCache::KEEP_DECODED, 24);
    assert_eq!(GifCache::KEEP_BYTES, 96 * 1024 * 1024);

    let td = TempDir::new_private("t4-08");
    let cache = GifCache::with_folder(td.join("gifs"));
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let sample = minimal_1x1_gif(20, 40, 60);
    let url = "https://media.giphy.com/media/cachetest/giphy.gif";
    let path = cache.file_for(url);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, &sample).unwrap();
    assert!(rt.block_on(cache.load(url, 64, 64)).is_some());
    reg.open_settings(ev_loop.session_mut(), Some("design"))
        .unwrap();
    reg.close_surface(ev_loop.session_mut(), SurfaceRole::HubWindow);
    cache.release_decoded();
}

// ============================================================================
// T4-09: Multi-Design & Instrument Layout Parity Across All 24 Built-In Designs
// ============================================================================

#[test]
fn t4_09_multi_design_and_instrument_layout_parity_all_25_designs() {
    let _ro = ReadOnlyGuard::enabled();
    let _sg = SpringGlobalGuard::new();

    let built_in = Designs::built_in();
    assert_eq!(built_in.len(), 25);
    for d in built_in {
        assert!(
            Designs::contrast(d.ink, d.panel) >= 2.5,
            "design {} failed contrast",
            d.id
        );
        let look = Look::from_design(d.clone());
        let theme = HubTheme::from_look(look);
        assert_ne!(theme.look.current.ink, theme.look.current.panel);
    }

    let sample_ids = [
        "classic",
        "instrument",
        "liquid",
        "aero",
        "dotmatrix",
        "blueprint",
        "marginnotes",
        "commanddeck",
        "paper",
        "retro98",
        "matcha",
    ];
    for id in sample_ids {
        let settings = AppSettings {
            design: id.to_string(),
            animations: false,
            ..Default::default()
        };
        let (mut ev_loop, mut reg) = make_registry(PlatformServices::default(), settings);
        reg.open_notch(ev_loop.session_mut()).unwrap();
        reg.open_settings(ev_loop.session_mut(), Some("design"))
            .unwrap();
        let t = ev_loop.now_s();
        reg.step_frame_with_session(Some(ev_loop.session_mut()), t + 0.05);

        let notch_png = {
            let surf = reg.engine.surfaces.get_mut(&SurfaceRole::OverlayNotch).unwrap();
            let nw = surf.width.max(1);
            let nh = surf.height.max(1);
            let list = surf.scene.paint(&mut reg.engine.text_engine);
            CpuRenderer::render_offscreen_png(
                &list,
                &reg.engine.text_engine.atlas,
                &reg.engine.textures,
                nw,
                nh,
                2.0,
            )
            .unwrap()
        };
        assert!(!notch_png.is_empty(), "{id} closed notch render failed");

        let hub_png = {
            let surf = reg.engine.surfaces.get_mut(&SurfaceRole::HubWindow).unwrap();
            let hw = surf.width.max(1);
            let hh = surf.height.max(1);
            let list = surf.scene.paint(&mut reg.engine.text_engine);
            CpuRenderer::render_offscreen_png(
                &list,
                &reg.engine.text_engine.atlas,
                &reg.engine.textures,
                hw,
                hh,
                2.0,
            )
            .unwrap()
        };
        assert!(!hub_png.is_empty(), "{id} hub render failed");
    }

    WgpuRenderer::validate_wgsl_shaders().expect("WGSL shaders must validate");
    for id in ["classic", "instrument"] {
        let settings = AppSettings {
            design: id.to_string(),
            animations: false,
            ..Default::default()
        };
        let (mut ev_loop, mut reg) = make_registry(PlatformServices::default(), settings);
        reg.open_notch(ev_loop.session_mut()).unwrap();
        let t = ev_loop.now_s();
        reg.step_frame_with_session(Some(ev_loop.session_mut()), t + 0.05);

        let (w, h, list) = {
            let surf = reg.engine.surfaces.get_mut(&SurfaceRole::OverlayNotch).unwrap();
            let w = 560u32;
            let h = 220u32;
            surf.scene
                .layout(w as f32, h as f32, &mut reg.engine.text_engine);
            let list = surf.scene.paint(&mut reg.engine.text_engine);
            (w, h, list)
        };
        let mut cpu = CpuRenderer::new(NativeWindow::Headless, w, h, 2.0);
        cpu.render_to_pixmap(&list, &reg.engine.text_engine.atlas, &reg.engine.textures);

        match WgpuRenderer::new_offscreen(w, h, 2.0) {
            Ok(mut gpu) => {
                let (gw, gh, gpu_rgba) = gpu
                    .render_offscreen_to_rgba(
                        &list,
                        &reg.engine.text_engine.atlas,
                        &reg.engine.textures,
                    )
                    .unwrap();
                assert_eq!((gw, gh), (w * 2, h * 2));
                let share = pixel_diff_share_premul(cpu.pixmap().data(), &gpu_rgba, 24);
                assert!(share <= 0.01, "{id} GPU vs CPU diff share {share:.4}");
            }
            Err(RenderError::NoHardwareAdapter) => {
                let active = ActiveRenderer::new_for_window(
                    RenderBackend::AutoGpuWithCpuFallback,
                    NativeWindow::Headless,
                    w,
                    h,
                    2.0,
                )
                .expect("CPU fallback must succeed");
                assert!(!active.is_gpu());
            }
            Err(e) => panic!("unexpected wgpu error: {e}"),
        }
    }
}

// ============================================================================
// T4-10: Cross-OS Visual Parity + Linux Footprint Benchmark
// ============================================================================

#[test]
fn t4_10_cross_os_visual_parity_and_linux_footprint_benchmark() {
    let _ro = ReadOnlyGuard::new(false);
    let env_cpu = IsolatedHolmEnv::new("t4-10-cpu");
    let env_gpu = IsolatedHolmEnv::new("t4-10-gpu");
    let pair_dir = TempDir::new("t4-10-pair");
    let st_cpu = pair_dir.join("selftest-CPU");
    let st_gpu = pair_dir.join("selftest-GPU");
    let cmp_out = pair_dir.join("cmp-out");

    let out_cpu = env_cpu
        .command_headless(holm_app_binary())
        .env("HOLM_SELFTEST", &st_cpu)
        .env("HOLM_CPU", "1")
        .output()
        .expect("CPU selftest");
    assert!(out_cpu.status.success());

    let out_gpu = env_gpu
        .command_headless(holm_app_binary())
        .env("HOLM_SELFTEST", &st_gpu)
        .env("HOLM_GPU", "1")
        .output()
        .expect("GPU selftest");
    assert!(out_gpu.status.success());

    assert_eq!(read_png_rgba(&st_cpu.join("closed.png")).0, 1120);
    assert_eq!(read_png_rgba(&st_cpu.join("closed.png")).1, 74);
    assert_eq!(read_png_rgba(&st_gpu.join("closed.png")).0, 1120);
    assert_eq!(read_png_rgba(&st_gpu.join("closed.png")).1, 74);
    assert!(st_cpu.join("report.txt").is_file());
    assert!(st_gpu.join("report.txt").is_file());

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

        if XvfbDisplay::is_available() {
            let bench_env = IsolatedHolmEnv::new("t4-10-bench");
            let bench_dir = TempDir::new("t4-10-bench-out");
            let json_out = bench_dir.join("footprint.json");
            let md_out = bench_dir.join("footprint.md");
            let release_bin = workspace_root().join("target/release/holm-app");
            let (target_bin, budget_mb) = if release_bin.is_file() {
                (release_bin, 51.0)
            } else {
                (holm_app_binary().to_path_buf(), 100.0)
            };

            let out = std::process::Command::new("bash")
                .current_dir(workspace_root())
                .env("PYTHONDONTWRITEBYTECODE", "1")
                .arg("tools/measure-footprint.sh")
                .arg("--bin")
                .arg(&target_bin)
                .args(["--cpu", "--warmup", "1", "--sample", "2", "--rounds", "1"])
                .arg("--env")
                .arg(format!("XDG_RUNTIME_DIR={}", bench_env.runtime_dir.display()))
                .arg("--json")
                .arg(&json_out)
                .arg("--markdown")
                .arg(&md_out)
                .output()
                .expect("run tools/measure-footprint.sh");
            assert!(
                out.status.success(),
                "measure-footprint.sh failed: {}\n{}",
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            );
            let parsed: serde_json::Value =
                serde_json::from_str(&fs::read_to_string(&json_out).unwrap()).unwrap();
            let row = &parsed["results"][0];
            assert!(row["binary_mb"].as_f64().is_some());
            assert!(row["rss_mb"].as_f64().is_some());
            assert!(row["threads"].as_u64().unwrap_or(0) >= 1);
            let priv_mb = row["private_mb"].as_f64().expect("private_mb");
            assert!(
                priv_mb < budget_mb,
                "idle private_mb {priv_mb:.1} MB exceeded {budget_mb:.1} MB budget"
            );
            assert!(!fs::read_to_string(&md_out).unwrap().is_empty());
        }
    }
}

// ============================================================================
// T4-11: Cloud Account Vault E2EE Sync, Conflict Retry & Clean Account Wipe
// ============================================================================

#[test]
fn t4_11_cloud_account_vault_e2ee_sync_conflict_retry_and_wipe() {
    let _ro = ReadOnlyGuard::new(false);
    let _lg = LoopbackGuard::enabled();
    let td = TempDir::new_private("t4-11");

    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap();

    rt.block_on(async {
        let fb = LoopbackFirebaseServer::start().await;
        let inbox = LoopbackInboxServer::start().await;

        let dev1 = td.join("dev1");
        let dev2 = td.join("dev2");
        fs::create_dir_all(&dev1).unwrap();
        fs::create_dir_all(&dev2).unwrap();

        let s1 = Arc::new(Mutex::new(AppSettings {
            friends_server: Some(inbox.base_url()),
            friends_relay: false,
            clock_style: "mono".into(),
            clock_color: "#30D158".into(),
            profile_name: Some("Léna".into()),
            ..Default::default()
        }));
        let a1 = Arc::new(Mutex::new(AchievementBook::new(Some(dev1.join("ach.json")))));
        let _ = a1.lock().unwrap().add(AchievementBook::NOTES, 4);
        let seal1: Arc<dyn holm_core::sharing::IdentitySeal> =
            Arc::new(UnixIdentitySeal::new(&dev1));
        let ep = InboxEndpoints {
            default_server: inbox.base_url(),
            relay_server: inbox.base_url(),
        };
        let f1 = FriendsService::new_with_endpoints(
            Arc::clone(&s1),
            Arc::clone(&seal1),
            Some(dev1.clone()),
            ep.clone(),
            true,
            FriendsCallbacks::default(),
        );
        f1.ensure_me().unwrap();
        let peer_friend = Friend {
            // Since 2.9.2 friends sync keeps only real P-256 friend keys.
            key: holm_core::sharing::crypto::base64url_encode(
                &holm_core::sharing::crypto::export_p256_spki_der(
                    &holm_core::sharing::crypto::generate_p256_keypair().unwrap(),
                )
                .unwrap(),
            ),
            name: "Peer11".into(),
            topic: "peer-topic-11".into(),
            server: Some(inbox.base_url()),
            ..Default::default()
        };
        f1.replace_friends(vec![peer_friend]);

        let fb1 = FirebaseClient::with_endpoints_for_tests(
            "api-key",
            "proj-id",
            fb.endpoints(),
            true,
        )
        .unwrap();
        let acct1 = AccountService::new(
            Arc::clone(&s1),
            Arc::clone(&a1),
            f1.clone(),
            seal1,
            dev1.clone(),
            AccountCallbacks::default(),
            Some(fb1),
        )
        .unwrap();

        acct1
            .sign_up_async("  Léna@Example.COM ", "e\u{0301}Pass!123")
            .await
            .expect("sign_up_async NFD");
        acct1.sync_async().await;
        assert!(acct1.problem().is_none());

        for req in fb.recorded_requests() {
            let body = String::from_utf8_lossy(&req.body);
            assert!(!body.contains("e\u{0301}Pass!123") && !body.contains("éPass!123"));
        }

        let acc1_path = dev1.join("account.json");
        assert!(acc1_path.is_file());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                fs::metadata(&acc1_path).unwrap().permissions().mode() & 0o777,
                0o600
            );
        }

        let s2 = Arc::new(Mutex::new(AppSettings {
            friends_server: Some(inbox.base_url()),
            friends_relay: false,
            ..Default::default()
        }));
        let a2 = Arc::new(Mutex::new(AchievementBook::new(Some(dev2.join("ach.json")))));
        let seal2: Arc<dyn holm_core::sharing::IdentitySeal> =
            Arc::new(UnixIdentitySeal::new(&dev2));
        let f2 = FriendsService::new_with_endpoints(
            Arc::clone(&s2),
            Arc::clone(&seal2),
            Some(dev2.clone()),
            ep,
            true,
            FriendsCallbacks::default(),
        );
        let fb2 = FirebaseClient::with_endpoints_for_tests(
            "api-key",
            "proj-id",
            fb.endpoints(),
            true,
        )
        .unwrap();
        let acct2 = AccountService::new(
            Arc::clone(&s2),
            Arc::clone(&a2),
            f2.clone(),
            seal2,
            dev2.clone(),
            AccountCallbacks::default(),
            Some(fb2),
        )
        .unwrap();

        acct2
            .sign_in_async("léna@example.com", "éPass!123")
            .await
            .expect("sign_in_async NFC");
        acct2.sync_async().await;
        assert!(acct2.problem().is_none());
        assert_eq!(s2.lock().unwrap().clock_style, "mono");
        assert_eq!(s2.lock().unwrap().clock_color, "#30D158");
        assert_eq!(s2.lock().unwrap().profile_name.as_deref(), Some("Léna"));
        assert_eq!(a2.lock().unwrap().value(AchievementBook::NOTES), 4);
        assert_eq!(f2.friends().len(), 1);

        // Verify all 5 E2EE sections stored as v1. blobs
        let uid = AccountFile::load(&acc1_path).uid.unwrap();
        for sec in ["identity", "friends", "profile", "settings", "achievements"] {
            let fields = fb
                .doc_fields(&format!("users/{uid}/sync/{sec}"))
                .expect("section doc exists");
            assert!(fields["data"].starts_with("v1."));
        }

        // Inject precondition conflict & offline mutation -> retries & converges
        fb.set_fail_patch_precondition_count(1);
        s1.lock().unwrap().bounce_level = 1.6;
        acct1.on_local_change();
        acct1.sync_async().await;
        acct2.sync_async().await;
        assert!((s2.lock().unwrap().bounce_level - 1.6).abs() < 1e-6);

        // sign_out + delete_async wipes local account.json & remote docs
        acct2.sign_out();
        assert!(!dev2.join("account.json").exists());
        acct1.delete_async().await.expect("delete_async");
        assert!(!acc1_path.exists());
        assert!(fb.doc_fields(&format!("users/{uid}")).is_none());
        f1.stop();
        f2.stop();
    });
}

// ============================================================================
// T4-12: Full Productivity Suite (Notes, Reminders, Calculator, Clipboard, AI, Verity)
// ============================================================================

#[test]
fn t4_12_e2e_productivity_suite_notes_reminders_calc_clipboard_ai_verity() {
    let _ro = ReadOnlyGuard::new(false);
    let _sg = SpringGlobalGuard::new();

    let td = TempDir::new_private("t4-12");
    let data_dir = td.join("holm_data");
    let _eg = EnvVarGuard::with_holm_data(&data_dir);
    let claude_dir = td.join("claude");
    let codex_dir = td.join("codex");
    SecurityGuards::ensure_private_directory(&data_dir).unwrap();
    fs::create_dir_all(claude_dir.join("projects/p1")).unwrap();
    fs::create_dir_all(codex_dir.join("sessions/2026/12/01")).unwrap();

    let now = Timestamp::now();
    let secret_prompt_marker = "SECRET_PROMPT_NEVER_LOG_T412";
    fs::write(
        claude_dir.join("projects/p1/s1.jsonl"),
        format!(
            "{{\"timestamp\":\"{now}\",\"type\":\"assistant\",\"content\":\"{secret_prompt_marker}\",\"message\":{{\"usage\":{{\"input_tokens\":800,\"output_tokens\":200,\"cache_creation_input_tokens\":0,\"cache_read_input_tokens\":0}}}}}}\n"
        ),
    )
    .unwrap();
    fs::write(
        codex_dir.join("sessions/2026/12/01/rollout-2026-12-01.jsonl"),
        format!(
            "{{\"timestamp\":\"{now}\",\"type\":\"event_msg\",\"payload\":{{\"type\":\"token_count\",\"info\":{{\"total_token_usage\":{{\"total_tokens\":1200}}}},\"rate_limits\":{{\"primary\":{{\"used_percent\":30.0,\"window_minutes\":300}},\"secondary\":{{\"used_percent\":10.0,\"window_minutes\":10080}}}}}}}}\n"
        ),
    )
    .unwrap();

    let (driver, host_clip) = CustomClipboardDriver::new();
    let mut ev_loop = HostEventLoop::new(Box::new(driver));
    let dispatcher = Arc::new(AppUiDispatcher::new(
        std::thread::current().id(),
        ev_loop.wake_queue(),
        ev_loop.waker(),
    ));

    let settings = AppSettings {
        animations: true,
        show_verity: true,
        clipboard_history: true,
        ai_usage: true,
        ai_rings: true,
        notes: true,
        reminders: true,
        calculator: true,
        ..Default::default()
    };
    let mut reg = WindowRegistry::new(
        RenderBackend::ForceCpu,
        PlatformServices::default(),
        dispatcher,
        settings,
        0,
    );
    reg.set_backend_kind(HostBackendKind::Headless);
    let ach = Arc::new(Mutex::new(AchievementBook::new(Some(
        data_dir.join("achievements.json"),
    ))));
    reg.set_achievements(Arc::clone(&ach));
    reg.open_notch(ev_loop.session_mut()).unwrap();
    let mut t = ev_loop.now_s();

    // 1. Notes: begin_typing -> set_keyboard(true) -> Esc closes & saves "Project Holm notes"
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
            ActiveTool::Notes,
            now,
            t,
        );
        assert!(reg.state.typing);
        notch.tools.on_notes_changed(
            &mut reg.engine.motion,
            &mut reg.state.settings,
            "Project Holm notes",
            t,
        );
        assert!(
            notch
                .tools
                .save_notes(&mut reg.engine.motion, &mut reg.state.settings, t)
        );
    }
    reg.apply_notch_state(Some(ev_loop.session_mut()), false, t);
    reg.handle_event(
        ev_loop.session_mut(),
        HostEvent::KeyDown {
            role: SurfaceRole::OverlayNotch,
            key: KeyCode::Escape,
            modifiers: Default::default(),
        },
        t + 0.05,
    );
    assert!(!reg.state.typing);
    assert_eq!(
        Notepad::clamp(&reg.state.settings.note_text),
        "Project Holm notes"
    );
    reg.state.settings.save_in(&data_dir);
    assert_eq!(
        AppSettings::load_in(&data_dir).note_text,
        "Project Holm notes"
    );

    // 2. Calculator: "50 + 15%" -> copy "57.5" -> ClipboardHistory
    let mut history = ClipboardHistory::new();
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
            ActiveTool::Calculator,
            now,
            t + 0.1,
        );
        let surf = reg
            .engine
            .surfaces
            .get_mut(&SurfaceRole::OverlayNotch)
            .unwrap();
        notch
            .tools
            .on_calc_input_changed(&mut surf.scene, &reg.state.look, "50 + 15%");
        let clip = ev_loop.session_mut().clipboard();
        assert!(
            notch
                .tools
                .copy_calc_result(&mut surf.scene, &reg.state.look, clip)
        );
        let txt = host_clip.read_text().unwrap();
        assert_eq!(txt, "57.5");
        let _ = history.add(ClipEntry::text(&txt, Timestamp::now()));
        notch.tools.record_clipboard_text(
            &mut surf.scene,
            &reg.state.look,
            &txt,
            ClipPrivacy::Keep,
            Timestamp::now(),
        );
        notch.tools.show_tool(
            &mut reg.engine,
            &mut reg.state,
            &mut notch.motion,
            &reg.platform,
            &mut *reg.sharing,
            &notch.ai_wings,
            &mut Some(ev_loop.session_mut()),
            ActiveTool::None,
            now,
            t + 0.15,
        );
    }
    assert_eq!(host_clip.read_text().as_deref(), Some("57.5"));
    assert_eq!(history.items()[0].text.as_deref(), Some("57.5"));

    // 3. Reminders: add & verify scrolling invariant
    {
        let notch = reg.notch.as_mut().unwrap();
        let surf = reg
            .engine
            .surfaces
            .get_mut(&SurfaceRole::OverlayNotch)
            .unwrap();
        notch.tools.add_reminder(
            &mut surf.scene,
            &mut reg.state.settings,
            &reg.state.look,
            "in 2 hours water plants",
            now,
        );
    }
    invariants::check_reminder_list_scrolls(&mut reg, ev_loop.session_mut(), t + 0.2)
        .expect("check_reminder_list_scrolls");

    // 4. AI Usage & privacy hygiene check
    let claude_snap = AiUsage::read_claude_code(&claude_dir, now).unwrap();
    let codex_snap = AiUsage::read_codex(&codex_dir, now).unwrap();
    assert!(claude_snap.tokens_in_window >= 1000);
    assert!(codex_snap.tokens_in_window >= 1200);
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
            t + 0.3,
        );
        notch.tools.show_tool(
            &mut reg.engine,
            &mut reg.state,
            &mut notch.motion,
            &reg.platform,
            &mut *reg.sharing,
            &notch.ai_wings,
            &mut Some(ev_loop.session_mut()),
            ActiveTool::None,
            now,
            t + 0.35,
        );
    }
    let diag_dir = td.path().join("diag_check");
    Diag::write_in(&diag_dir, "diag.log", "t4-12 usage probe");
    let diag_out = diag_dir.join("diag.log");
    assert!(diag_out.is_file());
    assert!(
        !fs::read_to_string(&diag_out)
            .unwrap()
            .contains(secret_prompt_marker)
    );

    // 5. Verity achievement (earned when she is switched on, C# `SwitchVerity`), pet/eat + placement invariant
    {
        let notch = reg.notch.as_mut().unwrap();
        assert_eq!(ach.lock().unwrap().value(AchievementBook::VERITY), 0);
        reg.state.settings.show_verity = false;
        notch.apply_saved_settings(&mut reg.engine, &mut reg.state, &reg.platform, &mut *reg.sharing, &mut Some(ev_loop.session_mut()), 0, t + 0.36);
        reg.state.settings.show_verity = true;
        notch.apply_saved_settings(&mut reg.engine, &mut reg.state, &reg.platform, &mut *reg.sharing, &mut Some(ev_loop.session_mut()), 0, t + 0.37);
        notch.verity.petted_flag.store(true, Ordering::Release);
        notch.verity.ate_flag.store(true, Ordering::Release);
        notch.hovered = true;
    }
    t += 0.4;
    reg.apply_notch_state(Some(ev_loop.session_mut()), false, t);
    for _ in 0..30 {
        t += 1.0 / 60.0;
        reg.step_frame_with_session(Some(ev_loop.session_mut()), t);
    }
    assert!(ach.lock().unwrap().value(AchievementBook::VERITY) >= 1);
    assert!(reg.state.settings.verity_fed_at.is_some(), "feeding Verity must be remembered");
    invariants::check_verity_placement(&mut reg, ev_loop.session_mut(), t + 0.1, |_, _| Ok(()))
        .expect("check_verity_placement must pass");
}

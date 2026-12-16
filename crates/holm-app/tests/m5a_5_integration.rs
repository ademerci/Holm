//! End-to-end integration tests for Milestone M5a-5 (`HOLM_SELFTEST`, 11 invariants,
//! Scale-2x/3x/1x PNG renders, `report.txt`, and read-only `HOLM_DATA` isolation).

use std::path::Path;
use std::process::ExitCode;
use std::sync::{Arc, Mutex};

use holm_app::host::headless::HeadlessHostDriver;
use holm_app::host::{HostBackendKind, HostEventLoop};
use holm_app::program::{CliArgs, resolve_render_backend};
use holm_app::selftest;
use holm_app::selftest::invariants;
use holm_app::state::NotchState;
use holm_app::windows::notch::notify_center::Inbox;
use holm_app::windows::settings::normalize_hub_page;
use holm_app::windows::{AppUiDispatcher, WindowRegistry};
use holm_core::settings::AppSettings;
use holm_platform::{NotificationSnapshot, PlatformServices, SystemNotification};
use holm_ui::display_list::{Brush, Color32};
use holm_ui::{NodeKind, RenderBackend, SurfaceRole};
use jiff::{SignedDuration, Timestamp};
use taffy::prelude::*;
use tempfile::TempDir;

/// Serializes tests that touch process-global `AppSettings::set_read_only` / env vars.
static SELFTEST_LOCK: Mutex<()> = Mutex::new(());

fn make_headless_setup() -> (HostEventLoop, WindowRegistry) {
    let ev_loop = HostEventLoop::new(Box::new(HeadlessHostDriver::new()));
    let dispatcher = Arc::new(AppUiDispatcher::new(
        std::thread::current().id(),
        ev_loop.wake_queue(),
        ev_loop.waker(),
    ));
    let platform = PlatformServices::default();
    let settings = AppSettings::default();
    let mut registry = WindowRegistry::new(
        RenderBackend::ForceCpu,
        platform,
        dispatcher,
        settings,
        0,
    );
    registry.set_backend_kind(HostBackendKind::Headless);
    (ev_loop, registry)
}

fn png_dims(path: &Path) -> (u32, u32) {
    let img = image::ImageReader::open(path)
        .unwrap_or_else(|e| panic!("open {}: {e}", path.display()))
        .decode()
        .unwrap_or_else(|e| panic!("decode {}: {e}", path.display()))
        .to_rgba8();
    img.dimensions()
}

#[test]
fn selftest_end_to_end_generates_all_pngs_report_and_passes_all_invariants() {
    let _guard = SELFTEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let temp = TempDir::new().unwrap();
    let out_dir = temp.path().join("selftest-out");

    AppSettings::set_read_only(false);
    let (mut ev_loop, mut registry) = make_headless_setup();
    let report = selftest::run_with_result(&mut ev_loop, &mut registry, &out_dir, Some("general"))
        .expect("selftest::run_with_result should succeed");

    assert!(AppSettings::is_read_only());
    assert!(report.report_path.is_file());

    let expected_files = [
        "closed.png",
        "open.png",
        "verity-open.png",
        "verity-open-music.png",
        "beam.png",
        "notification-badges.png",
        "ai-launcher-icons.png",
        "verity.png",
        "verity-moves.png",
        "account.png",
        "hub.png",
        "report.txt",
    ];
    for name in expected_files {
        let p = out_dir.join(name);
        assert!(p.is_file(), "missing expected output {}", p.display());
        assert!(
            std::fs::metadata(&p).unwrap().len() > 0,
            "empty output {}",
            p.display()
        );
    }

    // Scale 2x notch captures: 560 * 2 = 1120px wide
    assert_eq!(png_dims(&out_dir.join("closed.png")), (1120, 74));
    for name in [
        "closed.png",
        "open.png",
        "verity-open.png",
        "verity-open-music.png",
        "beam.png",
    ] {
        let (w, h) = png_dims(&out_dir.join(name));
        assert_eq!(w, 1120, "{name} expected 1120px width, got {w}");
        assert!(h > 0, "{name} expected non-zero height");
    }

    // Scale 3x strips
    assert_eq!(png_dims(&out_dir.join("notification-badges.png")), (708, 60));
    assert_eq!(png_dims(&out_dir.join("ai-launcher-icons.png")), (348, 60));
    // First AI tile (20x20 rounded 5.6 at 3x = 60x60) must have opaque white backing pixels
    {
        let ai_img = image::ImageReader::open(out_dir.join("ai-launcher-icons.png"))
            .unwrap()
            .decode()
            .unwrap()
            .to_rgba8();
        let px = ai_img.get_pixel(6, 6);
        assert_eq!(
            px.0,
            [255, 255, 255, 255],
            "ai-launcher-icons.png tile backing should be opaque white"
        );
    }
    assert_eq!(png_dims(&out_dir.join("verity.png")), (2034, 288));
    assert_eq!(png_dims(&out_dir.join("verity-moves.png")), (1836, 192));

    // Opaque black strip backgrounds for verity.png and verity-moves.png
    for name in ["verity.png", "verity-moves.png"] {
        let img = image::ImageReader::open(out_dir.join(name))
            .unwrap()
            .decode()
            .unwrap()
            .to_rgba8();
        let px = img.get_pixel(0, 0);
        assert_eq!(px.0, [0, 0, 0, 255], "{name} top-left pixel should be opaque black");
    }

    // Scale 1x Hub pages
    for name in ["account.png", "hub.png"] {
        let (w, h) = png_dims(&out_dir.join(name));
        assert_eq!(w, 980, "{name} expected 980px width");
        assert!((520..=740).contains(&h), "{name} unexpected height {h}");
    }

    // Corner alpha checks
    let corners = invariants::verify_png_corners(&out_dir.join("closed.png"), &out_dir.join("open.png"))
        .expect("corner alpha invariants should pass");
    assert!(corners.contains("(5,2)=0,"));

    // report.txt key parity
    let report_disk = std::fs::read_to_string(&report.report_path).unwrap();
    for key in [
        "system:",
        "backend:",
        "scaling:",
        "opening frame callbacks:",
        "volume:",
        "meter:",
        "battery:",
        "media:",
        "state:",
        "window:",
        "corners:",
    ] {
        assert!(
            report_disk.contains(key),
            "report.txt missing key `{key}`:\n{report_disk}"
        );
    }

    AppSettings::set_read_only(false);
}

#[test]
fn all_11_invariants_pass_individually() {
    let _guard = SELFTEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let temp = TempDir::new().unwrap();
    AppSettings::set_read_only(true);
    let (mut ev_loop, mut registry) = make_headless_setup();
    registry.selftest_mode = true;
    registry.open_notch(ev_loop.session_mut()).unwrap();
    let t = ev_loop.now_s();

    // Closed (Invariant 1)
    {
        let notch = registry.notch.as_mut().unwrap();
        notch.hovered = false;
        notch.expanded_request = false;
    }
    registry.apply_notch_state(Some(ev_loop.session_mut()), false, t);
    invariants::check_closed_notch_visibility(&registry).unwrap();

    // Standalone (Invariants 2, 3)
    invariants::check_notification_restart().unwrap();
    invariants::check_media_button_alignment().unwrap();

    // Phone fit (Invariant 4)
    invariants::check_phone_actions_fit(&mut registry, ev_loop.session_mut(), t).unwrap();

    // Open state (Invariants 5, 6, 7, 8, 9, 10, 11)
    {
        let notch = registry.notch.as_mut().unwrap();
        notch.hovered = true;
    }
    registry.apply_notch_state(Some(ev_loop.session_mut()), false, t);
    invariants::check_open_notch_visibility(&registry).unwrap();
    invariants::check_weather_location_while_playing(&mut registry, ev_loop.session_mut(), t)
        .unwrap();
    invariants::check_expanded_volume_feedback(&mut registry, ev_loop.session_mut(), t).unwrap();
    invariants::check_wide_spring_frame(&mut registry, ev_loop.session_mut(), t).unwrap();
    invariants::check_opening_content_steady(&mut registry, ev_loop.session_mut(), t + 10.0)
        .unwrap();

    let mut rendered_names = Vec::new();
    invariants::check_verity_placement(&mut registry, ev_loop.session_mut(), t + 20.0, |reg, name| {
        let p = temp.path().join(name);
        selftest::freeze_for_picture(reg, t + 20.0);
        selftest::snapshot_notch_to_png(reg, &p)?;
        rendered_names.push(name.to_string());
        Ok(())
    })
    .unwrap();
    assert_eq!(rendered_names, vec!["verity-open.png", "verity-open-music.png"]);

    invariants::check_reminder_list_scrolls(&mut registry, ev_loop.session_mut(), t + 60.0)
        .unwrap();

    AppSettings::set_read_only(false);
}

#[test]
fn selftest_hub_pages_normalize_and_render() {
    let _guard = SELFTEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    assert_eq!(normalize_hub_page("account"), "profile");
    assert_eq!(normalize_hub_page("Account"), "profile");

    for page in ["account", "updates"] {
        let temp = TempDir::new().unwrap();
        let (mut ev_loop, mut registry) = make_headless_setup();
        let res = selftest::run_with_result(&mut ev_loop, &mut registry, temp.path(), Some(page));
        assert!(res.is_ok(), "selftest hub page `{page}` failed: {res:?}");
        assert!(temp.path().join("hub.png").is_file());
    }
    AppSettings::set_read_only(false);
}

#[test]
fn selftest_returns_failure_exit_code_when_output_target_is_invalid() {
    let _guard = SELFTEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let temp = TempDir::new().unwrap();
    let blocker_file = temp.path().join("not-a-directory");
    std::fs::write(&blocker_file, b"occupied").unwrap();

    let (mut ev_loop, mut registry) = make_headless_setup();
    let code = selftest::run(&mut ev_loop, &mut registry, &blocker_file, None);
    assert_eq!(code, ExitCode::FAILURE);
    AppSettings::set_read_only(false);
}

#[test]
fn cli_selftest_flag_parses_and_selftest_mode_suppresses_fullscreen_hide() {
    let cli = CliArgs::parse_from(["holm-app", "--selftest", "/tmp/holm-st"]);
    assert_eq!(
        cli.selftest.as_deref(),
        Some(Path::new("/tmp/holm-st"))
    );

    let (mut ev_loop, mut registry) = make_headless_setup();
    registry.selftest_mode = true;
    registry.state.settings.hide_over_browsers = true;
    registry.open_notch(ev_loop.session_mut()).unwrap();
    let t = ev_loop.now_s();
    {
        let notch = registry.notch.as_mut().unwrap();
        notch.notify.foreground_fullscreen = true;
        notch.hovered = false;
    }
    registry.apply_notch_state(Some(ev_loop.session_mut()), false, t);
    assert!(!registry.state.inputs.hidden_for_fullscreen);
    assert_eq!(registry.state.notch_state, NotchState::Idle);
}

#[test]
fn inbox_id_reuse_clears_read_receipt_and_never_persists_message_text() {
    let now = Timestamp::now();
    let mut settings = AppSettings::default();
    let mut inbox = Inbox::new();
    inbox.start_watching(now);

    let first = SystemNotification {
        id: 42,
        app_id: Some("Discord".into()),
        app_name: Some("Discord".into()),
        lines: vec!["SecretSender".into(), "SecretBody".into()],
        time: now + SignedDuration::from_secs(1),
    };
    let update = inbox.apply_snapshot(
        &NotificationSnapshot {
            toasts: Some(vec![first.clone()]),
            badges: None,
            revisions: None,
        },
        true,
        &[],
        &settings.read_toasts,
    );
    let (arrived, popped) = (update.arrived.is_some(), update.arrived);
    assert!(arrived);
    assert_eq!(popped.unwrap().text, "SecretBody");

    inbox.mark_read(Some("discord"), &[], Some(&mut settings.read_toasts));
    assert_eq!(inbox.unread_count(), 0);
    let json = serde_json::to_string(&settings.read_toasts).unwrap();
    assert!(!json.contains("SecretSender"));
    assert!(!json.contains("SecretBody"));

    // Same ID, new timestamp & body must un-suppress and pop again
    let reused = SystemNotification {
        time: now + SignedDuration::from_secs(5),
        lines: vec!["SecretSender".into(), "FreshBody".into()],
        ..first
    };
    let update = inbox.apply_snapshot(
        &NotificationSnapshot {
            toasts: Some(vec![reused]),
            badges: None,
            revisions: None,
        },
        true,
        &[],
        &settings.read_toasts,
    );
    let (arrived2, popped2) = (update.arrived.is_some(), update.arrived);
    assert!(arrived2);
    assert_eq!(popped2.unwrap().text, "FreshBody");
    assert_eq!(inbox.unread_count(), 1);
}

#[test]
fn snapped_idle_window_height_includes_overshoot_and_cli_selftest_forces_cpu() {
    let (mut ev_loop, mut registry) = make_headless_setup();
    registry.open_notch(ev_loop.session_mut()).unwrap();
    let t = ev_loop.now_s();
    {
        let notch = registry.notch.as_mut().unwrap();
        notch.hovered = false;
        notch.expanded_request = false;
    }
    registry.apply_notch_state(Some(ev_loop.session_mut()), false, t);
    let notch = registry.notch.as_ref().unwrap();
    assert_eq!(notch.shape.needed_window_height(30.0, 1.0, None), 37.0);
    assert_eq!(notch.shape.window_height, 37.0);
    assert!(
        notch.shape.window_height >= notch.shape.effective_hit_region_height(),
        "snapped Idle window_height ({}) must be >= effective_hit_region_height ({})",
        notch.shape.window_height,
        notch.shape.effective_hit_region_height()
    );
    assert!(
        notch.notify.inbox.watching_since().is_some(),
        "NotchWindow::new should start watching inbox"
    );

    // --selftest CLI flag without HOLM_SELFTEST env var must select ForceCpu unless HOLM_GPU=1
    assert_eq!(
        resolve_render_backend(true, None, None, None),
        RenderBackend::ForceCpu
    );
    assert_eq!(
        resolve_render_backend(true, Some("1"), None, None),
        RenderBackend::AutoGpuWithCpuFallback
    );
    // Windows defaults to the CPU renderer (as C#); HOLM_GPU=1 opts in.
    assert_eq!(
        resolve_render_backend(false, None, None, None),
        if cfg!(target_os = "windows") {
            RenderBackend::ForceCpu
        } else {
            RenderBackend::AutoGpuWithCpuFallback
        }
    );
    assert_eq!(
        resolve_render_backend(false, Some("1"), None, None),
        RenderBackend::AutoGpuWithCpuFallback
    );
}

#[test]
fn verity_lane_sits_inside_tool_row_top_and_obstacle_causes_invariant_error() {
    let _guard = SELFTEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut ev_loop, mut registry) = make_headless_setup();
    registry.selftest_mode = true;
    registry.state.settings.show_verity = true;
    registry.open_notch(ev_loop.session_mut()).unwrap();
    let t = ev_loop.now_s();
    {
        let notch = registry.notch.as_mut().unwrap();
        notch.hovered = true;
    }
    registry.apply_notch_state(Some(ev_loop.session_mut()), false, t);

    {
        let surf = registry
            .engine
            .surfaces
            .get_mut(&SurfaceRole::OverlayNotch)
            .unwrap();
        let notch = registry.notch.as_ref().unwrap();
        surf.scene.layout(
            notch.shape.window_width as f32,
            notch.shape.window_height as f32,
            &mut registry.engine.text_engine,
        );
        let row_rect = surf
            .scene
            .nodes
            .get(notch.verity.tool_row_node)
            .unwrap()
            .window_rect;
        let lane_rect = surf
            .scene
            .nodes
            .get(notch.verity.lane_node)
            .unwrap()
            .window_rect;
        assert!(
            (lane_rect.x - row_rect.x).abs() <= 0.5
                && (lane_rect.y - row_rect.y).abs() <= 0.5
                && (lane_rect.width - row_rect.width).abs() <= 0.5
                && (lane_rect.width - 480.0).abs() <= 0.5,
            "verity.lane_node {lane_rect:?} must align with tool_row_top {row_rect:?}"
        );
    }

    // Inject a full-width visible sibling into tool_row_top -> check_verity_placement must fail!
    {
        let surf = registry
            .engine
            .surfaces
            .get_mut(&SurfaceRole::OverlayNotch)
            .unwrap();
        let tool_row_node = registry.notch.as_ref().unwrap().verity.tool_row_node;
        let _obstacle = surf.scene.add_node(
            tool_row_node,
            Style {
                position: Position::Absolute,
                inset: taffy::Rect {
                    left: length(0.0),
                    right: length(0.0),
                    top: length(0.0),
                    bottom: length(0.0),
                },
                size: Size {
                    width: percent(1.0),
                    height: length(32.0),
                },
                ..Default::default()
            },
            NodeKind::Container {
                bg: Some(Brush::Solid(Color32::from_argb(255, 255, 0, 0))),
                border: None,
                radii: [0.0; 4],
                shadow: None,
            },
        );
    }

    let err = invariants::check_verity_placement(&mut registry, ev_loop.session_mut(), t + 1.0, |_, _| Ok(()))
        .expect_err("full-width tool_row_top obstacle must fail check_verity_placement");
    assert!(
        err.contains("no free stretch") || err.contains("stood on sibling"),
        "unexpected error: {err}"
    );
}

#[test]
fn instrument_design_selftest_and_verity_placement_pass() {
    let _guard = SELFTEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let temp = TempDir::new().unwrap();
    let out_dir = temp.path().join("selftest-instrument");

    AppSettings::set_read_only(false);
    let ev_loop = HostEventLoop::new(Box::new(HeadlessHostDriver::new()));
    let dispatcher = Arc::new(AppUiDispatcher::new(
        std::thread::current().id(),
        ev_loop.wake_queue(),
        ev_loop.waker(),
    ));
    let mut registry = WindowRegistry::new(
        RenderBackend::ForceCpu,
        PlatformServices::default(),
        dispatcher,
        AppSettings {
            design: "instrument".to_string(),
            ..Default::default()
        },
        0,
    );
    registry.set_backend_kind(HostBackendKind::Headless);
    let mut ev_loop = ev_loop;
    let report = selftest::run_with_result(&mut ev_loop, &mut registry, &out_dir, Some("general"))
        .expect("selftest::run_with_result must succeed for Design: instrument");
    assert!(report.report_path.is_file());
    for name in [
        "closed.png",
        "open.png",
        "verity-open.png",
        "verity-open-music.png",
    ] {
        let p = out_dir.join(name);
        assert!(p.is_file(), "missing {name}");
        assert!(std::fs::metadata(&p).unwrap().len() > 0, "empty {name}");
    }

    let mut ev2 = HostEventLoop::new(Box::new(HeadlessHostDriver::new()));
    let disp2 = Arc::new(AppUiDispatcher::new(
        std::thread::current().id(),
        ev2.wake_queue(),
        ev2.waker(),
    ));
    let mut reg2 = WindowRegistry::new(
        RenderBackend::ForceCpu,
        PlatformServices::default(),
        disp2,
        AppSettings {
            design: "instrument".to_string(),
            show_verity: true,
            ..Default::default()
        },
        0,
    );
    reg2.set_backend_kind(HostBackendKind::Headless);
    reg2.selftest_mode = true;
    reg2.open_notch(ev2.session_mut()).unwrap();
    let t = ev2.now_s();
    {
        let notch = reg2.notch.as_mut().unwrap();
        notch.hovered = true;
    }
    reg2.apply_notch_state(Some(ev2.session_mut()), false, t);

    invariants::check_open_notch_visibility(&reg2)
        .expect("check_open_notch_visibility must pass for Design: instrument");
    invariants::check_verity_placement(&mut reg2, ev2.session_mut(), t + 1.0, |_, _| Ok(()))
        .expect("check_verity_placement must pass for Design: instrument");

    // Check without music: tool_row_top height >= 32, lane inside tool_row_top, tool_bar_host right-aligned with >= 30px free stretch on left
    {
        let notch = reg2.notch.as_mut().unwrap();
        notch.hovered = true;
    }
    reg2.apply_notch_state(Some(ev2.session_mut()), false, t + 40.0);
    {
        let surf = reg2
            .engine
            .surfaces
            .get_mut(&SurfaceRole::OverlayNotch)
            .unwrap();
        let notch = reg2.notch.as_ref().unwrap();
        surf.scene.layout(
            notch.shape.window_width as f32,
            notch.shape.window_height as f32,
            &mut reg2.engine.text_engine,
        );
        assert!(!notch.verity.lane_in_media);
        let row_rect = surf.scene.nodes.get(notch.home.tool_row_top).unwrap().window_rect;
        let lane_rect = surf.scene.nodes.get(notch.verity.lane_node).unwrap().window_rect;
        let host_rect = surf.scene.nodes.get(notch.home.tool_bar_host).unwrap().window_rect;
        let right_rect = surf.scene.nodes.get(notch.home.tool_row_right).unwrap().window_rect;
        assert!(row_rect.height >= 32.0 - 0.5, "tool_row_top height {} < 32", row_rect.height);
        assert!(
            lane_rect.x >= row_rect.x - 0.5
                && lane_rect.y >= row_rect.y - 0.5
                && lane_rect.right() <= row_rect.right() + 0.5
                && lane_rect.bottom() <= row_rect.bottom() + 0.5,
            "lane {lane_rect:?} must lie inside tool_row_top {row_rect:?}"
        );
        assert!(
            (host_rect.right() - right_rect.x).abs() <= 1.0,
            "tool_bar_host {host_rect:?} should be right-aligned beside tool_row_right {right_rect:?}"
        );
        let left_free = (host_rect.x - row_rect.x) as f64;
        assert!(
            left_free >= holm_ui::VerityLane::SIZE,
            "expected >= {}px free stretch on left of tool_bar_host, got {left_free:.1}",
            holm_ui::VerityLane::SIZE
        );
    }

    // With music: lane_in_media == true, tool_bar moves to tool_row_instrument_slot with margin.top == 10.0
    {
        let surf = reg2
            .engine
            .surfaces
            .get_mut(&SurfaceRole::OverlayNotch)
            .unwrap();
        let notch = reg2.notch.as_mut().unwrap();
        notch.media_eq.apply_media_info(
            &mut surf.scene,
            &mut reg2.engine.textures,
            &reg2.state.look,
            &reg2.state.settings,
            Some(Arc::new(holm_ui::media_service::MediaInfo {
                title: "Instrument Song".into(),
                is_playing: true,
                ..Default::default()
            })),
            false,
        );
    }
    reg2.apply_notch_state(Some(ev2.session_mut()), false, t + 41.0);
    {
        let surf = reg2
            .engine
            .surfaces
            .get(&SurfaceRole::OverlayNotch)
            .unwrap();
        let notch = reg2.notch.as_ref().unwrap();
        assert!(notch.verity.lane_in_media);
        let bar_node = surf.scene.nodes.get(notch.tools.tool_bar).unwrap();
        assert_eq!(bar_node.parent, Some(notch.home.tool_row_instrument_slot));
        assert_eq!(bar_node.style.margin.top, length(10.0));
        assert_eq!(bar_node.style.margin.left, length(-4.0));
    }
}

#[test]
fn instrument_all_caps_mono_design_keeps_verity_room_and_no_overflow() {
    let _guard = SELFTEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    AppSettings::set_read_only(true);

    let instrument_designs: Vec<String> = holm_core::design::Designs::built_in()
        .iter()
        .filter(|d| d.instrument)
        .map(|d| d.id.clone())
        .collect();
    assert_eq!(
        instrument_designs.len(),
        10,
        "expected 10 built-in Instrument designs"
    );

    for design_id in &instrument_designs {
        let mut ev_loop = HostEventLoop::new(Box::new(HeadlessHostDriver::new()));
        let dispatcher = Arc::new(AppUiDispatcher::new(
            std::thread::current().id(),
            ev_loop.wake_queue(),
            ev_loop.waker(),
        ));
        let settings = AppSettings {
            design: design_id.clone(),
            show_verity: true,
            notes: true,
            reminders: true,
            calculator: true,
            clipboard_history: true,
            app_volume: true,
            ai_usage: true,
            color_picker: true,
            beam: true,
            ..Default::default()
        };
        let mut registry = WindowRegistry::new(
            RenderBackend::ForceCpu,
            PlatformServices::default(),
            dispatcher,
            settings,
            0,
        );
        registry.set_backend_kind(HostBackendKind::Headless);
        registry.selftest_mode = true;
        registry.open_notch(ev_loop.session_mut()).unwrap();
        let t = ev_loop.now_s();

        {
            let surf = registry
                .engine
                .surfaces
                .get_mut(&SurfaceRole::OverlayNotch)
                .unwrap();
            let notch = registry.notch.as_mut().unwrap();
            notch.hovered = true;
            notch.ai_wings.set_snapshots(
                &mut surf.scene,
                &registry.state.look,
                &registry.state.settings,
                holm_app::windows::notch::ai_wings::AiSnapshotBundle {
                    claude: Some(holm_core::system::ai_usage::AiUsageSnapshot {
                        tool: holm_core::system::ai_usage::AiTool::ClaudeCode,
                        percent: Some(25.0),
                        label: "Claude".into(),
                        resets_at: None,
                        tokens_in_window: 100,
                        active: Vec::new(),
                        is_limit: false,
                        limits: Vec::new(),
                        reported_at: Some(Timestamp::now()),
                        is_stale: false,
                        week_percent: None,
                        busiest_tokens: 0,
                    }),
                    codex: None,
                },
            );
            let layout = holm_core::layout::HomeLayout::read(&registry.state.settings);
            notch.tools.rebuild_toolbar(
                &mut surf.scene,
                &registry.state.look,
                &registry.state.settings,
                &layout,
                true,
            );
            assert_eq!(
                notch.tools.tool_buttons.len(),
                12,
                "[{design_id}] expected 12 enabled tool buttons"
            );
        }
        registry.apply_notch_state(Some(ev_loop.session_mut()), false, t);

        // 1. Without music: check_verity_placement + free_stretches >= 30.0 + no toolbar overflow
        invariants::check_verity_placement(&mut registry, ev_loop.session_mut(), t + 1.0, |_, _| Ok(()))
            .unwrap_or_else(|e| {
                panic!("[{design_id}] all-12-tool instrument without music must pass check_verity_placement: {e}")
            });

        {
            let notch = registry.notch.as_mut().unwrap();
            notch.hovered = true;
        }
        registry.apply_notch_state(Some(ev_loop.session_mut()), false, t + 40.0);
        {
            let surf = registry
                .engine
                .surfaces
                .get_mut(&SurfaceRole::OverlayNotch)
                .unwrap();
            let notch = registry.notch.as_ref().unwrap();
            surf.scene.layout(
                notch.shape.window_width as f32,
                notch.shape.window_height as f32,
                &mut registry.engine.text_engine,
            );
            assert!(!notch.verity.lane_in_media, "[{design_id}] expected lane_in_media == false");
            let row_rect = surf.scene.nodes.get(notch.home.tool_row_top).unwrap().window_rect;
            let bar_rect = surf.scene.nodes.get(notch.tools.tool_bar).unwrap().window_rect;
            let right_rect = surf.scene.nodes.get(notch.home.tool_row_right).unwrap().window_rect;
            let lane_rect = surf.scene.nodes.get(notch.verity.lane_node).unwrap().window_rect;
            assert!(
                bar_rect.x >= row_rect.x - 0.5 && bar_rect.right() <= right_rect.x + 0.5,
                "[{design_id}] all-9-tool bar {bar_rect:?} overflowed row={row_rect:?} / right={right_rect:?}"
            );
            let sib_rects: Vec<holm_ui::Rect> = surf
                .scene
                .nodes
                .get(notch.home.tool_row_top)
                .map(|p| {
                    p.children
                        .iter()
                        .copied()
                        .filter(|&cid| cid != notch.verity.lane_node)
                        .filter_map(|cid| surf.scene.nodes.get(cid))
                        .filter(|n| n.visible && n.window_rect.width > 0.0)
                        .map(|n| n.window_rect)
                        .collect()
                })
                .unwrap_or_default();
            let free = holm_ui::VerityLane::free_stretches(lane_rect, &sib_rects);
            let max_free = free.iter().map(|(a, b)| b - a).fold(0.0_f64, f64::max);
            assert!(
                max_free >= holm_ui::VerityLane::SIZE,
                "[{design_id}] expected Verity free stretch >= {}px, got {max_free:.1} (free={free:?})",
                holm_ui::VerityLane::SIZE
            );
        }

        // 2. With music: own_row placement with margin.top == 10.0 and margin.left == -4.0
        {
            let surf = registry
                .engine
                .surfaces
                .get_mut(&SurfaceRole::OverlayNotch)
                .unwrap();
            let notch = registry.notch.as_mut().unwrap();
            notch.hovered = true;
            notch.media_eq.apply_media_info(
                &mut surf.scene,
                &mut registry.engine.textures,
                &registry.state.look,
                &registry.state.settings,
                Some(Arc::new(holm_ui::media_service::MediaInfo {
                    title: "Instrument Song".into(),
                    is_playing: true,
                    ..Default::default()
                })),
                false,
            );
        }
        registry.apply_notch_state(Some(ev_loop.session_mut()), false, t + 41.0);
        {
            let surf = registry
                .engine
                .surfaces
                .get_mut(&SurfaceRole::OverlayNotch)
                .unwrap();
            let notch = registry.notch.as_ref().unwrap();
            surf.scene.layout(
                notch.shape.window_width as f32,
                notch.shape.window_height as f32,
                &mut registry.engine.text_engine,
            );
            assert!(notch.verity.lane_in_media, "[{design_id}] expected lane_in_media == true");
            let bar_node = surf.scene.nodes.get(notch.tools.tool_bar).unwrap();
            assert_eq!(
                bar_node.parent,
                Some(notch.home.tool_row_instrument_slot),
                "[{design_id}] expected tool_bar in tool_row_instrument_slot when playing music"
            );
            assert_eq!(
                bar_node.style.margin.top,
                length(10.0),
                "[{design_id}] own_row margin.top must be 10.0"
            );
            assert_eq!(
                bar_node.style.margin.left,
                length(-4.0),
                "[{design_id}] own_row margin.left must be -4.0"
            );
            let slot_rect = surf
                .scene
                .nodes
                .get(notch.home.tool_row_instrument_slot)
                .unwrap()
                .window_rect;
            let bar_rect = bar_node.window_rect;
            assert!(
                bar_rect.right() <= slot_rect.right() + 0.5,
                "[{design_id}] own_row bar {bar_rect:?} overflowed slot {slot_rect:?}"
            );
        }
    }
}

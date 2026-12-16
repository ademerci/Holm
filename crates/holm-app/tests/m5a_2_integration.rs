//! M5a-2 end-to-end integration tests across `program`, `assets`, `state`, `qr`,
//! `host/headless`, `windows::WindowRegistry`, and `AppUiDispatcher`.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use holm_app::assets::{INCOMING_FILE_WAV, NOTCH_ICO, app_version, release_island, version_label};
use holm_app::host::headless::{HeadlessHostDriver, clipboard_bridge};
use holm_app::host::{
    FilePickerOptions, HostBackendKind, HostEvent, HostEventLoop, LoopControl, MenuItemSpec,
    ScreenMonitorInfo,
};
use holm_app::program::{CliArgs, SingleInstanceLock, run_with_args};
use holm_app::qr::{MAX_PAYLOAD_BYTES, QrCode, QrError};
use holm_app::state::{
    ActiveTool, AppState, NotchState, StateInputs, hit_region_rect, needed_window_height,
    resolve_notch_state,
};
use holm_app::windows::{AppUiDispatcher, WindowRegistry};
use holm_core::diag::Diag;
use holm_core::settings::AppSettings;
use holm_platform::{HitRect, PlatformServices, UiDispatcher};
use holm_ui::{
    KeyCode, Modifiers, NodeKind, PointerButton, RenderBackend, SurfaceRole, TextInputState,
};
use taffy::prelude::*;
use tempfile::TempDir;

#[test]
fn integration_window_registry_input_clipboard_and_selftest_bootstrap() {
    let mut driver = HeadlessHostDriver::new();
    let custom_monitors = vec![
        ScreenMonitorInfo {
            id: "DP-1".to_string(),
            name: "Left 4K".to_string(),
            bounds_px: HitRect::new(0, 0, 3840, 2160),
            work_area_px: HitRect::new(0, 0, 3840, 2100),
            scale: 2.0,
            is_primary: true,
        },
        ScreenMonitorInfo {
            id: "HDMI-1".to_string(),
            name: "Right 1080p".to_string(),
            bounds_px: HitRect::new(3840, 0, 1920, 1080),
            work_area_px: HitRect::new(3840, 0, 1920, 1040),
            scale: 1.0,
            is_primary: false,
        },
    ];
    driver.session_concrete_mut().set_monitors(custom_monitors.clone());
    driver
        .session_concrete_mut()
        .set_picked_files(vec![PathBuf::from("/tmp/a.txt"), PathBuf::from("/tmp/b.txt")]);

    let mut ev_loop = HostEventLoop::new(Box::new(driver));
    assert_eq!(ev_loop.backend_kind(), HostBackendKind::Headless);
    assert_eq!(ev_loop.session().monitors(), custom_monitors);
    assert_eq!(
        ev_loop.session().primary_monitor().map(|m| m.id),
        Some("DP-1".to_string())
    );

    let dispatcher = Arc::new(AppUiDispatcher::new(
        std::thread::current().id(),
        ev_loop.wake_queue(),
        ev_loop.waker(),
    ));
    let mut reg = WindowRegistry::new(
        RenderBackend::ForceCpu,
        PlatformServices::none(),
        Arc::clone(&dispatcher),
        AppSettings::default(),
        0,
    );

    // Open HubWindow and build an interactive TextInput inside Scene
    reg.open_settings(ev_loop.session_mut(), Some("beam"))
        .unwrap();
    let input_id = {
        let scene = reg.engine.scene_mut(SurfaceRole::HubWindow).unwrap();
        scene.set_style(
            scene.root,
            Style {
                size: Size {
                    width: length(980.0),
                    height: length(740.0),
                },
                ..Default::default()
            },
        );
        scene.add_node(
            scene.root,
            Style {
                position: Position::Absolute,
                size: Size {
                    width: length(240.0),
                    height: length(40.0),
                },
                ..Default::default()
            },
            NodeKind::TextInput(TextInputState::default()),
        )
    };
    reg.engine.render_surface(SurfaceRole::HubWindow).unwrap();

    // Pointer click focuses TextInput, text input writes "secret", Ctrl+A + Ctrl+C copies via HostClipboardBridge
    reg.handle_event(
        ev_loop.session_mut(),
        HostEvent::PointerDown {
            role: SurfaceRole::HubWindow,
            x: 20.0,
            y: 20.0,
            button: PointerButton::Left,
            click_count: 1,
        },
        0.1,
    );
    reg.handle_event(
        ev_loop.session_mut(),
        HostEvent::PointerUp {
            role: SurfaceRole::HubWindow,
            x: 20.0,
            y: 20.0,
            button: PointerButton::Left,
        },
        0.1,
    );
    reg.handle_event(
        ev_loop.session_mut(),
        HostEvent::TextInput {
            role: SurfaceRole::HubWindow,
            text: "holm-qr".to_string(),
        },
        0.1,
    );
    reg.handle_event(
        ev_loop.session_mut(),
        HostEvent::KeyDown {
            role: SurfaceRole::HubWindow,
            key: KeyCode::A,
            modifiers: Modifiers::CTRL,
        },
        0.1,
    );
    reg.handle_event(
        ev_loop.session_mut(),
        HostEvent::KeyDown {
            role: SurfaceRole::HubWindow,
            key: KeyCode::C,
            modifiers: Modifiers::CTRL,
        },
        0.1,
    );
    assert_eq!(
        ev_loop.session().clipboard().read_text().as_deref(),
        Some("holm-qr")
    );
    let _ = input_id;

    // Context menu & file picker work through HostSession
    assert!(ev_loop.session_mut().show_context_menu(
        SurfaceRole::HubWindow,
        10.0,
        10.0,
        &[MenuItemSpec::Action {
            id: "settings".into(),
            label: "Settings".into(),
            enabled: true,
            checked: None,
        }],
    ));
    ev_loop.session_mut().open_files(
        Some(SurfaceRole::HubWindow),
        &FilePickerOptions {
            title: "Select".into(),
            allow_multiple: false,
            filters: Vec::new(),
        },
        7,
    );
    let mut answers = Vec::new();
    ev_loop.step_with(Some(Duration::ZERO), |_, ev, _| {
        if let HostEvent::FilesPicked { request, paths } = ev {
            answers.push((request, paths));
        }
        LoopControl::Continue
    });
    assert_eq!(answers, vec![(7, vec![PathBuf::from("/tmp/a.txt")])]);

    // HostClipboardBridge round-trip
    {
        let mut bridge = clipboard_bridge(ev_loop.session().clipboard());
        use holm_ui::ClipboardBridge;
        assert_eq!(bridge.get_text().as_deref(), Some("holm-qr"));
        bridge.set_text("updated");
    }
    assert_eq!(
        ev_loop.session().clipboard().read_text().as_deref(),
        Some("updated")
    );

    // Zero-idle-CPU wait timeout is None when settled with no active timers
    reg.engine.motion.snap_notch(holm_ui::NotchShapeTarget {
        w: 150.0,
        h: 30.0,
        r: 15.0,
        ear: 10.0,
        scale: 1.0,
    });
    assert_eq!(reg.next_wait_timeout(0.2), None);

    // Enabling a timer produces a finite timeout
    reg.engine.motion.set_timer(1, 0.5, true, 0.2);
    assert_eq!(
        reg.next_wait_timeout(0.2),
        Some(Duration::from_secs_f64(0.5))
    );

    // CloseRequested on HubWindow closes only HubWindow; CloseRequested on OverlayNotch exits loop
    reg.open_notch(ev_loop.session_mut()).unwrap();
    assert_eq!(
        reg.handle_event(
            ev_loop.session_mut(),
            HostEvent::CloseRequested(SurfaceRole::HubWindow),
            0.3
        ),
        LoopControl::Continue
    );
    assert!(!reg.open_surfaces.contains_key(&SurfaceRole::HubWindow));
    assert_eq!(
        reg.handle_event(
            ev_loop.session_mut(),
            HostEvent::CloseRequested(SurfaceRole::OverlayNotch),
            0.4
        ),
        LoopControl::Exit
    );
}

#[test]
fn integration_program_selftest_bootstrap_and_assets_state_qr_sanity() {
    let _guard = Diag::test_env_lock().lock().unwrap_or_else(|e| e.into_inner());
    let data_dir = TempDir::new().unwrap();
    let selftest_dir = TempDir::new().unwrap();
    let prev_data = std::env::var_os("HOLM_DATA");
    unsafe {
        std::env::set_var("HOLM_DATA", data_dir.path());
    }

    let cli = CliArgs::parse_from([
        "holm-app",
        "--selftest",
        &selftest_dir.path().to_string_lossy(),
    ]);
    let code = run_with_args(cli);
    assert_eq!(code, std::process::ExitCode::SUCCESS);

    // Assets & version metadata
    assert!(INCOMING_FILE_WAV.starts_with(b"RIFF"));
    assert!(NOTCH_ICO.starts_with(&[0, 0, 1, 0]));
    // Holm.App.csproj is the one version source; the Rust build must follow it.
    let csproj = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../Holm.App/Holm.App.csproj"
    ));
    assert!(csproj.contains(&format!("<Version>{}</Version>", app_version())));
    assert!(csproj.contains(&format!(
        "<ReleaseIsland>{}</ReleaseIsland>",
        release_island()
    )));
    assert_eq!(
        version_label(),
        format!("{} • {}", app_version(), release_island())
    );

    // QR encoding through max capacity and PhoneShare URL
    assert_eq!(QrCode::encode(b""), Err(QrError::EmptyInput));
    assert!(QrCode::encode(&[b'Z'; MAX_PAYLOAD_BYTES]).is_ok());
    assert!(QrCode::encode(&[b'Z'; MAX_PAYLOAD_BYTES + 1]).is_err());

    // State & geometry sanity
    let st = AppState::from_settings(AppSettings::default());
    let shape = st.resolve_shape();
    assert_eq!(shape.state, NotchState::Idle);
    assert_eq!(
        resolve_notch_state(&StateInputs {
            hovered: true,
            ..Default::default()
        })
        .state,
        NotchState::Expanded
    );
    assert!(needed_window_height(shape.height, shape.scale) >= shape.height);
    assert!(hit_region_rect(560.0, shape.width, shape.height, shape.scale, 1.0).width > 0);
    assert_eq!(ActiveTool::PRODUCTIVITY_TOOLS.len(), 10);

    // Lock release verification
    let lock = SingleInstanceLock::acquire_in(data_dir.path(), false).unwrap();
    drop(lock);
    assert!(SingleInstanceLock::acquire_in(data_dir.path(), false).is_some());

    // Cross-thread post wakes headless loop
    let mut ev_loop = HostEventLoop::new(Box::new(HeadlessHostDriver::new()));
    let disp = Arc::new(AppUiDispatcher::new(
        std::thread::current().id(),
        ev_loop.wake_queue(),
        ev_loop.waker(),
    ));
    let hit = Arc::new(AtomicBool::new(false));
    let hit_bg = Arc::clone(&hit);
    std::thread::spawn(move || {
        disp.post(Box::new(move || hit_bg.store(true, Ordering::SeqCst)));
    });
    ev_loop.step_once(
        |_, _| Some(Duration::from_millis(200)),
        |sess, _| {
            sess.quit();
            LoopControl::Exit
        },
    );
    assert!(hit.load(Ordering::SeqCst));

    unsafe {
        match prev_data {
            Some(v) => std::env::set_var("HOLM_DATA", v),
            None => std::env::remove_var("HOLM_DATA"),
        }
    }
}

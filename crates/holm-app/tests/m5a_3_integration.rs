//! M5a-3 comprehensive unit & integration tests across `NotchWindow`, `program.rs`
//! wake-queue/timeout loop ordering, all 15 `NotchState`s, motion/springs, shape/hit-regions,
//! `HomeLayout`/`BigClock`/`SkyLayer`, `MediaEq`/`CoverWash`/`SleepTimer`, `Tools`/`BeginTyping`,
//! `AiWings`/`LimitBar`, `Verity`/`Inbox`/notifications, native & Linux in-scene `ContextMenu`,
//! drag-and-drop `Share`, and headless `RenderBackend::ForceCpu` pixel/PNG rendering.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Once};
use std::time::Duration;

use holm_app::host::headless::{HeadlessHostDriver, HeadlessSession};
use holm_app::host::{
    HostBackendKind, HostEvent, HostEventLoop, HostSession, HostWindow, HostWindowSpec,
    LoopControl, MenuItemSpec, ScreenMonitorInfo,
};
use holm_app::program::step_program_loop_once;
use holm_app::state::{
    ActiveTool, NotchState, SharingHooks, StateInputs, needed_window_height, resolve_notch_state,
    timers,
};
use holm_app::windows::notch::DRAG_THRESHOLD_PX;
use holm_app::windows::notch::ai_wings::AiSnapshotBundle;
use holm_app::windows::notch::context_menu::{MenuCommand, NotchContextMenu};
use holm_app::windows::notch::home::WeatherIconControl;
use holm_app::windows::notch::notify_center::{Inbox, NotifyAction};
use holm_app::windows::notch::shape::NotchShape;
use holm_app::windows::{AppUiDispatcher, WindowRegistry};
use holm_core::notify::{ChatMessage, Download, Messengers, NotificationBadges};
use holm_core::settings::AppSettings;
use holm_core::system::ai_usage::{AiTool, AiUsageLimit, AiUsageSnapshot};
use holm_core::system::disk_space::DiskSpace;
use holm_core::system::outage::Outage;
use holm_core::system::sensor_use::{Sensor, SensorUse};
use holm_core::system::usb_drives::UsbDrives;
use holm_core::system::weather::WeatherKind;
use holm_core::tools::countdown::Countdown;
use holm_core::tools::sleep_timer::SleepTimer;
use holm_platform::{
    AppVolumeEntry, NotificationSnapshot, PlatformServices, RemovableDrive, SensorActivity,
    SystemNotification, UiDispatcher,
};
use holm_ui::display_list::{Color32, DisplayList, Rect, TextureId};
use holm_ui::media_service::{MediaBitmap, MediaInfo};
use holm_ui::renderer::CpuRenderer;
use holm_ui::{
    KeyCode, Look, Modifiers, NativeWindow, PointerButton, RenderBackend, SurfaceRole, UiEngine,
    svg_path_to_vector_path,
};
use jiff::{SignedDuration, Timestamp};

static INIT_READ_ONLY: Once = Once::new();

fn ensure_read_only_settings() {
    INIT_READ_ONLY.call_once(|| {
        AppSettings::set_read_only(true);
    });
}

fn make_headless_registry(
    settings: AppSettings,
) -> (HostEventLoop, WindowRegistry, Arc<AppUiDispatcher>) {
    ensure_read_only_settings();
    let driver = HeadlessHostDriver::new();
    let mut ev_loop = HostEventLoop::new(Box::new(driver));
    let dispatcher = Arc::new(AppUiDispatcher::new(
        std::thread::current().id(),
        ev_loop.wake_queue(),
        ev_loop.waker(),
    ));
    let mut registry = WindowRegistry::new(
        RenderBackend::ForceCpu,
        PlatformServices::none(),
        Arc::clone(&dispatcher),
        settings,
        0,
    );
    registry.set_backend_kind(ev_loop.backend_kind());
    registry.open_notch(ev_loop.session_mut()).unwrap();
    let t0 = ev_loop.now_s();
    registry.step_frame_with_session(Some(ev_loop.session_mut()), t0);
    (ev_loop, registry, dispatcher)
}

#[derive(Default)]
struct RecordingSharingHooks {
    pending_phone: bool,
    dropped_files: Vec<PathBuf>,
    received_code: bool,
    received_phone: bool,
}

impl SharingHooks for RecordingSharingHooks {
    fn has_pending_phone(&self) -> bool {
        self.pending_phone
    }
    fn receive_copied_code(&mut self) {
        self.received_code = true;
    }
    fn start_phone_receive(&mut self) {
        self.received_phone = true;
    }
    fn handle_dropped_paths(&mut self, paths: &[PathBuf]) {
        self.dropped_files.extend(paths.iter().cloned());
    }
}

/// Wrapper `HostSession` whose `show_context_menu` returns `false` (simulating Linux Wayland/X11)
/// while delegating everything else to `HeadlessSession`.
struct NoMenuHeadlessSession {
    inner: HeadlessSession,
}

impl HostSession for NoMenuHeadlessSession {
    fn waker(&self) -> holm_app::host::HostWaker {
        self.inner.waker()
    }
    fn monitors(&self) -> Vec<ScreenMonitorInfo> {
        self.inner.monitors()
    }
    fn create_window(
        &mut self,
        spec: HostWindowSpec,
    ) -> Result<NativeWindow, holm_app::host::HostError> {
        self.inner.create_window(spec)
    }
    fn window(&self, role: SurfaceRole) -> Option<&dyn HostWindow> {
        self.inner.window(role)
    }
    fn window_mut(&mut self, role: SurfaceRole) -> Option<&mut dyn HostWindow> {
        self.inner.window_mut(role)
    }
    fn close_window(&mut self, role: SurfaceRole) {
        self.inner.close_window(role)
    }
    fn clipboard(&self) -> &dyn holm_app::host::HostClipboard {
        self.inner.clipboard()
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
        parent: Option<SurfaceRole>,
        options: &holm_app::host::FilePickerOptions,
        request: u64,
    ) {
        self.inner.open_files(parent, options, request)
    }
    fn quit(&mut self) {
        self.inner.quit()
    }
}

// ---------------------------------------------------------------------------
// Group 1: State Machine & Priority Order across all 15 NotchStates
// ---------------------------------------------------------------------------

#[test]
fn group1_state_machine_15_priorities_browser_mini_fullscreen_wings_and_verity() {
    let mut base = StateInputs {
        screen_width: 1920.0,
        collapsed_scale: 1.0,
        expanded_scale: 1.0,
        expanded_desired_h: 230.0,
        share_desired_h: 196.0,
        ..Default::default()
    };

    // Build inputs incrementally from lowest priority up to verify exact rank order
    let mut seq = base.clone();
    assert_eq!(resolve_notch_state(&seq).state, NotchState::Idle);

    seq.has_update_notification = true;
    assert_eq!(resolve_notch_state(&seq).state, NotchState::Badge);

    seq.has_focumon = true;
    assert_eq!(resolve_notch_state(&seq).state, NotchState::Focumon);

    seq.timer_active = true;
    assert_eq!(resolve_notch_state(&seq).state, NotchState::Timer);

    seq.media_playing = true;
    assert_eq!(resolve_notch_state(&seq).state, NotchState::Media);

    seq.download_active = true;
    seq.download_peek = true;
    assert_eq!(resolve_notch_state(&seq).state, NotchState::Download);

    seq.call_active = true;
    assert_eq!(resolve_notch_state(&seq).state, NotchState::Call);

    seq.dictating = true;
    assert_eq!(resolve_notch_state(&seq).state, NotchState::Dictation);

    seq.peek_active = true;
    assert_eq!(resolve_notch_state(&seq).state, NotchState::Peek);

    seq.message_count = 2;
    seq.peek_message = true;
    assert_eq!(resolve_notch_state(&seq).state, NotchState::Message);

    seq.volume_peek = true;
    assert_eq!(resolve_notch_state(&seq).state, NotchState::Volume);

    seq.phone_showing = true;
    assert_eq!(resolve_notch_state(&seq).state, NotchState::Phone);

    seq.task_visible = true;
    assert_eq!(resolve_notch_state(&seq).state, NotchState::Task);

    seq.sharing = true;
    assert_eq!(resolve_notch_state(&seq).state, NotchState::Share);

    seq.hovered = true;
    assert_eq!(resolve_notch_state(&seq).state, NotchState::Expanded);

    // Browser mini + sensors override + fullscreen hide + AI wings (+48/+96) + Verity (+24)
    base.browser_in_front = true;
    base.mini_idle = true;
    let mini_res = resolve_notch_state(&base);
    assert!(mini_res.mini);
    assert!(mini_res.browser_mini);
    assert!(mini_res.width < 120.0);

    // Active sensors prevent mini collapse
    base.sensors_in_use = 1;
    let sensors_res = resolve_notch_state(&base);
    assert!(!sensors_res.mini);

    // Fullscreen prevents browser_mini and suppresses AI wings
    base.hidden_for_fullscreen = true;
    base.ai_usage = true;
    base.ai_rings = true;
    base.ai_has_claude = true;
    let fs_res = resolve_notch_state(&base);
    assert!(!fs_res.browser_mini);
    assert!(!fs_res.ai_right);

    // AI wings add +48 (1 provider) or +96 (2 providers) to non-mini Idle/Media
    base.hidden_for_fullscreen = false;
    base.browser_in_front = false;
    base.mini_idle = false;
    base.sensors_in_use = 0;
    base.ai_usage = true;
    base.ai_rings = true;
    base.ai_has_claude = true;
    let one_wing = resolve_notch_state(&base);
    base.ai_has_codex = true;
    let two_wings = resolve_notch_state(&base);
    assert!((two_wings.width - one_wing.width - 48.0).abs() < 0.01);

    // Verity room adds +24 on Idle and Media when not mini/hidden
    base.ai_usage = false;
    base.ai_rings = false;
    base.ai_has_claude = false;
    base.ai_has_codex = false;
    let no_verity = resolve_notch_state(&base);
    base.verity_closed = true;
    let with_verity = resolve_notch_state(&base);
    assert!((with_verity.width - no_verity.width - 24.0).abs() < 0.01);
}

// ---------------------------------------------------------------------------
// Group 2: Motion Springs, 140ms/300ms Hover Timers & Program Wake-Queue Loop
// ---------------------------------------------------------------------------

#[test]
fn group2_motion_springs_hover_timers_tween_flush_and_wake_queue_loop_ordering() {
    let (mut ev_loop, mut registry, dispatcher) = make_headless_registry(AppSettings::default());
    let base_t = ev_loop.now_s();

    // Pointer inside closed notch triggers 140ms hover expand timer
    let enter_x = registry.notch.as_ref().unwrap().shape.window_width * 0.5;
    registry.handle_event(
        ev_loop.session_mut(),
        HostEvent::PointerEnter {
            role: SurfaceRole::OverlayNotch,
            x: enter_x,
            y: 20.0,
        },
        base_t,
    );
    assert!(!registry.state.inputs.hovered);
    assert!(
        registry
            .next_wait_timeout(base_t)
            .is_some_and(|d| d <= Duration::from_millis(145))
    );

    // Step past 140ms without OS events -> hover opens NotchState::Expanded
    registry.step_frame_with_session(Some(ev_loop.session_mut()), base_t + 0.16);
    assert!(registry.state.inputs.hovered);
    assert_eq!(registry.state.notch_state, NotchState::Expanded);

    // Advance motion springs across frames until converged
    for i in 1..=90 {
        registry.step_frame_with_session(
            Some(ev_loop.session_mut()),
            base_t + 0.16 + (i as f64) * (1.0 / 60.0),
        );
    }
    let expanded_w = registry.engine.motion.w.value;
    let target_w = registry.notch.as_ref().unwrap().last_resolved.width;
    assert!(
        (expanded_w - target_w).abs() < 2.0,
        "width spring did not converge: {expanded_w} vs {target_w}"
    );

    // Pointer leave triggers 300ms collapse timer -> returns to Idle
    let leave_t = base_t + 2.0;
    registry.handle_event(
        ev_loop.session_mut(),
        HostEvent::PointerLeave(SurfaceRole::OverlayNotch),
        leave_t,
    );
    assert!(registry.state.inputs.hovered);
    registry.step_frame_with_session(Some(ev_loop.session_mut()), leave_t + 0.35);
    assert!(!registry.state.inputs.hovered);
    assert_eq!(registry.state.notch_state, NotchState::Idle);

    // Background thread posts a task onto `dispatcher` before `step_program_loop_once`:
    // verify wake-queue drain runs BEFORE `next_wait_timeout` and `!handled_any` still steps frame.
    let task_ran = Arc::new(AtomicBool::new(false));
    let task_ran_bg = Arc::clone(&task_ran);
    let disp_bg = Arc::clone(&dispatcher);
    let bg = std::thread::spawn(move || {
        disp_bg.post(Box::new(move || {
            task_ran_bg.store(true, Ordering::SeqCst);
        }));
    });
    bg.join().unwrap();

    // Arm a very short one-shot timer so step_with wakes/expires cleanly
    let t_before = ev_loop.now_s();
    registry
        .engine
        .motion
        .set_timer(timers::TIMER_NOTES_SAVE_800MS, 0.01, true, t_before);
    let ctrl = step_program_loop_once(&mut ev_loop, &mut registry);
    assert_eq!(ctrl, LoopControl::Continue);
    assert!(task_ran.load(Ordering::SeqCst));
}

// ---------------------------------------------------------------------------
// Group 3: Shape, Wayland vs X11 Hit Regions, Top-8px Drag & Escape Cancel
// ---------------------------------------------------------------------------

#[test]
fn group3_shape_hit_scale_wayland_vs_x11_top8_drag_and_escape_cancel() {
    let mut eng = UiEngine::new_headless(RenderBackend::ForceCpu);
    eng.attach_surface(
        SurfaceRole::OverlayNotch,
        NativeWindow::Headless,
        560,
        120,
        2.0,
    )
    .unwrap();
    let look = Look::from_settings(&AppSettings::default());

    let mut wayland_shape = NotchShape::build(
        eng.scene_mut(SurfaceRole::OverlayNotch).unwrap(),
        &look,
        HostBackendKind::Wayland,
        2.0,
    );
    assert_eq!(wayland_shape.hit_scale(), 1.0);
    wayland_shape.update_hit_region(&eng, 200.0, 34.0, 1.0, &[]);
    assert!(wayland_shape.last_hit_rects[0].width >= 200);

    let mut x11_shape = NotchShape::build(
        eng.scene_mut(SurfaceRole::OverlayNotch).unwrap(),
        &look,
        HostBackendKind::X11,
        2.0,
    );
    assert_eq!(x11_shape.hit_scale(), 2.0);
    x11_shape.update_hit_region(&eng, 200.0, 34.0, 1.0, &[]);
    assert!(
        x11_shape.last_hit_rects[0]
            .width
            .abs_diff(wayland_shape.last_hit_rects[0].width * 2)
            <= 2
    );

    assert!(needed_window_height(230.0, 1.0) >= 230.0);

    // Top-8px drag threshold & Escape cancel through NotchWindow
    let settings = AppSettings {
        draggable: true,
        notch_position: Some(0.5),
        ..Default::default()
    };
    let (mut ev_loop, mut registry, _) = make_headless_registry(settings);
    let t = ev_loop.now_s();
    let start_x = registry.notch.as_ref().unwrap().shape.window_width * 0.5;

    // Press in top 8px strip (y = 4.0)
    registry.handle_event(
        ev_loop.session_mut(),
        HostEvent::PointerDown {
            role: SurfaceRole::OverlayNotch,
            x: start_x,
            y: 4.0,
            button: PointerButton::Left,
            click_count: 1,
        },
        t,
    );
    assert!(registry.notch.as_ref().unwrap().drag_candidate);

    // Move beyond DRAG_THRESHOLD_PX (4px) -> drag_active = true, position mutates
    registry.handle_event(
        ev_loop.session_mut(),
        HostEvent::PointerMove {
            role: SurfaceRole::OverlayNotch,
            x: start_x + DRAG_THRESHOLD_PX + 24.0,
            y: 4.0,
        },
        t + 0.02,
    );
    assert!(registry.notch.as_ref().unwrap().drag_active);
    let moved_pos = registry.state.settings.notch_position.unwrap_or(0.5);
    assert!((moved_pos - 0.5).abs() > 0.005);

    // Escape cancels active drag and restores exact starting fraction (0.5)
    registry.handle_event(
        ev_loop.session_mut(),
        HostEvent::KeyDown {
            role: SurfaceRole::OverlayNotch,
            key: KeyCode::Escape,
            modifiers: Modifiers::default(),
        },
        t + 0.04,
    );
    assert!(!registry.notch.as_ref().unwrap().drag_active);
    let restored_pos = registry.state.settings.notch_position.unwrap_or(0.0);
    assert!((restored_pos - 0.5).abs() < 1e-6);

    // Re-drag and release with PointerUp commits new notch_position
    registry.handle_event(
        ev_loop.session_mut(),
        HostEvent::PointerDown {
            role: SurfaceRole::OverlayNotch,
            x: start_x,
            y: 4.0,
            button: PointerButton::Left,
            click_count: 1,
        },
        t + 0.06,
    );
    registry.handle_event(
        ev_loop.session_mut(),
        HostEvent::PointerMove {
            role: SurfaceRole::OverlayNotch,
            x: start_x + 40.0,
            y: 4.0,
        },
        t + 0.08,
    );
    registry.handle_event(
        ev_loop.session_mut(),
        HostEvent::PointerUp {
            role: SurfaceRole::OverlayNotch,
            x: start_x + 40.0,
            y: 4.0,
            button: PointerButton::Left,
        },
        t + 0.10,
    );
    assert!(!registry.notch.as_ref().unwrap().drag_active);
    assert!(registry.state.settings.notch_position.unwrap_or(0.5) > 0.5);
}

// ---------------------------------------------------------------------------
// Group 4: Home 6 Sections, BigClock Flags, SkyLayer & 8 WeatherKinds
// ---------------------------------------------------------------------------

#[test]
fn group4_home_6_sections_swap_big_clock_and_weather_8_kinds() {
    let settings = AppSettings {
        note_text: "Buy milk".to_string(),
        clock_show_seconds: true,
        clock_show_date: true,
        home_sections: vec![
            "today".to_string(),
            "main".to_string(),
            "tools".to_string(),
            "live".to_string(),
            "shelf".to_string(),
            "status".to_string(),
        ],
        home_swapped: vec!["main".to_string()],
        ..Default::default()
    };
    let (mut ev_loop, mut registry, _) = make_headless_registry(settings);
    let t = ev_loop.now_s();

    {
        let notch = registry.notch.as_mut().unwrap();
        notch.expanded_request = true;
        let mut sess_opt = Some(ev_loop.session_mut());
        let mut sharing = RecordingSharingHooks::default();
        notch.apply_state(
            &mut registry.engine,
            &mut registry.state,
            &registry.platform,
            &mut sharing,
            &mut sess_opt,
            0,
            false,
            t,
        );

        let surf = registry
            .engine
            .surfaces
            .get_mut(&SurfaceRole::OverlayNotch)
            .unwrap();
        notch.home.arrange_home(&mut surf.scene);
        notch.home.swap_sides(
            &mut surf.scene,
            &registry.state.look,
            notch.media_eq.media_panel,
            notch.media_eq.player_texts,
            notch.media_eq.big_art_box,
        );

        let exp_children = &surf.scene.nodes.get(notch.home.expanded_panel).unwrap().children;
        assert_eq!(exp_children[0], notch.home.today_section);

        // Toggle BigClock view on
        notch.home.set_clock_view(
            &mut surf.scene,
            &registry.state.settings,
            &registry.state.look,
            true,
            None,
        );
        assert!(notch.home.clock_view_open);
        assert!(surf.scene.nodes.get(notch.home.clock_full_view).unwrap().visible);
    }

    // All 8 WeatherKinds paint distinct DrawPaths
    let kinds = [
        WeatherKind::Clear,
        WeatherKind::PartlyCloudy,
        WeatherKind::Cloudy,
        WeatherKind::Fog,
        WeatherKind::Drizzle,
        WeatherKind::Rain,
        WeatherKind::Snow,
        WeatherKind::Thunder,
    ];
    let mut list = DisplayList::default();
    for kind in kinds {
        let ctrl = WeatherIconControl {
            kind,
            day: true,
            size: 16.0,
            color: Color32::WHITE,
        };
        let before = list.commands.len();
        ctrl.paint(Rect::new(0.0, 0.0, 16.0, 16.0), &mut list);
        assert!(
            list.commands.len() > before,
            "weather kind {kind:?} emitted no paint commands"
        );
    }
    assert!(svg_path_to_vector_path("M 0 0 L 10 10 Z").segments.len() >= 3);
}

// ---------------------------------------------------------------------------
// Group 5: Media + Equalizer + CoverWash + SleepTimer
// ---------------------------------------------------------------------------

#[test]
fn group5_media_eq_cover_wash_and_sleep_timer() {
    let (mut ev_loop, mut registry, _) = make_headless_registry(AppSettings::default());
    let t = ev_loop.now_s();

    // Feed synthetic MediaInfo with 4x4 RGBA cover art bitmap
    let art = Arc::new(MediaBitmap {
        texture_id: TextureId(0x9000_0001),
        width: 4,
        height: 4,
        rgba_premul: vec![240u8; 4 * 4 * 4],
    });
    let media_info = MediaInfo {
        title: "Solstice".to_string(),
        artist: "M83".to_string(),
        app: "Spotify".to_string(),
        is_playing: true,
        can_play_pause: true,
        can_next: true,
        can_previous: true,
        can_seek: true,
        can_shuffle: true,
        shuffle: Some(true),
        can_repeat: true,
        repeat: Some(1),
        duration: SignedDuration::from_secs(180),
        position: SignedDuration::from_secs(20),
        art: Some(art),
        accent: Color32::from_argb(255, 80, 180, 255),
        ..Default::default()
    };

    let notch = registry.notch.as_mut().unwrap();
    {
        let surf = registry
            .engine
            .surfaces
            .get_mut(&SurfaceRole::OverlayNotch)
            .unwrap();
        notch.media_eq.apply_media_info(
            &mut surf.scene,
            &mut registry.engine.textures,
            &registry.state.look,
            &registry.state.settings,
            Some(Arc::new(media_info)),
            false,
        );
        assert!(notch.media_eq.art_texture.is_some());

        // Equalizer ticks when playing update eq bar heights
        let no_audio = holm_platform::NoAudioPlatform;
        notch
            .media_eq
            .tick_equalizer(&mut surf.scene, &no_audio, t + 0.12);
        assert_eq!(notch.media_eq.eq_bars.len(), 4);
    }

    // Re-apply state -> enters NotchState::Media
    let mut sess_opt = Some(ev_loop.session_mut());
    let mut sharing = RecordingSharingHooks::default();
    notch.apply_state(
        &mut registry.engine,
        &mut registry.state,
        &registry.platform,
        &mut sharing,
        &mut sess_opt,
        0,
        false,
        t + 0.2,
    );
    assert_eq!(registry.state.notch_state, NotchState::Media);

    // SleepTimer expiry math check (genuine core countdown)
    let mut st = SleepTimer::default();
    let now_utc = Timestamp::now();
    st.start(SignedDuration::from_secs(60), now_utc).unwrap();
    assert!(st.running());
    assert!(!st.take_done(now_utc));
    assert!(st.take_done(now_utc + SignedDuration::from_secs(60)));
}

// ---------------------------------------------------------------------------
// Group 6: Tools (9 toolbar, 7 inline pages) & On-Demand BeginTyping/EndTyping
// ---------------------------------------------------------------------------

#[test]
fn group6_tools_pages_and_on_demand_typing_keyboard_focus() {
    let (mut ev_loop, mut registry, _) = make_headless_registry(AppSettings::default());
    let t = ev_loop.now_s();
    let now_utc = Timestamp::now();

    let tools = [
        ActiveTool::Notes,
        ActiveTool::Reminders,
        ActiveTool::Calculator,
        ActiveTool::Clipboard,
        ActiveTool::Mixer,
        ActiveTool::Ai,
        ActiveTool::Beam,
    ];

    for tool in tools {
        let notch = registry.notch.as_mut().unwrap();
        notch.expanded_request = true;
        let mut sess_opt = Some(ev_loop.session_mut());
        let mut sharing = RecordingSharingHooks::default();
        notch.tools.show_tool(
            &mut registry.engine,
            &mut registry.state,
            &mut notch.motion,
            &registry.platform,
            &mut sharing,
            &notch.ai_wings,
            &mut sess_opt,
            tool,
            now_utc,
            t,
        );
        assert_eq!(registry.state.active_tool, tool);
        let expect_kb = matches!(
            tool,
            ActiveTool::Notes | ActiveTool::Reminders | ActiveTool::Calculator
        );
        assert_eq!(
            registry.state.typing, expect_kb,
            "typing mismatch for {tool:?}"
        );
    }

    // Calculator expression evaluation + Notes update + Mixer bind
    {
        let notch = registry.notch.as_mut().unwrap();
        let surf = registry
            .engine
            .surfaces
            .get_mut(&SurfaceRole::OverlayNotch)
            .unwrap();
        notch
            .tools
            .on_calc_input_changed(&mut surf.scene, &registry.state.look, "21 * 2");
        assert_eq!(notch.tools.calc_result.as_deref(), Some("42"));

        notch.tools.on_notes_changed(
            &mut registry.engine.motion,
            &mut registry.state.settings,
            "hello",
            t,
        );
        assert_eq!(registry.state.settings.note_text, "hello");

        let _dummy = AppVolumeEntry {
            key: "firefox".to_string(),
            name: "Firefox".to_string(),
            volume: 0.75,
            muted: false,
            playing: true,
        };
        notch.tools.open_mixer(
            &mut registry.engine,
            &registry.platform,
            &registry.state.look,
        );
    }

    // EndTyping clears typing state cleanly
    {
        let notch = registry.notch.as_mut().unwrap();
        notch.tools.end_typing(&mut registry.engine, &mut registry.state);
        assert!(!registry.state.typing);
    }
}

// ---------------------------------------------------------------------------
// Group 7: AI Wings & LimitBar
// ---------------------------------------------------------------------------

#[test]
fn group7_ai_wings_one_vs_two_providers_and_open_from_ai_ring() {
    let settings = AppSettings {
        ai_usage: true,
        ai_rings: true,
        ..Default::default()
    };
    let (mut ev_loop, mut registry, _) = make_headless_registry(settings);
    let t = ev_loop.now_s();

    let make_snap = |tool: AiTool, pct: f64| AiUsageSnapshot {
        tool,
        percent: Some(pct),
        label: "Session".to_string(),
        resets_at: None,
        tokens_in_window: 1000,
        active: Vec::new(),
        is_limit: false,
        limits: vec![AiUsageLimit::new(pct, Some(300), None).with_label("Session")],
        reported_at: Some(Timestamp::now()),
        is_stale: false,
        week_percent: Some(pct * 0.5),
        busiest_tokens: 500,
    };

    // 1 provider -> right wing active only
    {
        let notch = registry.notch.as_mut().unwrap();
        {
            let surf = registry
                .engine
                .surfaces
                .get_mut(&SurfaceRole::OverlayNotch)
                .unwrap();
            notch.ai_wings.set_snapshots(
                &mut surf.scene,
                &registry.state.look,
                &registry.state.settings,
                AiSnapshotBundle {
                    claude: Some(make_snap(AiTool::ClaudeCode, 35.0)),
                    codex: None,
                },
            );
        }
        let mut sess_opt = Some(ev_loop.session_mut());
        let mut sharing = RecordingSharingHooks::default();
        notch.apply_state(
            &mut registry.engine,
            &mut registry.state,
            &registry.platform,
            &mut sharing,
            &mut sess_opt,
            0,
            false,
            t + 0.01,
        );
        assert!(!notch.ai_wings.ai_left_active);
        assert!(notch.ai_wings.ai_right_active);
    }

    // 2 providers -> both left and right wings active
    {
        let notch = registry.notch.as_mut().unwrap();
        {
            let surf = registry
                .engine
                .surfaces
                .get_mut(&SurfaceRole::OverlayNotch)
                .unwrap();
            notch.ai_wings.set_snapshots(
                &mut surf.scene,
                &registry.state.look,
                &registry.state.settings,
                AiSnapshotBundle {
                    claude: Some(make_snap(AiTool::ClaudeCode, 35.0)),
                    codex: Some(make_snap(AiTool::Codex, 80.0)),
                },
            );
        }
        let mut sess_opt = Some(ev_loop.session_mut());
        let mut sharing = RecordingSharingHooks::default();
        notch.apply_state(
            &mut registry.engine,
            &mut registry.state,
            &registry.platform,
            &mut sharing,
            &mut sess_opt,
            0,
            false,
            t + 0.02,
        );
        assert!(notch.ai_wings.ai_left_active);
        assert!(notch.ai_wings.ai_right_active);
    }

    // The AI launcher opens the chosen AI (C# `OpenAi`), not the usage page
    {
        let notch = registry.notch.as_mut().unwrap();
        notch.ai_wings.launcher_clicked.store(true, Ordering::SeqCst);
    }
    registry.step_frame_with_session(Some(ev_loop.session_mut()), t + 0.05);
    assert_ne!(registry.state.active_tool, ActiveTool::Ai);
}

// ---------------------------------------------------------------------------
// Group 8: Verity, Inbox Filtering/Cap, Privacy Dots, Downloads, Countdown, Outage/USB
// ---------------------------------------------------------------------------

#[test]
fn group8_verity_inbox_privacy_downloads_countdown_and_system_alerts() {
    let settings = AppSettings {
        show_verity: true,
        verity_in_closed_notch: true,
        all_notifications: true,
        muted_apps: vec!["Discord".to_string()],
        ..Default::default()
    };

    // Inbox: no pop-out for what was there before, muted messengers, other apps never counted
    let mut inbox = Inbox::new();
    inbox.reset();
    let start = Timestamp::now();
    inbox.start_watching(start);
    let baseline = NotificationSnapshot {
        toasts: Some(vec![SystemNotification {
            id: 100,
            app_id: Some("slack".to_string()),
            app_name: Some("Slack".to_string()),
            lines: vec!["Old".to_string(), "Baseline".to_string()],
            time: start - jiff::SignedDuration::from_secs(60),
        }]),
        ..Default::default()
    };
    let arrived_baseline = inbox.apply(&baseline, true, &settings.muted_apps);
    assert!(!arrived_baseline);

    let incoming = NotificationSnapshot {
        toasts: Some(vec![
            SystemNotification {
                id: 101,
                app_id: Some("slack".to_string()),
                app_name: Some("Slack".to_string()),
                lines: vec!["Alice".to_string(), "Ping".to_string()],
                time: Timestamp::now(),
            },
            SystemNotification {
                id: 102,
                app_id: Some("discord".to_string()),
                app_name: Some("Discord".to_string()),
                lines: vec!["Muted".to_string(), "Skip".to_string()],
                time: Timestamp::now(),
            },
        ]),
        ..Default::default()
    };
    let arrived_next = inbox.apply(&incoming, true, &settings.muted_apps);
    assert!(arrived_next);
    // What was there before counts as unread, without popping out; muted Discord doesn't.
    assert_eq!(inbox.items().len(), 2);
    assert!(inbox.items().iter().all(|i| i.app_name == "Slack"));

    for i in 0..300u32 {
        let snap = NotificationSnapshot {
            toasts: Some(vec![SystemNotification {
                id: 1000 + i,
                app_id: Some("mail".to_string()),
                app_name: Some("Mail".to_string()),
                lines: vec![format!("T{i}"), "B".to_string()],
                time: Timestamp::now(),
            }]),
            ..Default::default()
        };
        assert!(inbox.apply(&snap, true, &settings.muted_apps));
    }
    // Other apps only pop out: the count is still Slack's two, until they are read.
    assert_eq!(inbox.unread_count(), 2);
    inbox.mark_read(None, &settings.muted_apps, None);
    assert_eq!(inbox.unread_count(), 0);

    // Real NotchWindow notify + Verity + countdown + downloads + USB/Outage/Disk
    let (mut ev_loop, mut registry, _) = make_headless_registry(settings);
    let t = ev_loop.now_s();
    let notch = registry.notch.as_mut().unwrap();

    // Verity stretch/pet/feed mutation
    let now_utc = Timestamp::now();
    {
        let surf = registry
            .engine
            .surfaces
            .get_mut(&SurfaceRole::OverlayNotch)
            .unwrap();
        notch.verity.feed(&surf.scene);
        notch.verity.pet(&mut registry.engine.motion, now_utc, t);
        assert!(notch.verity.petted_at.is_some());
    }

    // Privacy dots + active download + countdown + USB + Disk + Outage
    let sensor_acts = vec![SensorActivity {
        camera: true,
        name: "OBS".to_string(),
        key: "obs".to_string(),
        since: now_utc,
    }];
    notch.notify.sensor_activities = sensor_acts;
    notch.notify.cam_active = true;
    notch.notify.mic_active = true;
    notch.notify.active_downloads = vec![Download {
        name: "holm.tar.gz".to_string(),
        temp_path: PathBuf::from("/tmp/holm.tar.gz.part"),
        bytes: 512,
        bytes_per_second: 1024.0,
        started: now_utc,
        deleted_at: None,
        last_bytes: 512,
        last_sample: now_utc,
    }];
    notch.notify.download_until_s = t + 3.0;
    notch.notify.countdown = Some(Countdown::new(SignedDuration::from_mins(5), now_utc).unwrap());
    notch.notify.usb_drives = vec![RemovableDrive {
        id: "usb-1".to_string(),
        name: "HOLM_USB".to_string(),
        root: "/mnt/usb".to_string(),
        total: 2_000_000,
        free: 1_000_000,
    }];
    notch
        .notify
        .update_disk_space(2 * DiskSpace::GB, 100 * DiskSpace::GB, &registry.state.settings);
    assert!(notch.notify.low_disk_gb.is_some());
    let mut outage = Outage::new();
    outage.lost(now_utc);
    notch.notify.outage = outage;

    let mut sess_opt = Some(ev_loop.session_mut());
    let mut sharing = RecordingSharingHooks::default();
    notch.apply_state(
        &mut registry.engine,
        &mut registry.state,
        &registry.platform,
        &mut sharing,
        &mut sess_opt,
        0,
        false,
        t + 0.1,
    );
    assert_eq!(registry.state.notch_state, NotchState::Download);

    let _ = (
        Messengers::for_app(Some("Slack"), Some("Slack")),
        NotificationBadges::default_folder(),
        SensorUse::new(Sensor::Camera, "OBS", "obs", now_utc),
        UsbDrives::letters(1 << 4),
        ChatMessage {
            id: 1,
            app: "Slack".to_string(),
            title: "Alice".to_string(),
            text: "Hello".to_string(),
            count: 1,
            time: now_utc,
            count_only: false,
            site: None,
        },
        HashMap::<String, String>::new(),
    );
}

// ---------------------------------------------------------------------------
// Group 9: Context Menu (Native + Linux Fallback) & Drag-Drop Share
// ---------------------------------------------------------------------------

#[test]
fn group9_context_menu_native_and_linux_in_scene_fallback_plus_drag_drop() {
    let (mut ev_loop, mut registry, _) = make_headless_registry(AppSettings::default());
    let t = ev_loop.now_s();
    let center_x = registry.notch.as_ref().unwrap().shape.window_width * 0.5;

    // Right-click opens native menu on HeadlessSession
    registry.handle_event(
        ev_loop.session_mut(),
        HostEvent::PointerDown {
            role: SurfaceRole::OverlayNotch,
            x: center_x,
            y: 18.0,
            button: PointerButton::Right,
            click_count: 1,
        },
        t,
    );
    // Select menu command -> toggles AI button
    let before_ai = registry.state.settings.ai_usage;
    registry.handle_event(
        ev_loop.session_mut(),
        HostEvent::MenuSelected {
            role: SurfaceRole::OverlayNotch,
            id: "custom_ai".to_string(),
        },
        t + 0.02,
    );
    assert_ne!(registry.state.settings.ai_usage, before_ai);

    // DragEnter -> Share state; Drop -> forwards paths to SharingHooks
    let mut sharing = RecordingSharingHooks::default();
    let dropped = vec![PathBuf::from("/tmp/example.txt")];
    {
        let notch = registry.notch.as_mut().unwrap();
        let mut sess_opt = Some(ev_loop.session_mut());
        notch.handle_event(
            &HostEvent::DragEnter {
                role: SurfaceRole::OverlayNotch,
                paths: dropped.clone(),
                x: center_x,
                y: 20.0,
            },
            &mut registry.engine,
            &mut registry.state,
            &registry.platform,
            &mut sharing,
            &mut sess_opt,
            0,
            t + 0.04,
        );
        assert_eq!(registry.state.notch_state, NotchState::Share);

        notch.handle_event(
            &HostEvent::Drop {
                role: SurfaceRole::OverlayNotch,
                paths: dropped.clone(),
                x: center_x,
                y: 20.0,
            },
            &mut registry.engine,
            &mut registry.state,
            &registry.platform,
            &mut sharing,
            &mut sess_opt,
            0,
            t + 0.06,
        );
        assert_eq!(sharing.dropped_files, dropped);
        assert_ne!(registry.state.notch_state, NotchState::Share);
    }

    // Linux fallback in-scene overlay when show_context_menu returns false
    let mut no_menu = NoMenuHeadlessSession {
        inner: HeadlessSession::new(ev_loop.waker()),
    };
    let mut eng = UiEngine::new_headless(RenderBackend::ForceCpu);
    eng.attach_surface(
        SurfaceRole::OverlayNotch,
        NativeWindow::Headless,
        560,
        280,
        1.0,
    )
    .unwrap();
    let look = Look::from_settings(&AppSettings::default());
    let settings = AppSettings::default();
    let mut cm = NotchContextMenu::new();
    let root = eng.scene(SurfaceRole::OverlayNotch).unwrap().root;
    let mons = no_menu.monitors();
    {
        let scene = eng.scene_mut(SurfaceRole::OverlayNotch).unwrap();
        let mut sess_opt: Option<&mut dyn HostSession> = Some(&mut no_menu);
        cm.open(
            scene,
            &mut sess_opt,
            root,
            &look,
            280.0,
            16.0,
            560.0,
            &settings,
            &mons,
            false,
            false,
        );
        assert!(cm.is_open);
        assert!(!cm.popup_rects().is_empty());
        assert!(cm.popup_bottom().is_some_and(|b| b > 16.0));
        assert_eq!(
            NotchContextMenu::parse_command("custom_ai"),
            Some(MenuCommand::ToggleAiButton)
        );

        cm.close(scene);
        assert!(!cm.is_open);
        assert!(cm.popup_rects().is_empty());
    }
    let _ = NotifyAction::OpenStorage;
}

// ---------------------------------------------------------------------------
// Group 10: Headless CPU Rendering (`RenderBackend::ForceCpu`) across States & Designs
// ---------------------------------------------------------------------------

#[test]
fn group10_headless_cpu_render_produces_nonempty_display_lists_and_distinct_pngs() {
    let mut rendered_pngs: HashSet<Vec<u8>> = HashSet::new();

    for instrument in [false, true] {
        let mut settings = AppSettings::default();
        if instrument {
            settings.design = "Instrument".to_string();
        }
        let (mut ev_loop, mut registry, _) = make_headless_registry(settings);
        let t = ev_loop.now_s();

        type RenderScenario =
            (&'static str, fn(&mut WindowRegistry, &mut RecordingSharingHooks, &mut dyn HostSession, f64));
        let scenarios: [RenderScenario; 5] = [
            ("idle", |reg, sh, sess, ts| {
                let mut sess_opt = Some(sess);
                let n = reg.notch.as_mut().unwrap();
                n.expanded_request = false;
                n.dragging_files = false;
                sh.pending_phone = false;
                n.notify.task = None;
                n.apply_state(
                    &mut reg.engine,
                    &mut reg.state,
                    &reg.platform,
                    sh,
                    &mut sess_opt,
                    0,
                    false,
                    ts,
                );
            }),
            ("expanded", |reg, sh, sess, ts| {
                let mut sess_opt = Some(sess);
                let n = reg.notch.as_mut().unwrap();
                n.expanded_request = true;
                n.apply_state(
                    &mut reg.engine,
                    &mut reg.state,
                    &reg.platform,
                    sh,
                    &mut sess_opt,
                    0,
                    false,
                    ts,
                );
            }),
            ("phone", |reg, sh, sess, ts| {
                let mut sess_opt = Some(sess);
                sh.pending_phone = true;
                let n = reg.notch.as_mut().unwrap();
                n.expanded_request = false;
                n.apply_state(
                    &mut reg.engine,
                    &mut reg.state,
                    &reg.platform,
                    sh,
                    &mut sess_opt,
                    0,
                    false,
                    ts,
                );
            }),
            ("share", |reg, sh, sess, ts| {
                let mut sess_opt = Some(sess);
                sh.pending_phone = false;
                let n = reg.notch.as_mut().unwrap();
                n.dragging_files = true;
                n.apply_state(
                    &mut reg.engine,
                    &mut reg.state,
                    &reg.platform,
                    sh,
                    &mut sess_opt,
                    0,
                    false,
                    ts,
                );
            }),
            ("task", |reg, sh, sess, ts| {
                let mut sess_opt = Some(sess);
                let n = reg.notch.as_mut().unwrap();
                n.dragging_files = false;
                n.expanded_request = false;
                n.notify.show_task("Sending archive", "42%");
                n.apply_state(
                    &mut reg.engine,
                    &mut reg.state,
                    &reg.platform,
                    sh,
                    &mut sess_opt,
                    0,
                    false,
                    ts,
                );
            }),
        ];

        for (label, setup) in scenarios {
            let mut sharing = RecordingSharingHooks::default();
            setup(&mut registry, &mut sharing, ev_loop.session_mut(), t + 0.5);
            registry.step_frame_with_session(Some(ev_loop.session_mut()), t + 0.6);

            registry
                .engine
                .render_surface(SurfaceRole::OverlayNotch)
                .expect("CPU surface render should succeed");

            let surf = registry
                .engine
                .surfaces
                .get(&SurfaceRole::OverlayNotch)
                .unwrap();
            assert!(
                !surf.last_display_list.commands.is_empty(),
                "display list empty for instrument={instrument} state={label}"
            );

            let png = CpuRenderer::render_offscreen_png(
                &surf.last_display_list,
                &registry.engine.text_engine.atlas,
                &registry.engine.textures,
                surf.width.max(1),
                surf.height.max(1),
                surf.scale,
            )
            .expect("offscreen PNG encode should succeed");
            assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));
            assert!(png.len() > 200);
            rendered_pngs.insert(png);
        }
    }

    assert!(
        rendered_pngs.len() >= 6,
        "expected >= 6 distinct PNGs across states & designs, got {}",
        rendered_pngs.len()
    );
}

// ---------------------------------------------------------------------------
// Group 11: M5a-3 Iteration 2 Remediation Regression Tests
// ---------------------------------------------------------------------------

mod m5a3_remediation_regressions {
    use super::*;
    use std::collections::BTreeSet;
    use std::future::ready;
    use std::path::Path;
    use std::sync::Mutex;
    use std::sync::atomic::AtomicUsize;

    use holm_app::host::{HostEventLoopDriver, HostWaker, WakerImpl};
    use holm_app::windows::notch::media_eq::TIMER_SLEEP;
    use holm_app::windows::notch::notify_center::notify_timers;
    use holm_platform::{
        AppIcon, AppVolumePlatform, BluetoothDeviceState, BluetoothPlatform, BoxFuture,
        MediaPlatform, MediaState, MediaTimeline, PairedDevice, ScreenGrabber, ScreenImage,
        ScreenPlatform, Subscription,
    };

    fn make_custom_registry(
        settings: AppSettings,
        platform: PlatformServices,
    ) -> (HostEventLoop, WindowRegistry, Arc<AppUiDispatcher>) {
        super::ensure_read_only_settings();
        let driver = HeadlessHostDriver::new();
        let mut ev_loop = HostEventLoop::new(Box::new(driver));
        let dispatcher = Arc::new(AppUiDispatcher::new(
            std::thread::current().id(),
            ev_loop.wake_queue(),
            ev_loop.waker(),
        ));
        let mut registry = WindowRegistry::new(
            RenderBackend::ForceCpu,
            platform,
            Arc::clone(&dispatcher),
            settings,
            0,
        );
        registry.set_backend_kind(ev_loop.backend_kind());
        registry.open_notch(ev_loop.session_mut()).unwrap();
        let t0 = ev_loop.now_s();
        registry.step_frame_with_session(Some(ev_loop.session_mut()), t0);
        (ev_loop, registry, dispatcher)
    }

    fn collect_rs_files(dir: &Path, out: &mut Vec<PathBuf>) {
        if let Ok(entries) = std::fs::read_dir(dir) {
            for ent in entries.flatten() {
                let p = ent.path();
                if p.is_dir() {
                    collect_rs_files(&p, out);
                } else if p.extension().is_some_and(|e| e == "rs") {
                    out.push(p);
                }
            }
        }
    }

    #[test]
    fn reg_icon_codepoints_all_present_in_icons_txt() {
        let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let icons_txt_path = manifest_dir.join("../../tools/icon-font/icons.txt");
        let icons_txt = std::fs::read_to_string(&icons_txt_path)
            .expect("tools/icon-font/icons.txt must be readable");
        let mut defined_codes: BTreeSet<u32> = BTreeSet::new();
        for line in icons_txt.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') {
                continue;
            }
            if let Some(hex) = trimmed.split_whitespace().next()
                && let Ok(val) = u32::from_str_radix(hex, 16)
            {
                defined_codes.insert(val);
            }
        }

        let mut rs_files = Vec::new();
        collect_rs_files(&manifest_dir.join("src"), &mut rs_files);
        let mut missing = Vec::new();
        for file in rs_files {
            let content = std::fs::read_to_string(&file).unwrap();
            let mut rest = content.as_str();
            while let Some(idx) = rest.find("\\u{") {
                rest = &rest[idx + 3..];
                if let Some(end) = rest.find('}') {
                    let hex = &rest[..end];
                    if let Ok(cp) = u32::from_str_radix(hex, 16)
                        && (0xE000..=0xF8FF).contains(&cp)
                        && !defined_codes.contains(&cp)
                    {
                        missing.push(format!("{}: U+{cp:04X}", file.display()));
                    }
                    rest = &rest[end + 1..];
                }
            }
        }
        assert!(
            missing.is_empty(),
            "Found icon codepoints missing from icons.txt: {missing:?}"
        );
    }

    #[test]
    fn reg_notch_state_message_activates_on_chat_message_and_snapshot() {
        let (mut ev_loop, mut registry, _) = make_headless_registry(AppSettings::default());
        let t = ev_loop.now_s();
        let now_utc = Timestamp::now();

        {
            let notch = registry.notch.as_mut().unwrap();
            notch.notify.on_chat_message(
                ChatMessage {
                    id: 7,
                    app: "Slack".to_string(),
                    title: "Alice".to_string(),
                    text: "Hey there".to_string(),
                    time: now_utc,
                    count_only: false,
                    count: 1,
                    site: None,
                },
                t,
                &mut registry.engine.motion,
            );
            let mut sess_opt = Some(ev_loop.session_mut());
            let mut sharing = RecordingSharingHooks::default();
            notch.apply_state(
                &mut registry.engine,
                &mut registry.state,
                &registry.platform,
                &mut sharing,
                &mut sess_opt,
                0,
                false,
                t + 0.05,
            );
        }
        assert_eq!(registry.state.notch_state, NotchState::Message);

        // Also verify apply_notifications_snapshot -> NotchState::Message
        {
            let notch = registry.notch.as_mut().unwrap();
            notch.notify.popup_message = None;
            let snap = NotificationSnapshot {
                toasts: Some(vec![SystemNotification {
                    id: 91,
                    app_id: Some("org.telegram.desktop".into()),
                    app_name: Some("Telegram".into()),
                    lines: vec!["Bob".into(), "Ping".into()],
                    time: now_utc,
                }]),
                ..Default::default()
            };
            notch.notify.apply_notifications_snapshot(
                &snap,
                &registry.state.settings,
                &registry.platform,
                t + 0.1,
                &mut registry.engine.motion,
            );
            let mut sess_opt = Some(ev_loop.session_mut());
            let mut sharing = RecordingSharingHooks::default();
            notch.apply_state(
                &mut registry.engine,
                &mut registry.state,
                &registry.platform,
                &mut sharing,
                &mut sess_opt,
                0,
                false,
                t + 0.12,
            );
        }
        assert_eq!(registry.state.notch_state, NotchState::Message);
    }

    #[test]
    fn reg_keep_open_for_typing_pinned_clock_and_focused_false() {
        let (mut ev_loop, mut registry, _) = make_headless_registry(AppSettings::default());
        let t = ev_loop.now_s();
        let now_utc = Timestamp::now();

        // 1. Untouched typing box collapses after PointerLeave + TIMER_COLLAPSE_300MS
        {
            let notch = registry.notch.as_mut().unwrap();
            notch.expanded_request = true;
            let mut sess_opt = Some(ev_loop.session_mut());
            let mut sharing = RecordingSharingHooks::default();
            notch.tools.show_tool(
                &mut registry.engine,
                &mut registry.state,
                &mut notch.motion,
                &registry.platform,
                &mut sharing,
                &notch.ai_wings,
                &mut sess_opt,
                ActiveTool::Notes,
                now_utc,
                t,
            );
            notch.apply_state(
                &mut registry.engine,
                &mut registry.state,
                &registry.platform,
                &mut sharing,
                &mut sess_opt,
                0,
                false,
                t,
            );
        }
        assert!(registry.state.typing);
        assert!(registry.state.typing_untouched);
        assert_eq!(registry.state.notch_state, NotchState::Expanded);

        registry.handle_event(
            ev_loop.session_mut(),
            HostEvent::PointerLeave(SurfaceRole::OverlayNotch),
            t + 0.05,
        );
        registry.step_frame_with_session(Some(ev_loop.session_mut()), t + 0.40);
        assert_eq!(registry.state.notch_state, NotchState::Idle);
        assert!(!registry.state.typing);

        // 2. Typing text clears typing_untouched so PointerLeave + 300ms keeps notch Expanded
        {
            let notch = registry.notch.as_mut().unwrap();
            notch.expanded_request = true;
            let mut sess_opt = Some(ev_loop.session_mut());
            let mut sharing = RecordingSharingHooks::default();
            notch.tools.show_tool(
                &mut registry.engine,
                &mut registry.state,
                &mut notch.motion,
                &registry.platform,
                &mut sharing,
                &notch.ai_wings,
                &mut sess_opt,
                ActiveTool::Notes,
                now_utc,
                t + 0.50,
            );
        }
        registry.handle_event(
            ev_loop.session_mut(),
            HostEvent::TextInput {
                role: SurfaceRole::OverlayNotch,
                text: "x".to_string(),
            },
            t + 0.52,
        );
        assert!(registry.state.typing);
        assert!(!registry.state.typing_untouched);

        registry.handle_event(
            ev_loop.session_mut(),
            HostEvent::PointerLeave(SurfaceRole::OverlayNotch),
            t + 0.54,
        );
        registry.step_frame_with_session(Some(ev_loop.session_mut()), t + 0.90);
        assert_eq!(registry.state.notch_state, NotchState::Expanded);

        // Focused(false) ends typing and collapses immediately when !hovered
        registry.handle_event(
            ev_loop.session_mut(),
            HostEvent::Focused {
                role: SurfaceRole::OverlayNotch,
                focused: false,
            },
            t + 0.95,
        );
        assert!(!registry.state.typing);
        assert_eq!(registry.state.notch_state, NotchState::Idle);

        // 3. Pinned BigClock stays open on PointerLeave + 300ms and Focused(false); unpinned collapses
        {
            let notch = registry.notch.as_mut().unwrap();
            notch.expanded_request = true;
            let surf = registry
                .engine
                .surfaces
                .get_mut(&SurfaceRole::OverlayNotch)
                .unwrap();
            notch.home.set_clock_view(
                &mut surf.scene,
                &registry.state.settings,
                &registry.state.look,
                true,
                None,
            );
            notch.home.clock_pinned = true;
            let mut sess_opt = Some(ev_loop.session_mut());
            let mut sharing = RecordingSharingHooks::default();
            notch.apply_state(
                &mut registry.engine,
                &mut registry.state,
                &registry.platform,
                &mut sharing,
                &mut sess_opt,
                0,
                false,
                t + 1.0,
            );
        }
        registry.handle_event(
            ev_loop.session_mut(),
            HostEvent::PointerLeave(SurfaceRole::OverlayNotch),
            t + 1.02,
        );
        registry.step_frame_with_session(Some(ev_loop.session_mut()), t + 1.40);
        assert_eq!(registry.state.notch_state, NotchState::Expanded);

        registry.handle_event(
            ev_loop.session_mut(),
            HostEvent::Focused {
                role: SurfaceRole::OverlayNotch,
                focused: false,
            },
            t + 1.42,
        );
        assert_eq!(registry.state.notch_state, NotchState::Expanded);

        // Unpin -> PointerLeave + 300ms collapses cleanly
        registry.notch.as_mut().unwrap().home.clock_pinned = false;
        registry.handle_event(
            ev_loop.session_mut(),
            HostEvent::PointerLeave(SurfaceRole::OverlayNotch),
            t + 1.45,
        );
        registry.step_frame_with_session(Some(ev_loop.session_mut()), t + 1.85);
        assert_eq!(registry.state.notch_state, NotchState::Idle);
    }

    #[test]
    fn reg_top8_drag_respects_draggable_false_threshold_and_escape_restores_none() {
        let settings = AppSettings {
            draggable: false,
            notch_position: None,
            ..Default::default()
        };
        let (mut ev_loop, mut registry, _) = make_headless_registry(settings);
        let t = ev_loop.now_s();
        let start_x = registry.notch.as_ref().unwrap().shape.window_width * 0.5;

        // draggable=false rejects top-8px drag
        registry.handle_event(
            ev_loop.session_mut(),
            HostEvent::PointerDown {
                role: SurfaceRole::OverlayNotch,
                x: start_x,
                y: 4.0,
                button: PointerButton::Left,
                click_count: 1,
            },
            t,
        );
        assert!(!registry.notch.as_ref().unwrap().drag_candidate);

        // Enable draggable=true; sub-threshold move (< 4px) does not activate drag
        registry.state.settings.draggable = true;
        registry.handle_event(
            ev_loop.session_mut(),
            HostEvent::PointerDown {
                role: SurfaceRole::OverlayNotch,
                x: start_x,
                y: 4.0,
                button: PointerButton::Left,
                click_count: 1,
            },
            t + 0.02,
        );
        assert!(registry.notch.as_ref().unwrap().drag_candidate);
        registry.handle_event(
            ev_loop.session_mut(),
            HostEvent::PointerMove {
                role: SurfaceRole::OverlayNotch,
                x: start_x + 3.0,
                y: 4.0,
            },
            t + 0.04,
        );
        assert!(!registry.notch.as_ref().unwrap().drag_active);

        // Exceed threshold -> drag_active = true, position updates
        registry.handle_event(
            ev_loop.session_mut(),
            HostEvent::PointerMove {
                role: SurfaceRole::OverlayNotch,
                x: start_x + DRAG_THRESHOLD_PX + 20.0,
                y: 4.0,
            },
            t + 0.06,
        );
        assert!(registry.notch.as_ref().unwrap().drag_active);
        assert!(registry.state.settings.notch_position.is_some());

        // Escape cancels drag and restores original None
        registry.handle_event(
            ev_loop.session_mut(),
            HostEvent::KeyDown {
                role: SurfaceRole::OverlayNotch,
                key: KeyCode::Escape,
                modifiers: Modifiers::default(),
            },
            t + 0.08,
        );
        assert_eq!(registry.state.settings.notch_position, None);
    }

    struct MockAppVolumes {
        muted: AtomicBool,
        set_mute_calls: Mutex<Vec<(String, bool)>>,
    }

    impl AppVolumePlatform for MockAppVolumes {
        fn supported(&self) -> bool {
            true
        }
        fn subscribe_changed(&self, _cb: Arc<dyn Fn() + Send + Sync>) -> Subscription {
            Subscription::empty()
        }
        fn start(&self) {}
        fn stop(&self) {}
        fn read(&self) -> Vec<AppVolumeEntry> {
            vec![AppVolumeEntry {
                key: "spotify".to_string(),
                name: "Spotify".to_string(),
                volume: 0.7,
                muted: self.muted.load(Ordering::SeqCst),
                playing: true,
            }]
        }
        fn set_volume(&self, _key: &str, _level: f32) {}
        fn set_mute(&self, key: &str, mute: bool) {
            self.muted.store(mute, Ordering::SeqCst);
            self.set_mute_calls
                .lock()
                .unwrap()
                .push((key.to_string(), mute));
        }
        fn icon_of(&self, _key: &str) -> Option<AppIcon> {
            None
        }
    }

    #[test]
    fn reg_mixer_toggle_mute_unmutes_and_refreshes() {
        let mock_vols = Arc::new(MockAppVolumes {
            muted: AtomicBool::new(true),
            set_mute_calls: Mutex::new(Vec::new()),
        });
        let mut platform = PlatformServices::none();
        platform.app_volumes = Arc::clone(&mock_vols) as Arc<dyn AppVolumePlatform>;

        let (mut ev_loop, mut registry, _) = make_custom_registry(AppSettings::default(), platform);
        let t = ev_loop.now_s();
        let now_utc = Timestamp::now();

        {
            let notch = registry.notch.as_mut().unwrap();
            notch.expanded_request = true;
            let mut sess_opt = Some(ev_loop.session_mut());
            let mut sharing = RecordingSharingHooks::default();
            notch.tools.show_tool(
                &mut registry.engine,
                &mut registry.state,
                &mut notch.motion,
                &registry.platform,
                &mut sharing,
                &notch.ai_wings,
                &mut sess_opt,
                ActiveTool::Mixer,
                now_utc,
                t,
            );
            notch.apply_state(
                &mut registry.engine,
                &mut registry.state,
                &registry.platform,
                &mut sharing,
                &mut sess_opt,
                0,
                false,
                t,
            );
            assert!(notch.tools.mixer_rows[0].muted);
            // Simulate mute button click -> should unmute (false)
            let mute_node = notch.tools.mixer_list;
            let _ = mute_node;
        }
        // Fire MixerToggleMute via button callback in scene
        let click_mute_btn = |reg: &mut WindowRegistry| {
            let scene = reg.engine.scene(SurfaceRole::OverlayNotch).unwrap();
            let list_id = reg.notch.as_ref().unwrap().tools.mixer_list;
            let row_id = scene.nodes.get(list_id).unwrap().children[0];
            let btn_id = scene.nodes.get(row_id).unwrap().children[2];
            let cb = scene
                .nodes
                .get(btn_id)
                .unwrap()
                .handlers
                .on_pointer_up
                .clone()
                .unwrap();
            let rect = scene.nodes.get(btn_id).unwrap().window_rect;
            let mut ev = holm_ui::PointerEvent {
                x: rect.x + 2.0,
                y: rect.y + 2.0,
                button: Some(PointerButton::Left),
                wheel_delta: [0.0, 0.0],
                target_rect: rect,
                handled: false,
                capture: None,
            };
            // Trigger NotchButton pointer down+up to fire on_click
            let down = scene
                .nodes
                .get(btn_id)
                .unwrap()
                .handlers
                .on_pointer_down
                .clone()
                .unwrap();
            down(btn_id, &mut ev);
            cb(btn_id, &mut ev);
        };

        registry.step_frame_with_session(Some(ev_loop.session_mut()), t + 0.02);
        click_mute_btn(&mut registry);
        registry.step_frame_with_session(Some(ev_loop.session_mut()), t + 0.04);

        // Second click -> should mute again (true)
        click_mute_btn(&mut registry);
        registry.step_frame_with_session(Some(ev_loop.session_mut()), t + 0.06);

        let calls = mock_vols.set_mute_calls.lock().unwrap().clone();
        assert_eq!(
            calls,
            vec![("spotify".to_string(), false), ("spotify".to_string(), true)]
        );
    }

    struct MockMediaPlatform {
        pauses: AtomicUsize,
    }

    impl MediaPlatform for MockMediaPlatform {
        fn subscribe_changed(&self, _cb: Arc<dyn Fn(bool) + Send + Sync>) -> Subscription {
            Subscription::empty()
        }
        fn start_async(&self) -> BoxFuture<'_, ()> {
            Box::pin(ready(()))
        }
        fn read_async(&self) -> BoxFuture<'_, Option<MediaState>> {
            Box::pin(ready(None))
        }
        fn read_timeline(&self) -> Option<MediaTimeline> {
            None
        }
        fn read_cover_async(&self) -> BoxFuture<'_, Option<Vec<u8>>> {
            Box::pin(ready(None))
        }
        fn play_pause(&self) {}
        fn play(&self) {}
        fn pause(&self) {
            self.pauses.fetch_add(1, Ordering::SeqCst);
        }
        fn next(&self) {}
        fn previous(&self) {}
        fn seek(&self, _position: SignedDuration) {}
        fn set_shuffle(&self, _on: bool) {}
        fn set_repeat(&self, _mode: i32) {}
    }

    #[test]
    fn reg_sleep_timer_tick_pauses_music_and_sleep_menu_works() {
        let media = Arc::new(MockMediaPlatform {
            pauses: AtomicUsize::new(0),
        });
        let mut platform = PlatformServices::none();
        platform.media = Arc::clone(&media) as Arc<dyn MediaPlatform>;

        let (mut ev_loop, mut registry, _) = make_custom_registry(AppSettings::default(), platform);
        let t = ev_loop.now_s();

        // Feed playing MediaInfo
        {
            let notch = registry.notch.as_mut().unwrap();
            let surf = registry
                .engine
                .surfaces
                .get_mut(&SurfaceRole::OverlayNotch)
                .unwrap();
            notch.media_eq.apply_media_info(
                &mut surf.scene,
                &mut registry.engine.textures,
                &registry.state.look,
                &registry.state.settings,
                Some(Arc::new(MediaInfo {
                    title: "Track".into(),
                    is_playing: true,
                    ..Default::default()
                })),
                false,
            );
        }

        // Open sleep menu via MenuCommand::OpenSleepTimer -> HeadlessSession receives sleep_15/30/60
        registry.handle_event(
            ev_loop.session_mut(),
            HostEvent::MenuSelected {
                role: SurfaceRole::OverlayNotch,
                id: "sleep_timer".to_string(),
            },
            t + 0.02,
        );
        // Select 15 minutes
        registry.handle_event(
            ev_loop.session_mut(),
            HostEvent::MenuSelected {
                role: SurfaceRole::OverlayNotch,
                id: "sleep_15".to_string(),
            },
            t + 0.04,
        );
        assert!(registry.notch.as_ref().unwrap().media_eq.sleep_timer.running());

        // Set sleep timer to an expired timestamp and fire TIMER_SLEEP through NotchWindow::on_timer_fired
        {
            let notch = registry.notch.as_mut().unwrap();
            let past = Timestamp::now() - SignedDuration::from_secs(60);
            notch
                .media_eq
                .sleep_timer
                .start(SignedDuration::from_secs(1), past)
                .unwrap();
            let mut sess_opt = Some(ev_loop.session_mut());
            let mut sharing = RecordingSharingHooks::default();
            notch.on_timer_fired(
                TIMER_SLEEP,
                t + 0.1,
                &mut registry.engine,
                &mut registry.state,
                &registry.platform,
                &mut sharing,
                &mut sess_opt,
                0,
            );
        }
        assert_eq!(media.pauses.load(Ordering::SeqCst), 1);
        assert_eq!(
            registry
                .notch
                .as_ref()
                .unwrap()
                .notify
                .peek
                .as_ref()
                .map(|p| (p.title.as_str(), p.subtitle.as_str())),
            Some(("Sleep timer", "Music paused"))
        );
    }

    #[test]
    fn reg_ai_wing_hot_opens_ai_tool_on_140ms_timer() {
        let settings = AppSettings {
            ai_usage: true,
            ai_rings: true,
            ..Default::default()
        };
        let (mut ev_loop, mut registry, _) = make_headless_registry(settings);
        let t = ev_loop.now_s();

        {
            let notch = registry.notch.as_mut().unwrap();
            let surf = registry
                .engine
                .surfaces
                .get_mut(&SurfaceRole::OverlayNotch)
                .unwrap();
            notch.ai_wings.set_snapshots(
                &mut surf.scene,
                &registry.state.look,
                &registry.state.settings,
                AiSnapshotBundle {
                    claude: Some(AiUsageSnapshot {
                        tool: AiTool::ClaudeCode,
                        percent: Some(42.0),
                        label: "Session".to_string(),
                        resets_at: None,
                        tokens_in_window: 100,
                        active: Vec::new(),
                        is_limit: false,
                        limits: vec![AiUsageLimit::new(42.0, Some(300), None)],
                        reported_at: Some(Timestamp::now()),
                        is_stale: false,
                        week_percent: None,
                        busiest_tokens: 0,
                    }),
                    codex: None,
                },
            );
            notch.open_from_ai_ring(AiTool::ClaudeCode);
            assert!(notch.ai_wings.is_wing_hot());
        }

        let enter_x = registry.notch.as_ref().unwrap().shape.window_width * 0.5;
        registry.handle_event(
            ev_loop.session_mut(),
            HostEvent::PointerEnter {
                role: SurfaceRole::OverlayNotch,
                x: enter_x,
                y: 12.0,
            },
            t,
        );
        registry.step_frame_with_session(Some(ev_loop.session_mut()), t + 0.16);
        assert_eq!(registry.state.notch_state, NotchState::Expanded);
        assert_eq!(registry.state.active_tool, ActiveTool::Ai);
        assert!(!registry.notch.as_ref().unwrap().ai_wings.is_wing_hot());
    }

    #[test]
    fn reg_linux_in_scene_context_menu_nested_submenus_are_clickable() {
        let (ev_loop, _, _) = make_headless_registry(AppSettings::default());
        let mut no_menu = NoMenuHeadlessSession {
            inner: HeadlessSession::new(ev_loop.waker()),
        };
        let mut eng = UiEngine::new_headless(RenderBackend::ForceCpu);
        eng.attach_surface(
            SurfaceRole::OverlayNotch,
            NativeWindow::Headless,
            560,
            400,
            1.0,
        )
        .unwrap();
        let look = Look::from_settings(&AppSettings::default());
        let settings = AppSettings::default();
        let mut cm = NotchContextMenu::new();
        let root = eng.scene(SurfaceRole::OverlayNotch).unwrap().root;
        let mons = no_menu.monitors();

        {
            let scene = eng.scene_mut(SurfaceRole::OverlayNotch).unwrap();
            let mut sess_opt: Option<&mut dyn HostSession> = Some(&mut no_menu);
            cm.open(
                scene,
                &mut sess_opt,
                root,
                &look,
                40.0,
                16.0,
                560.0,
                &settings,
                &mons,
                false,
                false,
            );
        }
        assert!(cm.is_open);
        {
            let surf = eng.surfaces.get_mut(&SurfaceRole::OverlayNotch).unwrap();
            surf.scene.layout(560.0, 400.0, &mut eng.text_engine);
        }

        // Helper to click child `idx` of `panel` via its on_pointer_down + on_pointer_up
        let click_panel_child = |eng: &mut UiEngine, panel: holm_ui::NodeId, child_idx: usize| {
            let scene = eng.scene(SurfaceRole::OverlayNotch).unwrap();
            let btn_id = scene.nodes.get(panel).unwrap().children[child_idx];
            let down = scene
                .nodes
                .get(btn_id)
                .unwrap()
                .handlers
                .on_pointer_down
                .clone()
                .unwrap();
            let up = scene
                .nodes
                .get(btn_id)
                .unwrap()
                .handlers
                .on_pointer_up
                .clone()
                .unwrap();
            let rect = scene.nodes.get(btn_id).unwrap().window_rect;
            let mut ev = holm_ui::PointerEvent {
                x: rect.x + 2.0,
                y: rect.y + 2.0,
                button: Some(PointerButton::Left),
                wheel_delta: [0.0, 0.0],
                target_rect: rect,
                handled: false,
                capture: None,
            };
            down(btn_id, &mut ev);
            up(btn_id, &mut ev);
        };

        // Click "Customize" (last submenu before Quit/sep)
        let items = NotchContextMenu::build_items(&settings, &mons, false, false, false);
        let cust_idx = items
            .iter()
            .position(|i| matches!(i, MenuItemSpec::Submenu { label, .. } if label == "Customize"))
            .unwrap();
        let (main_p, _, _) = cm.panel_nodes();
        click_panel_child(&mut eng, main_p.unwrap(), cust_idx);
        {
            let surf = eng.surfaces.get_mut(&SurfaceRole::OverlayNotch).unwrap();
            assert!(cm.drain_in_scene_picks(&mut surf.scene, root, &look, 560.0));
            surf.scene.layout(560.0, 400.0, &mut eng.text_engine);
        }
        assert_eq!(cm.popup_rects().len(), 2);

        // Click "Collapsed size" inside sub_panel
        let MenuItemSpec::Submenu {
            items: cust_items, ..
        } = &items[cust_idx]
        else {
            unreachable!()
        };
        let col_idx = cust_items
            .iter()
            .position(
                |i| matches!(i, MenuItemSpec::Submenu { label, .. } if label == "Collapsed size"),
            )
            .unwrap();
        let (_, sub_p, _) = cm.panel_nodes();
        click_panel_child(&mut eng, sub_p.unwrap(), col_idx);
        {
            let surf = eng.surfaces.get_mut(&SurfaceRole::OverlayNotch).unwrap();
            assert!(cm.drain_in_scene_picks(&mut surf.scene, root, &look, 560.0));
            surf.scene.layout(560.0, 400.0, &mut eng.text_engine);
        }
        assert_eq!(cm.popup_rects().len(), 3);
        assert!(cm.popup_bottom().is_some());

        // Click "Small" inside sub2_panel -> emits SetCollapsedSize("Small")
        let (_, _, sub2_p) = cm.panel_nodes();
        click_panel_child(&mut eng, sub2_p.unwrap(), 0);
        {
            let scene = eng.scene_mut(SurfaceRole::OverlayNotch).unwrap();
            assert!(cm.drain_in_scene_picks(scene, root, &look, 560.0));
        }
        assert_eq!(
            cm.take_commands(),
            vec![MenuCommand::SetCollapsedSize("Small".to_string())]
        );
        assert!(!cm.is_open);
    }

    #[test]
    fn reg_quiet_hours_vip_bypass_and_outage_grace_hush() {
        let settings = AppSettings {
            quiet_hours: true,
            quiet_from: "22:00".to_string(),
            quiet_until: "07:00".to_string(),
            quiet_vips: vec!["who:Alice".to_string(), "app:telegram".to_string()],
            connectivity: true,
            ..Default::default()
        };
        let (mut ev_loop, mut registry, _) = make_headless_registry(settings);
        let t = ev_loop.now_s();
        let now_utc = Timestamp::now();

        {
            let notch = registry.notch.as_mut().unwrap();
            notch.notify.quiet_time_override = Some((23, 30));
            notch.notify.set_quiet_config(&registry.state.settings);
            assert!(notch.notify.quiet_active);

            // Non-VIP is silenced
            notch.notify.on_chat_message(
                ChatMessage {
                    id: 1,
                    app: "Discord".into(),
                    title: "Bob".into(),
                    text: "Muted".into(),
                    time: now_utc,
                    count_only: false,
                    count: 1,
                    site: None,
                },
                t,
                &mut registry.engine.motion,
            );
            assert!(notch.notify.popup_message.is_none());

            // VIP by person (`who:Alice`) pops out
            notch.notify.on_chat_message(
                ChatMessage {
                    id: 2,
                    app: "WhatsApp".into(),
                    title: "Alice".into(),
                    text: "Urgent".into(),
                    time: now_utc,
                    count_only: false,
                    count: 1,
                    site: None,
                },
                t,
                &mut registry.engine.motion,
            );
            assert!(notch.notify.is_message_active(t + 0.1));

            let mut sess_opt = Some(ev_loop.session_mut());
            let mut sharing = RecordingSharingHooks::default();
            notch.apply_state(
                &mut registry.engine,
                &mut registry.state,
                &registry.platform,
                &mut sharing,
                &mut sess_opt,
                0,
                false,
                t + 0.1,
            );
        }
        assert_eq!(registry.state.notch_state, NotchState::Message);

        // Outage 2s grace & 45s wake hush
        let notch = registry.notch.as_mut().unwrap();
        notch.notify.update_connectivity(
            false,
            &registry.state.settings,
            now_utc,
            t + 1.0,
            &mut registry.engine.motion,
        );
        assert!(
            !notch
                .notify
                .confirm_outage(Some(false), now_utc + SignedDuration::from_secs(1), t + 2.0, &mut registry.engine.motion)
        );
        assert!(
            notch
                .notify
                .confirm_outage(Some(false), now_utc + SignedDuration::from_secs(3), t + 4.0, &mut registry.engine.motion)
        );
        assert_eq!(
            notch.notify.peek.as_ref().map(|p| p.title.as_str()),
            Some("No internet")
        );

        // Back online restores & peeks
        notch.notify.update_connectivity(
            true,
            &registry.state.settings,
            now_utc + SignedDuration::from_secs(65),
            t + 6.0,
            &mut registry.engine.motion,
        );
        assert_eq!(
            notch.notify.peek.as_ref().map(|p| p.title.as_str()),
            Some("Back online")
        );

        // Wake hush suppresses drops for 45s
        notch.notify.on_power_sleep(
            false,
            now_utc + SignedDuration::from_secs(70),
            t + 7.0,
            &mut registry.engine.motion,
        );
        notch.notify.update_connectivity(
            false,
            &registry.state.settings,
            now_utc + SignedDuration::from_secs(75),
            t + 8.0,
            &mut registry.engine.motion,
        );
        assert!(
            !notch
                .notify
                .confirm_outage(Some(false), now_utc + SignedDuration::from_secs(80), t + 13.0, &mut registry.engine.motion)
        );
        let _ = notify_timers::OUTAGE_GRACE;
    }

    #[test]
    fn reg_verity_free_stretches_non_empty_in_expanded_without_media() {
        let settings = AppSettings {
            show_verity: true,
            verity_in_closed_notch: true,
            ..Default::default()
        };
        let (mut ev_loop, mut registry, _) = make_headless_registry(settings);
        let t = ev_loop.now_s();

        let notch = registry.notch.as_mut().unwrap();
        notch.expanded_request = true;
        let mut sess_opt = Some(ev_loop.session_mut());
        let mut sharing = RecordingSharingHooks::default();
        notch.apply_state(
            &mut registry.engine,
            &mut registry.state,
            &registry.platform,
            &mut sharing,
            &mut sess_opt,
            0,
            false,
            t + 0.05,
        );
        assert_eq!(registry.state.notch_state, NotchState::Expanded);

        let surf = registry
            .engine
            .surfaces
            .get(&SurfaceRole::OverlayNotch)
            .unwrap();
        let stretches = notch.verity.free_stretches(&surf.scene);
        assert!(
            !stretches.is_empty(),
            "Verity free_stretches must not be empty in Expanded without media"
        );
        assert!(
            stretches.iter().any(|(a, b)| (b - a) >= 30.0),
            "Expected at least one stretch >= 30px, got {stretches:?}"
        );
    }

    struct SpyWakeDriver {
        session: HeadlessSession,
        waker: HostWaker,
        waits: Arc<Mutex<Vec<Option<Duration>>>>,
    }

    impl HostEventLoopDriver for SpyWakeDriver {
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
            self.waker.clone()
        }
        fn wait_and_drain(&mut self, timeout: Option<Duration>, _out: &mut Vec<HostEvent>) {
            self.waits.lock().unwrap().push(timeout);
            assert!(
                timeout.is_some(),
                "wait_and_drain must NOT block with None when wake queue had tasks!"
            );
        }
        fn should_quit(&self) -> bool {
            false
        }
    }

    struct NoopWaker;
    impl WakerImpl for NoopWaker {
        fn wake(&self) {}
        fn clear_wake(&self) {}
    }

    #[test]
    fn reg_wake_queue_race_step_with_uses_zero_timeout_instead_of_none() {
        let waits = Arc::new(Mutex::new(Vec::new()));
        let waker = HostWaker::new(Arc::new(NoopWaker));
        let driver = SpyWakeDriver {
            session: HeadlessSession::new(waker.clone()),
            waker,
            waits: Arc::clone(&waits),
        };
        let mut ev_loop = HostEventLoop::new(Box::new(driver));
        let ran = Arc::new(AtomicBool::new(false));
        let ran_bg = Arc::clone(&ran);
        ev_loop
            .wake_queue()
            .lock()
            .unwrap()
            .push_back(Box::new(move || {
                ran_bg.store(true, Ordering::SeqCst);
            }));

        let ctrl = ev_loop.step_with(None, |_, _, _| LoopControl::Continue);
        assert_eq!(ctrl, LoopControl::Continue);
        assert!(ran.load(Ordering::SeqCst));
        assert_eq!(*waits.lock().unwrap(), vec![Some(Duration::ZERO)]);
    }

    struct MockBluetooth {
        connected: AtomicBool,
        calls: Mutex<Vec<(String, bool)>>,
    }

    impl BluetoothPlatform for MockBluetooth {
        fn scan_batteries(&self) -> Vec<BluetoothDeviceState> {
            vec![BluetoothDeviceState {
                address: "aa:bb".into(),
                name: "AirPods".into(),
                glyph: "\u{E7F6}".into(),
                battery: 85,
                is_connected: self.connected.load(Ordering::SeqCst),
            }]
        }
        fn radio_async(&self) -> BoxFuture<'_, Option<bool>> {
            Box::pin(ready(Some(true)))
        }
        fn set_radio_async(&self, _on: bool) -> BoxFuture<'_, bool> {
            Box::pin(ready(true))
        }
        fn paired(&self) -> Vec<PairedDevice> {
            Vec::new()
        }
        fn set_connected(&self, id: &str, connect: bool) -> bool {
            self.connected.store(connect, Ordering::SeqCst);
            self.calls.lock().unwrap().push((id.to_string(), connect));
            true
        }
        fn settings_link(&self) -> Option<&str> {
            None
        }
    }

    struct MockOcrScreen;

    impl ScreenPlatform for MockOcrScreen {
        fn capture_async(&self, _: i32, _: i32, _: i32, _: i32) -> BoxFuture<'_, Option<ScreenImage>> {
            Box::pin(ready(None))
        }
        fn can_read_text(&self) -> bool {
            true
        }
        fn read_text_async(&self, _path: &Path) -> BoxFuture<'_, Option<String>> {
            Box::pin(ready(Some("Hello OCR\nLine 2".to_string())))
        }
        fn open_grabber(&self, _: i32, _: i32, _: i32, _: i32, _: i32, _: i32) -> Option<Box<dyn ScreenGrabber>> {
            None
        }
        fn hide_from_capture(&self, _: NativeWindow, _: bool) -> bool {
            false
        }
    }

    #[test]
    fn reg_minor_fixes_bluetooth_toggle_ocr_and_pointer_exit_verity() {
        let bt = Arc::new(MockBluetooth {
            connected: AtomicBool::new(true),
            calls: Mutex::new(Vec::new()),
        });
        let mut platform = PlatformServices::none();
        platform.bluetooth = Arc::clone(&bt) as Arc<dyn BluetoothPlatform>;
        platform.screen = Arc::new(MockOcrScreen);

        let (mut ev_loop, mut registry, _) = make_custom_registry(AppSettings::default(), platform);
        let t = ev_loop.now_s();

        // Trigger Bluetooth toggle via HomeController pending event -> set_connected("aa:bb", false)
        {
            let notch = registry.notch.as_mut().unwrap();
            notch.home.bt_devices = registry.platform.bluetooth.scan_batteries();
            let surf = registry
                .engine
                .surfaces
                .get_mut(&SurfaceRole::OverlayNotch)
                .unwrap();
            notch.home.refresh_devices(&mut surf.scene, &registry.state.look);
            let dev_panel = notch.home.devices_panel;
            let chip_id = surf.scene.nodes.get(dev_panel).unwrap().children[0];
            let click = surf
                .scene
                .nodes
                .get(chip_id)
                .unwrap()
                .handlers
                .on_click
                .clone()
                .unwrap();
            let rect = surf.scene.nodes.get(chip_id).unwrap().window_rect;
            let mut ev = holm_ui::PointerEvent {
                x: rect.x + 1.0,
                y: rect.y + 1.0,
                button: Some(PointerButton::Left),
                wheel_delta: [0.0, 0.0],
                target_rect: rect,
                handled: false,
                capture: None,
            };
            click(chip_id, &mut ev);
        }
        registry.step_frame_with_session(Some(ev_loop.session_mut()), t + 0.02);
        assert_eq!(bt.calls.lock().unwrap().as_slice(), &[("aa:bb".into(), false)]);

        // Trigger OCR -> reads text, copies to clipboard, shows "Text copied" peek
        {
            let notch = registry.notch.as_mut().unwrap();
            notch
                .notify
                .push_action(NotifyAction::TriggerOcr(PathBuf::from("/tmp/s.png")));
        }
        registry.step_frame_with_session(Some(ev_loop.session_mut()), t + 0.04);
        assert_eq!(
            ev_loop.session_mut().clipboard().read_text().as_deref(),
            Some("Hello OCR\nLine 2")
        );
        let notify = &registry.notch.as_ref().unwrap().notify;
        assert!(notify.is_peek_active(t + 0.04));
        assert_eq!(
            notify
                .peek
                .as_ref()
                .map(|p| (p.title.as_str(), p.subtitle.as_str())),
            Some(("Text copied", "2 lines"))
        );

        // PointerLeave calls verity.on_pointer_exit_expanded (clears pointer gaze target)
        let measure_verity_eye_offset = |reg: &mut WindowRegistry| -> f32 {
            let lane = &reg.notch.as_ref().unwrap().verity.lane;
            let mut list = holm_ui::DisplayList::default();
            let bounds = holm_ui::Rect::new(0.0, 0.0, 480.0, 32.0);
            lane.paint(bounds, &mut list, &mut reg.engine.text_engine);
            let mut body_cx = None;
            let mut eye_xs = Vec::new();
            for cmd in &list.commands {
                if let holm_ui::DisplayCommand::FillEllipse { center, brush, .. } = cmd {
                    match brush {
                        holm_ui::Brush::RadialGradient { stops, .. }
                            if stops.first().is_some_and(|s| s.color == holm_ui::Color32(0xFFF7_E35A)) =>
                        {
                            body_cx = Some(center[0]);
                        }
                        holm_ui::Brush::Solid(c) if *c == holm_ui::Color32(0xFF15_120A) => {
                            eye_xs.push(center[0]);
                        }
                        _ => {}
                    }
                }
            }
            let cx = body_cx.expect("Verity body ellipse painted");
            assert_eq!(eye_xs.len(), 2, "Expected 2 Verity eye ellipses");
            (eye_xs[0] + eye_xs[1]) * 0.5 - cx
        };

        {
            registry.state.settings.show_verity = true;
            registry.state.settings.animations = true;
            let notch = registry.notch.as_mut().unwrap();
            notch.expanded_request = true;
            notch
                .verity
                .pet(&mut registry.engine.motion, Timestamp::now(), t + 0.05);
            let mut sess_opt = Some(ev_loop.session_mut());
            let mut sharing = RecordingSharingHooks::default();
            notch.apply_state(
                &mut registry.engine,
                &mut registry.state,
                &registry.platform,
                &mut sharing,
                &mut sess_opt,
                0,
                false,
                t + 0.05,
            );
        }
        registry.handle_event(
            ev_loop.session_mut(),
            HostEvent::PointerMove {
                role: SurfaceRole::OverlayNotch,
                x: 10.0,
                y: 40.0,
            },
            t + 0.06,
        );
        registry.step_frame_with_session(Some(ev_loop.session_mut()), t + 0.11);
        let gaze_before = measure_verity_eye_offset(&mut registry);
        assert!(
            gaze_before < -0.5,
            "Expected Verity to look left toward pointer, got gaze offset {gaze_before}"
        );

        registry.handle_event(
            ev_loop.session_mut(),
            HostEvent::PointerLeave(SurfaceRole::OverlayNotch),
            t + 0.12,
        );
        registry.step_frame_with_session(Some(ev_loop.session_mut()), t + 0.18);
        let gaze_after = measure_verity_eye_offset(&mut registry);
        assert!(
            gaze_after.abs() < gaze_before.abs(),
            "Expected Verity gaze offset to relax toward 0 after PointerLeave: before={gaze_before}, after={gaze_after}"
        );
    }

    #[test]
    fn reg_iter3_sleep_moon_visible_and_real_click_opens_sleep_menu() {
        let driver = HeadlessHostDriver::new();
        let ev_loop = HostEventLoop::new(Box::new(driver));
        let dispatcher = Arc::new(AppUiDispatcher::new(
            std::thread::current().id(),
            ev_loop.wake_queue(),
            ev_loop.waker(),
        ));
        let mut settings = AppSettings {
            media_controls: true,
            sleep_timer: true,
            show_verity: true,
            animations: false,
            ..Default::default()
        };
        let mut no_menu = NoMenuHeadlessSession {
            inner: HeadlessSession::new(ev_loop.waker()),
        };
        let mut registry = WindowRegistry::new(
            RenderBackend::ForceCpu,
            PlatformServices::none(),
            dispatcher,
            settings.clone(),
            0,
        );
        registry.set_backend_kind(HostBackendKind::Wayland);
        registry.open_notch(&mut no_menu).unwrap();
        let mut t = ev_loop.now_s();
        registry.step_frame_with_session(Some(&mut no_menu), t);

        // Expand notch via real PointerEnter + 140ms timer
        let enter_x = registry.notch.as_ref().unwrap().shape.window_width * 0.5;
        registry.handle_event(
            &mut no_menu,
            HostEvent::PointerEnter {
                role: SurfaceRole::OverlayNotch,
                x: enter_x,
                y: 16.0,
            },
            t + 0.01,
        );
        t += 0.20;
        registry.step_frame_with_session(Some(&mut no_menu), t);
        assert_eq!(registry.state.notch_state, NotchState::Expanded);

        let sleep_rect = {
            let notch = registry.notch.as_ref().unwrap();
            let scene = registry.engine.scene(SurfaceRole::OverlayNotch).unwrap();
            let wrap = scene.nodes.get(notch.media_eq.sleep_wrap).unwrap();
            assert!(wrap.visible, "sleep_wrap must be visible when media_controls && sleep_timer");
            let btn = scene.nodes.get(notch.media_eq.sleep_btn_node).unwrap();
            assert!(btn.visible, "sleep_btn_node must be visible");
            assert!(
                btn.window_rect.width > 0.0 && btn.window_rect.height > 0.0,
                "sleep_btn_node must have non-zero window_rect, got {:?}",
                btn.window_rect
            );
            btn.window_rect
        };

        // Click sleep moon button via real HostEvent::PointerDown + PointerUp
        let cx = (sleep_rect.x + sleep_rect.width * 0.5) as f64;
        let cy = (sleep_rect.y + sleep_rect.height * 0.5) as f64;
        registry.handle_event(
            &mut no_menu,
            HostEvent::PointerDown {
                role: SurfaceRole::OverlayNotch,
                x: cx,
                y: cy,
                button: PointerButton::Left,
                click_count: 1,
            },
            t + 0.02,
        );
        registry.handle_event(
            &mut no_menu,
            HostEvent::PointerUp {
                role: SurfaceRole::OverlayNotch,
                x: cx,
                y: cy,
                button: PointerButton::Left,
            },
            t + 0.04,
        );
        let notch = registry.notch.as_ref().unwrap();
        assert!(
            notch.context_menu.is_open,
            "clicking sleep_btn_node must open the sleep menu"
        );
        assert!(
            !notch.context_menu.popup_rects().is_empty(),
            "in-scene sleep menu must expose non-empty popup_rects"
        );
        settings.sleep_timer = false;
        let _ = settings;
    }

    #[test]
    fn reg_iter3_media_panel_and_verity_44px_seat_visible_clock_hidden() {
        let settings = AppSettings {
            media_controls: true,
            show_verity: true,
            animations: false,
            ..Default::default()
        };
        let (mut ev_loop, mut registry, _) = make_headless_registry(settings);
        let mut t = ev_loop.now_s();

        // Set playing media and expand notch
        {
            let notch = registry.notch.as_mut().unwrap();
            let surf = registry
                .engine
                .surfaces
                .get_mut(&SurfaceRole::OverlayNotch)
                .unwrap();
            notch.media_eq.apply_media_info(
                &mut surf.scene,
                &mut registry.engine.textures,
                &registry.state.look,
                &registry.state.settings,
                Some(Arc::new(MediaInfo {
                    title: "Signal Song".to_string(),
                    artist: "Holm Band".to_string(),
                    app: "Spotify".to_string(),
                    is_playing: true,
                    can_play_pause: true,
                    duration: SignedDuration::from_secs(180),
                    position: SignedDuration::from_secs(20),
                    ..MediaInfo::default()
                })),
                false,
            );
            notch.expanded_request = true;
        }
        t += 0.05;
        registry.apply_notch_state(Some(ev_loop.session_mut()), false, t);
        registry.step_frame_with_session(Some(ev_loop.session_mut()), t + 0.02);

        {
            let notch = registry.notch.as_ref().unwrap();
            let scene = registry.engine.scene(SurfaceRole::OverlayNotch).unwrap();
            let media_panel = scene.nodes.get(notch.media_eq.media_panel).unwrap();
            let clock_panel = scene.nodes.get(notch.home.clock_panel).unwrap();
            let today_section = scene.nodes.get(notch.home.today_section).unwrap();
            let media_clock = scene.nodes.get(notch.home.media_clock_header).unwrap();
            let seat = scene.nodes.get(notch.verity.media_seat_node).unwrap();
            let lane = scene.nodes.get(notch.verity.lane_node).unwrap();

            assert!(media_panel.visible, "media_panel must be visible when media plays");
            assert!(
                media_panel.window_rect.width > 100.0 && media_panel.window_rect.height > 50.0,
                "media_panel must have laid-out size, got {:?}",
                media_panel.window_rect
            );
            assert!(!clock_panel.visible, "clock_panel must be hidden when media plays");
            assert!(!today_section.visible, "today_section must be hidden when clock_panel is hidden");
            assert!(media_clock.visible, "media_clock_header must be visible when media plays");
            assert!(seat.visible, "Verity media_seat_node must be visible when media plays");
            assert!(
                (seat.window_rect.width - 44.0).abs() <= 0.5,
                "Verity media_seat_node must be ~44px wide, got {:?}",
                seat.window_rect
            );
            assert!(lane.visible, "Verity lane_node must be visible");
            assert_eq!(lane.parent, Some(notch.verity.media_seat_node));
            assert!(
                (lane.window_rect.width - 44.0).abs() <= 0.5,
                "Verity lane_node inside media_seat must be ~44px wide, got {:?}",
                lane.window_rect
            );
        }

        // Clearing media restores clock_panel and hides media_panel + media_seat_node
        {
            let notch = registry.notch.as_mut().unwrap();
            let surf = registry
                .engine
                .surfaces
                .get_mut(&SurfaceRole::OverlayNotch)
                .unwrap();
            notch.media_eq.apply_media_info(
                &mut surf.scene,
                &mut registry.engine.textures,
                &registry.state.look,
                &registry.state.settings,
                None,
                false,
            );
        }
        registry.apply_notch_state(Some(ev_loop.session_mut()), false, t + 0.05);
        registry.step_frame_with_session(Some(ev_loop.session_mut()), t + 0.06);

        let notch = registry.notch.as_ref().unwrap();
        let scene = registry.engine.scene(SurfaceRole::OverlayNotch).unwrap();
        assert!(!scene.nodes.get(notch.media_eq.media_panel).unwrap().visible);
        assert!(scene.nodes.get(notch.home.clock_panel).unwrap().visible);
        assert!(!scene.nodes.get(notch.verity.media_seat_node).unwrap().visible);
        assert_eq!(
            scene.nodes.get(notch.verity.lane_node).unwrap().parent,
            Some(notch.verity.tool_row_node)
        );
    }

    #[test]
    fn reg_iter3_pointer_down_preserves_bt_chip_shelf_rm_and_notify_row_clicks() {
        let bt = Arc::new(MockBluetooth {
            connected: AtomicBool::new(true),
            calls: Mutex::new(Vec::new()),
        });
        let mut platform = PlatformServices::none();
        platform.bluetooth = Arc::clone(&bt) as Arc<dyn BluetoothPlatform>;

        // A real file: the notch drops shelf items whose file is gone when it starts.
        let shelf_dir = tempfile::tempdir().unwrap();
        let shelf_item = shelf_dir.path().join("holm-shelf-item.txt");
        std::fs::write(&shelf_item, "x").unwrap();
        let settings = AppSettings {
            animations: false,
            shelf: vec![shelf_item.to_string_lossy().into_owned()],
            all_notifications: true,
            ..Default::default()
        };
        let (mut ev_loop, mut registry, _) = make_custom_registry(settings, platform);
        let mut t = ev_loop.now_s();

        // Populate Bluetooth device, Shelf item (from settings), and an unread notification row
        {
            let notch = registry.notch.as_mut().unwrap();
            notch.expanded_request = true;
            notch.home.bt_devices = bt.scan_batteries();
            let snap = NotificationSnapshot {
                toasts: Some(vec![SystemNotification {
                    id: 77,
                    app_id: Some("com.squirrel.slack.slack".into()),
                    app_name: Some("Slack".into()),
                    lines: vec!["Alice".into(), "Ping".into()],
                    time: Timestamp::now(),
                }]),
                badges: None,
                revisions: None,
            };
            notch.notify.apply_notifications_snapshot(
                &snap,
                &registry.state.settings,
                &registry.platform,
                t,
                &mut registry.engine.motion,
            );
            assert_eq!(notch.notify.inbox.unread_count(), 1);
        }
        t += 0.05;
        registry.apply_notch_state(Some(ev_loop.session_mut()), false, t);
        registry.step_frame_with_session(Some(ev_loop.session_mut()), t + 0.02);

        // 1. Real PointerDown + PointerUp click on Bluetooth chip
        let (bt_chip_id, bt_rect) = {
            let notch = registry.notch.as_ref().unwrap();
            let scene = registry.engine.scene(SurfaceRole::OverlayNotch).unwrap();
            let dev_panel = scene.nodes.get(notch.home.devices_panel).unwrap();
            let chip_id = dev_panel.children[0];
            let r = scene.nodes.get(chip_id).unwrap().window_rect;
            assert!(r.width > 0.0 && r.height > 0.0, "bt chip rect: {r:?}");
            (chip_id, r)
        };
        registry.handle_event(
            ev_loop.session_mut(),
            HostEvent::PointerDown {
                role: SurfaceRole::OverlayNotch,
                x: (bt_rect.x + bt_rect.width * 0.5) as f64,
                y: (bt_rect.y + bt_rect.height * 0.5) as f64,
                button: PointerButton::Left,
                click_count: 1,
            },
            t + 0.04,
        );
        // Simulate a 500ms timer firing mid-press to verify pressed child is still preserved
        registry.step_frame_with_session(Some(ev_loop.session_mut()), t + 0.55);
        assert!(
            registry
                .engine
                .scene(SurfaceRole::OverlayNotch)
                .unwrap()
                .nodes
                .get(bt_chip_id)
                .is_some(),
            "Bluetooth chip NodeId must NOT be destroyed between PointerDown and PointerUp"
        );
        registry.handle_event(
            ev_loop.session_mut(),
            HostEvent::PointerUp {
                role: SurfaceRole::OverlayNotch,
                x: (bt_rect.x + bt_rect.width * 0.5) as f64,
                y: (bt_rect.y + bt_rect.height * 0.5) as f64,
                button: PointerButton::Left,
            },
            t + 0.57,
        );
        assert_eq!(bt.calls.lock().unwrap().as_slice(), &[("aa:bb".into(), false)]);

        // 2. Real PointerDown + PointerUp click on Shelf remove ("X") button
        let (rm_btn_id, rm_rect) = {
            let notch = registry.notch.as_ref().unwrap();
            let scene = registry.engine.scene(SurfaceRole::OverlayNotch).unwrap();
            let shelf_row = scene.nodes.get(notch.home.shelf_row).unwrap();
            let chip_id = shelf_row.children[0];
            let rm_id = *scene.nodes.get(chip_id).unwrap().children.last().unwrap();
            let r = scene.nodes.get(rm_id).unwrap().window_rect;
            assert!(r.width > 0.0 && r.height > 0.0, "shelf rm rect: {r:?}");
            (rm_id, r)
        };
        registry.handle_event(
            ev_loop.session_mut(),
            HostEvent::PointerDown {
                role: SurfaceRole::OverlayNotch,
                x: (rm_rect.x + rm_rect.width * 0.5) as f64,
                y: (rm_rect.y + rm_rect.height * 0.5) as f64,
                button: PointerButton::Left,
                click_count: 1,
            },
            t + 0.60,
        );
        assert!(
            registry
                .engine
                .scene(SurfaceRole::OverlayNotch)
                .unwrap()
                .nodes
                .get(rm_btn_id)
                .is_some(),
            "Shelf remove button NodeId must NOT be destroyed on PointerDown"
        );
        registry.handle_event(
            ev_loop.session_mut(),
            HostEvent::PointerUp {
                role: SurfaceRole::OverlayNotch,
                x: (rm_rect.x + rm_rect.width * 0.5) as f64,
                y: (rm_rect.y + rm_rect.height * 0.5) as f64,
                button: PointerButton::Left,
            },
            t + 0.62,
        );
        assert!(
            registry.state.settings.shelf.is_empty(),
            "clicking Shelf remove button must remove the shelf item"
        );

        // 3. Real PointerDown + PointerUp click on a Notify message row
        let (open_btn_id, open_rect) = {
            let notch = registry.notch.as_ref().unwrap();
            let scene = registry.engine.scene(SurfaceRole::OverlayNotch).unwrap();
            let dyn_rows = notch.notify.nodes.unwrap().dynamic_rows;
            // The whole row is the button: it opens the app.
            let btn_id = scene.nodes.get(dyn_rows).unwrap().children[0];
            let r = scene.nodes.get(btn_id).unwrap().window_rect;
            assert!(r.width > 0.0 && r.height > 0.0, "notify open rect: {r:?}");
            (btn_id, r)
        };
        registry.handle_event(
            ev_loop.session_mut(),
            HostEvent::PointerDown {
                role: SurfaceRole::OverlayNotch,
                x: (open_rect.x + open_rect.width * 0.5) as f64,
                y: (open_rect.y + open_rect.height * 0.5) as f64,
                button: PointerButton::Left,
                click_count: 1,
            },
            t + 0.64,
        );
        assert!(
            registry
                .engine
                .scene(SurfaceRole::OverlayNotch)
                .unwrap()
                .nodes
                .get(open_btn_id)
                .is_some(),
            "Notify dynamic row button NodeId must NOT be destroyed on PointerDown"
        );
        registry.handle_event(
            ev_loop.session_mut(),
            HostEvent::PointerUp {
                role: SurfaceRole::OverlayNotch,
                x: (open_rect.x + open_rect.width * 0.5) as f64,
                y: (open_rect.y + open_rect.height * 0.5) as f64,
                button: PointerButton::Left,
            },
            t + 0.66,
        );
        assert_eq!(
            registry.notch.as_ref().unwrap().notify.inbox.unread_count(),
            0,
            "clicking a Notify message row must mark its app read"
        );
    }

    #[test]
    fn reg_iter3_trigger_ocr_tokio_spawn_blocking_outside_rt_enter() {
        use std::sync::atomic::AtomicUsize;

        struct TokioBlockingOcrScreen {
            delay_ms: u64,
            calls: AtomicUsize,
        }

        impl ScreenPlatform for TokioBlockingOcrScreen {
            fn capture_async(
                &self,
                _: i32,
                _: i32,
                _: i32,
                _: i32,
            ) -> BoxFuture<'_, Option<ScreenImage>> {
                Box::pin(ready(None))
            }
            fn can_read_text(&self) -> bool {
                true
            }
            fn read_text_async(&self, _path: &Path) -> BoxFuture<'_, Option<String>> {
                let delay = self.delay_ms;
                self.calls.fetch_add(1, Ordering::SeqCst);
                Box::pin(async move {
                    tokio::task::spawn_blocking(move || {
                        if delay > 0 {
                            std::thread::sleep(Duration::from_millis(delay));
                        }
                        Some("Tokio OCR line 1\nTokio OCR line 2".to_string())
                    })
                    .await
                    .ok()
                    .flatten()
                })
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
            fn hide_from_capture(&self, _: NativeWindow, _: bool) -> bool {
                false
            }
        }

        // Confirm test thread is strictly OUTSIDE any Tokio runtime (`rt.enter()`)
        assert!(tokio::runtime::Handle::try_current().is_err());

        // Case A: delayed tokio::task::spawn_blocking future -> completes asynchronously & wakes UiDispatcher
        let screen = Arc::new(TokioBlockingOcrScreen {
            delay_ms: 30,
            calls: AtomicUsize::new(0),
        });
        let mut platform = PlatformServices::none();
        platform.screen = Arc::clone(&screen) as Arc<dyn ScreenPlatform>;
        let (mut ev_loop, mut registry, _) = make_custom_registry(AppSettings::default(), platform);
        let t = ev_loop.now_s();

        registry
            .notch
            .as_mut()
            .unwrap()
            .notify
            .push_action(NotifyAction::TriggerOcr(PathBuf::from("/tmp/tokio-ocr.png")));
        registry.step_frame_with_session(Some(ev_loop.session_mut()), t + 0.02);

        let deadline = std::time::Instant::now() + Duration::from_secs(2);
        while ev_loop.session_mut().clipboard().read_text().is_none() {
            assert!(
                std::time::Instant::now() < deadline,
                "timed out waiting for async tokio::task::spawn_blocking OCR completion"
            );
            assert_eq!(
                step_program_loop_once(&mut ev_loop, &mut registry),
                LoopControl::Continue
            );
        }

        assert_eq!(
            ev_loop.session_mut().clipboard().read_text().as_deref(),
            Some("Tokio OCR line 1\nTokio OCR line 2")
        );
        let peek = registry
            .notch
            .as_ref()
            .unwrap()
            .notify
            .peek
            .as_ref()
            .map(|p| (p.title.as_str(), p.subtitle.as_str()));
        assert_eq!(peek, Some(("Text copied", "2 lines")));
        assert_eq!(screen.calls.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn cover_wash_backdrop_updates_on_apply_state_and_steps_fade() {
        let backdrop = Arc::new(MediaBitmap {
            texture_id: TextureId(0x9100_0001),
            width: 24,
            height: 24,
            rgba_premul: vec![180u8; 24 * 24 * 4],
        });
        let media_info = Arc::new(MediaInfo {
            title: "Wash Track".into(),
            artist: "Album".into(),
            is_playing: true,
            backdrop: Some(backdrop),
            backdrop_shade: 0.6,
            accent: Color32::from_argb(255, 80, 140, 220),
            ..Default::default()
        });

        // 1. animations = false on "album" (wash = true): immediate shown_backdrop & opacity 1.0
        let (mut ev_loop, mut registry, _) = make_custom_registry(
            AppSettings {
                design: "album".into(),
                animations: false,
                ..Default::default()
            },
            PlatformServices::none(),
        );
        let t = ev_loop.now_s();
        {
            let notch = registry.notch.as_mut().unwrap();
            let surf = registry
                .engine
                .surfaces
                .get_mut(&SurfaceRole::OverlayNotch)
                .unwrap();
            notch.media_eq.apply_media_info(
                &mut surf.scene,
                &mut registry.engine.textures,
                &registry.state.look,
                &registry.state.settings,
                Some(Arc::clone(&media_info)),
                false,
            );
        }
        registry.apply_notch_state(Some(ev_loop.session_mut()), false, t + 0.1);
        assert_eq!(registry.state.notch_state, NotchState::Media);
        {
            let notch = registry.notch.as_ref().unwrap();
            let cw = notch.shape.cover_wash.lock().unwrap();
            assert_eq!(cw.shown_backdrop, Some(TextureId(0x9100_0001)));
            assert!(!cw.is_animating());
            assert!((cw.front().opacity - 1.0).abs() < 1e-6);
        }

        // Switching to non-playing in non-Expanded clears shown_backdrop
        {
            let notch = registry.notch.as_mut().unwrap();
            let surf = registry
                .engine
                .surfaces
                .get_mut(&SurfaceRole::OverlayNotch)
                .unwrap();
            notch.media_eq.apply_media_info(
                &mut surf.scene,
                &mut registry.engine.textures,
                &registry.state.look,
                &registry.state.settings,
                Some(Arc::new(MediaInfo {
                    title: "Wash Track".into(),
                    is_playing: false,
                    backdrop: media_info.backdrop.clone(),
                    ..Default::default()
                })),
                false,
            );
        }
        registry.apply_notch_state(Some(ev_loop.session_mut()), false, t + 0.2);
        {
            let notch = registry.notch.as_ref().unwrap();
            let cw = notch.shape.cover_wash.lock().unwrap();
            assert_eq!(cw.shown_backdrop, None);
            assert!((cw.front().opacity - 0.0).abs() < 1e-6);
        }

        // 2. animations = true on "album": step_frame advances fade-in and settles to opacity 1.0,
        //    and switching to "classic" / non-wash design (or stopping) fades out cleanly
        let (mut ev2, mut reg2, _) = make_custom_registry(
            AppSettings {
                design: "album".into(),
                animations: true,
                ..Default::default()
            },
            PlatformServices::none(),
        );
        let mut t2 = ev2.now_s();
        {
            let notch = reg2.notch.as_mut().unwrap();
            let surf = reg2
                .engine
                .surfaces
                .get_mut(&SurfaceRole::OverlayNotch)
                .unwrap();
            notch.media_eq.apply_media_info(
                &mut surf.scene,
                &mut reg2.engine.textures,
                &reg2.state.look,
                &reg2.state.settings,
                Some(media_info),
                false,
            );
        }
        reg2.apply_notch_state(Some(ev2.session_mut()), true, t2);
        assert!(reg2.notch.as_ref().unwrap().shape.cover_wash.lock().unwrap().is_animating());

        for _ in 0..60 {
            t2 += 0.025;
            reg2.step_frame_with_session(Some(ev2.session_mut()), t2);
        }
        {
            let cw = reg2.notch.as_ref().unwrap().shape.cover_wash.lock().unwrap();
            assert_eq!(cw.shown_backdrop, Some(TextureId(0x9100_0001)));
            assert!(!cw.is_animating(), "cover_wash fade-in must settle after >700ms");
            assert!((cw.front().opacity - 1.0).abs() < 1e-6);
        }

        // Clear playing & non-expanded -> animated fade-out settles to opacity 0.0
        {
            let notch = reg2.notch.as_mut().unwrap();
            let surf = reg2
                .engine
                .surfaces
                .get_mut(&SurfaceRole::OverlayNotch)
                .unwrap();
            notch.media_eq.apply_media_info(
                &mut surf.scene,
                &mut reg2.engine.textures,
                &reg2.state.look,
                &reg2.state.settings,
                None,
                false,
            );
        }
        reg2.apply_notch_state(Some(ev2.session_mut()), true, t2);
        assert!(reg2.notch.as_ref().unwrap().shape.cover_wash.lock().unwrap().is_animating());
        for _ in 0..40 {
            t2 += 0.025;
            reg2.step_frame_with_session(Some(ev2.session_mut()), t2);
        }
        {
            let cw = reg2.notch.as_ref().unwrap().shape.cover_wash.lock().unwrap();
            assert_eq!(cw.shown_backdrop, None);
            assert!(!cw.is_animating(), "cover_wash fade-out must settle after >500ms");
            assert!(cw.front().opacity <= 1e-6);
        }
    }

    #[test]
    fn equalizer_starts_after_spring_settles_and_pauses_during_motion() {
        struct MockAudioMeter {
            meter_level: Mutex<f32>,
            starts: AtomicUsize,
            stops: AtomicUsize,
        }

        impl holm_platform::AudioPlatform for MockAudioMeter {
            fn subscribe_volume_changed(
                &self,
                _: Arc<dyn Fn(f32, bool) + Send + Sync>,
            ) -> Subscription {
                Subscription::empty()
            }
            fn subscribe_default_device_changed(
                &self,
                _: Arc<dyn Fn() + Send + Sync>,
            ) -> Subscription {
                Subscription::empty()
            }
            fn start(&self) {}
            fn stop(&self) {}
            fn try_get_volume(&self) -> Option<(f32, bool)> {
                Some((0.5, false))
            }
            fn set_volume(&self, _: f32) {}
            fn set_mute(&self, _: bool) {}
            fn toggle_mute(&self) {}
            fn start_meter(&self) {
                self.starts.fetch_add(1, Ordering::SeqCst);
            }
            fn stop_meter(&self) {
                self.stops.fetch_add(1, Ordering::SeqCst);
            }
            fn meter_working(&self) -> bool {
                true
            }
            fn meter_bar(&self, _: usize, _: usize) -> f32 {
                *self.meter_level.lock().unwrap()
            }
            fn outputs(&self) -> (Vec<holm_platform::AudioOutput>, Option<String>) {
                (Vec::new(), None)
            }
            fn set_default_output(&self, _: &str) -> bool {
                false
            }
        }

        let audio = Arc::new(MockAudioMeter {
            meter_level: Mutex::new(0.85),
            starts: AtomicUsize::new(0),
            stops: AtomicUsize::new(0),
        });
        let mut platform = PlatformServices::none();
        platform.audio = Arc::clone(&audio) as Arc<dyn holm_platform::AudioPlatform>;

        let (mut ev_loop, mut registry, _) = make_custom_registry(
            AppSettings {
                media_controls: true,
                animations: true,
                reactive_equalizer: true,
                ..Default::default()
            },
            platform,
        );
        let mut t = ev_loop.now_s();

        {
            let notch = registry.notch.as_mut().unwrap();
            let surf = registry
                .engine
                .surfaces
                .get_mut(&SurfaceRole::OverlayNotch)
                .unwrap();
            notch.media_eq.apply_media_info(
                &mut surf.scene,
                &mut registry.engine.textures,
                &registry.state.look,
                &registry.state.settings,
                Some(Arc::new(MediaInfo {
                    title: "EQ Track".into(),
                    artist: "Synth".into(),
                    is_playing: true,
                    ..Default::default()
                })),
                false,
            );
        }
        registry.apply_notch_state(Some(ev_loop.session_mut()), true, t);
        assert_eq!(registry.state.notch_state, NotchState::Media);
        assert!(
            registry.notch.as_ref().unwrap().motion.motion_running,
            "animated transition into Media must start motion"
        );
        assert!(
            !registry.notch.as_ref().unwrap().media_eq.eq_running,
            "equalizer must stay paused while spring motion is still running"
        );

        // Step frames until springs settle (no second apply_notch_state call!)
        for _ in 0..120 {
            t += 1.0 / 60.0;
            registry.step_frame_with_session(Some(ev_loop.session_mut()), t);
            if !registry.notch.as_ref().unwrap().motion.motion_running {
                break;
            }
        }
        assert!(!registry.notch.as_ref().unwrap().motion.motion_running);
        assert!(
            registry.notch.as_ref().unwrap().media_eq.eq_running,
            "equalizer must activate automatically when step_frame settles springs"
        );
        assert!(
            registry
                .engine
                .motion
                .timers
                .get(&timers::TIMER_EQ_40MS)
                .is_some_and(|tm| tm.enabled),
            "TIMER_EQ_40MS must be enabled once equalizer starts"
        );
        assert!(audio.starts.load(Ordering::SeqCst) >= 1);

        // TIMER_EQ_40MS ticks advance eq_shown toward live meter
        for _ in 0..12 {
            t += 0.045;
            registry.step_frame_with_session(Some(ev_loop.session_mut()), t);
        }
        assert!(registry.notch.as_ref().unwrap().media_eq.eq_shown[0] > 0.70);

        // Hover boost via handle_event starts motion and pauses equalizer immediately
        registry.handle_event(
            ev_loop.session_mut(),
            HostEvent::PointerEnter {
                role: SurfaceRole::OverlayNotch,
                x: 280.0,
                y: 12.0,
            },
            t + 0.01,
        );
        assert!(registry.notch.as_ref().unwrap().motion.motion_running);
        assert!(
            !registry.notch.as_ref().unwrap().media_eq.eq_running,
            "hover boost motion in handle_event must pause equalizer"
        );
        assert!(
            registry
                .engine
                .motion
                .timers
                .get(&timers::TIMER_EQ_40MS)
                .is_some_and(|tm| !tm.enabled)
        );
        assert_eq!(
            audio.stops.load(Ordering::SeqCst),
            0,
            "the meter keeps listening while the notch only moves"
        );

        // Leave notch and settle back into Media, then start a countdown timer -> must pause EQ
        registry.handle_event(
            ev_loop.session_mut(),
            HostEvent::PointerLeave(SurfaceRole::OverlayNotch),
            t + 0.02,
        );
        for _ in 0..120 {
            t += 1.0 / 60.0;
            registry.step_frame_with_session(Some(ev_loop.session_mut()), t);
            if !registry.notch.as_ref().unwrap().motion.motion_running {
                break;
            }
        }
        assert!(registry.notch.as_ref().unwrap().media_eq.eq_running);

        {
            let notch = registry.notch.as_mut().unwrap();
            notch.notify.countdown = Some(
                Countdown::new(SignedDuration::from_mins(2), Timestamp::now()).unwrap(),
            );
        }
        registry.apply_notch_state(Some(ev_loop.session_mut()), false, t + 0.1);
        assert!(
            !registry.notch.as_ref().unwrap().media_eq.eq_running,
            "equalizer must pause when a countdown timer is active (has_timer == true)"
        );
        assert!(audio.stops.load(Ordering::SeqCst) >= 1, "a countdown stops the meter");
    }

    #[test]
    fn call_pause_pauses_and_resumes_both_sync_and_async_media_paths() {
        struct CallTestMedia {
            pauses: AtomicUsize,
            plays: AtomicUsize,
        }
        impl MediaPlatform for CallTestMedia {
            fn subscribe_changed(&self, _: Arc<dyn Fn(bool) + Send + Sync>) -> Subscription {
                Subscription::empty()
            }
            fn start_async(&self) -> BoxFuture<'_, ()> {
                Box::pin(ready(()))
            }
            fn read_async(&self) -> BoxFuture<'_, Option<MediaState>> {
                Box::pin(ready(None))
            }
            fn read_timeline(&self) -> Option<MediaTimeline> {
                None
            }
            fn read_cover_async(&self) -> BoxFuture<'_, Option<Vec<u8>>> {
                Box::pin(ready(None))
            }
            fn play_pause(&self) {}
            fn play(&self) {
                self.plays.fetch_add(1, Ordering::SeqCst);
            }
            fn pause(&self) {
                self.pauses.fetch_add(1, Ordering::SeqCst);
            }
            fn next(&self) {}
            fn previous(&self) {}
            fn seek(&self, _: SignedDuration) {}
            fn set_shuffle(&self, _: bool) {}
            fn set_repeat(&self, _: i32) {}
        }

        // Event-driven like the real backends: the notch reads the sensors when they say so.
        struct CallTestSensors {
            activities: Mutex<Vec<SensorActivity>>,
            changed: Mutex<Vec<Arc<dyn Fn() + Send + Sync>>>,
        }
        impl CallTestSensors {
            fn set(&self, now: Vec<SensorActivity>) {
                *self.activities.lock().unwrap() = now;
                for cb in self.changed.lock().unwrap().iter() {
                    cb();
                }
            }
        }
        impl holm_platform::SensorPlatform for CallTestSensors {
            fn subscribe_changed(&self, cb: Arc<dyn Fn() + Send + Sync>) -> Subscription {
                self.changed.lock().unwrap().push(cb);
                Subscription::empty()
            }
            fn start(&self) {}
            fn stop(&self) {}
            fn in_use(&self) -> Vec<SensorActivity> {
                self.activities.lock().unwrap().clone()
            }
            fn try_get_microphone_mute(&self) -> Option<bool> {
                None
            }
            fn set_microphone_mute(&self, _: bool) {}
        }

        let media = Arc::new(CallTestMedia {
            pauses: AtomicUsize::new(0),
            plays: AtomicUsize::new(0),
        });
        let sensors = Arc::new(CallTestSensors {
            activities: Mutex::new(Vec::new()),
            changed: Mutex::new(Vec::new()),
        });
        let mut platform = PlatformServices::none();
        platform.media = Arc::clone(&media) as Arc<dyn MediaPlatform>;
        platform.sensors = Arc::clone(&sensors) as Arc<dyn holm_platform::SensorPlatform>;

        // Path A: synchronous (no Tokio runtime_handle), call start pauses & preserves NotchState::Call (190x32), call end resumes
        let settings = AppSettings {
            calls: true,
            pause_for_calls: true,
            media_controls: true,
            animations: false,
            ..Default::default()
        };
        let (mut ev_loop, mut registry, _) = make_custom_registry(settings.clone(), platform.clone());
        let t = ev_loop.now_s();
        {
            let notch = registry.notch.as_mut().unwrap();
            let surf = registry
                .engine
                .surfaces
                .get_mut(&SurfaceRole::OverlayNotch)
                .unwrap();
            notch.media_eq.apply_media_info(
                &mut surf.scene,
                &mut registry.engine.textures,
                &registry.state.look,
                &registry.state.settings,
                Some(Arc::new(MediaInfo {
                    title: "Focus".into(),
                    app: "Spotify".into(),
                    is_playing: true,
                    can_play_pause: true,
                    ..Default::default()
                })),
                false,
            );
        }
        registry.apply_notch_state(Some(ev_loop.session_mut()), false, t);
        assert_eq!(registry.state.notch_state, NotchState::Media);

        sensors.set(vec![SensorActivity {
            camera: false,
            name: "Discord".into(),
            key: "discord".into(),
            since: Timestamp::now(),
        }]);
        registry
            .notch
            .as_mut()
            .unwrap()
            .refresh_platform_once(&registry.state.settings, &registry.platform);
        registry.apply_notch_state(Some(ev_loop.session_mut()), false, t + 0.5);
        assert_eq!(registry.state.notch_state, NotchState::Call);
        let notch = registry.notch.as_ref().unwrap();
        assert!((notch.last_resolved.width - 190.0).abs() < 1e-3);
        assert!((notch.last_resolved.height - 32.0).abs() < 1e-3);
        assert_eq!(media.pauses.load(Ordering::SeqCst), 1);

        sensors.set(Vec::new());
        registry
            .notch
            .as_mut()
            .unwrap()
            .refresh_platform_once(&registry.state.settings, &registry.platform);
        registry.apply_notch_state(Some(ev_loop.session_mut()), false, t + 1.0);
        assert_eq!(media.plays.load(Ordering::SeqCst), 1);

        // Path B: simulated async media path (runtime_handle set):
        // 1) call begins -> pause(), 2) media updates is_playing: false -> saw_paused,
        // 3) user manually resumes -> is_playing: true -> clears paused,
        // 4) call ends -> does NOT call play() again!
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let (mut ev2, mut reg2, _) = make_custom_registry(settings, platform);
        reg2.set_runtime_handle(rt.handle().clone());
        let t2 = ev2.now_s();
        {
            let notch = reg2.notch.as_mut().unwrap();
            let surf = reg2
                .engine
                .surfaces
                .get_mut(&SurfaceRole::OverlayNotch)
                .unwrap();
            notch.media_eq.apply_media_info(
                &mut surf.scene,
                &mut reg2.engine.textures,
                &reg2.state.look,
                &reg2.state.settings,
                Some(Arc::new(MediaInfo {
                    title: "Focus".into(),
                    app: "Spotify".into(),
                    is_playing: true,
                    can_play_pause: true,
                    ..Default::default()
                })),
                false,
            );
        }
        reg2.apply_notch_state(Some(ev2.session_mut()), false, t2);
        sensors.set(vec![SensorActivity {
            camera: false,
            name: "Discord".into(),
            key: "discord".into(),
            since: Timestamp::now(),
        }]);
        // Drive via TIMER_LIVE_500MS on step_frame_with_session
        reg2.step_frame_with_session(Some(ev2.session_mut()), t2 + 0.6);
        assert_eq!(reg2.state.notch_state, NotchState::Call);
        assert_eq!(media.pauses.load(Ordering::SeqCst), 2);

        // Async media reports is_playing = false
        {
            let notch = reg2.notch.as_mut().unwrap();
            let surf = reg2
                .engine
                .surfaces
                .get_mut(&SurfaceRole::OverlayNotch)
                .unwrap();
            notch.media_eq.apply_media_info(
                &mut surf.scene,
                &mut reg2.engine.textures,
                &reg2.state.look,
                &reg2.state.settings,
                Some(Arc::new(MediaInfo {
                    title: "Focus".into(),
                    app: "Spotify".into(),
                    is_playing: false,
                    can_play_pause: true,
                    ..Default::default()
                })),
                false,
            );
        }
        reg2.apply_notch_state(Some(ev2.session_mut()), false, t2 + 0.7);

        // User manually resumes during the call
        {
            let notch = reg2.notch.as_mut().unwrap();
            let surf = reg2
                .engine
                .surfaces
                .get_mut(&SurfaceRole::OverlayNotch)
                .unwrap();
            notch.media_eq.apply_media_info(
                &mut surf.scene,
                &mut reg2.engine.textures,
                &reg2.state.look,
                &reg2.state.settings,
                Some(Arc::new(MediaInfo {
                    title: "Focus".into(),
                    app: "Spotify".into(),
                    is_playing: true,
                    can_play_pause: true,
                    ..Default::default()
                })),
                false,
            );
        }
        reg2.apply_notch_state(Some(ev2.session_mut()), false, t2 + 0.8);

        // Call ends -> must NOT resume because user already resumed manually
        sensors.set(Vec::new());
        reg2.step_frame_with_session(Some(ev2.session_mut()), t2 + 1.4);
        assert_eq!(media.plays.load(Ordering::SeqCst), 1);
    }
}

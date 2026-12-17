use std::collections::HashSet;
use std::io::Cursor;
use std::num::{NonZeroIsize, NonZeroU32, NonZeroUsize};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use holm_core::cover_math::CoverMath;
use holm_core::design::Designs;
use holm_core::layout::Sky;
use holm_core::settings::AppSettings;
use holm_core::sharing::dev_rank::DevRank;
use holm_core::system::ai_usage::{
    AiLocalUsage, AiSession, AiTool, AiUsageLimit, AiUsageSnapshot, LocalAiTool,
    LocalAiUsageSnapshot,
};
use holm_core::tools::verity::VerityMood;
use holm_core::winter::Winter;
use holm_platform::{
    BoxFuture, MediaPlatform, MediaState, MediaTimeline, NativeWindow, PlatformWindow,
    Subscription, UiDispatcher,
};
use holm_ui::{
    AMPLE_COLOR, ANTIGRAVITY_SVG, ActiveRenderer, AeroScenery, Affine2D, AiMarks, BatteryGlyph,
    Brush, COVER_RETRY_DELAYS_MS, CRITICAL_COLOR, ClipShape, Color32, CoverWashController,
    CpuRenderer, DesignDetail, DisplayCommand, DisplayList, DotMatrix, DotTextBlock,
    FONT_MONO, GifAnimation, GifCache, GifFrame, GifPlayer, GradientStop, HubTheme, LineCap,
    LineJoin, Look, MediaInfo, MediaService, MiniSlider, NotchButton, NotchButtonContent,
    NotchButtonKind, PatternKey, PixelFormat, PlayBrush, PointerButton, PositionedGlyph,
    PrismGlass, QueueUiDispatcher, Rect, RenderBackend, RenderError, RwhPlatformWindow, SantaHat,
    Scene, SkyFadeController, SkyLayer, Snowfall, TextEngine, TextStyle, TextureFilter,
    TextureId, TextureStore, ToggleSwitch, UpdateBadge, UsageRing, VectorPathBuilder, VerityCue,
    VerityFace, VerityLane, VerityWinter, WATCH_COLOR, WgpuRenderer, WinterArt, WinterCandle,
    WinterScene, WinterVillage, decode_cover, effective_frame_delay_ms, fit_gif_height,
    native_win32_window, native_window_from_rwh, svg_path_to_vector_path, usage_arc_path,
};
use raw_window_handle::{
    HandleError, HasDisplayHandle, HasWindowHandle, RawDisplayHandle, RawWindowHandle,
};
use taffy::prelude::*;

fn decode_png_rgba(png_bytes: &[u8]) -> (u32, u32, Vec<u8>) {
    assert!(png_bytes.starts_with(b"\x89PNG"), "expected PNG header");
    let decoder = png::Decoder::new(Cursor::new(png_bytes));
    let mut reader = decoder.read_info().expect("read png info");
    let mut buf = vec![0u8; reader.output_buffer_size().expect("png buf size")];
    let info = reader.next_frame(&mut buf).expect("decode png frame");
    buf.truncate(info.buffer_size());
    (info.width, info.height, buf)
}

fn encode_test_png(width: u32, height: u32, rgba: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut out, width, height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().expect("png header");
        writer.write_image_data(rgba).expect("png data");
    }
    out
}

fn count_non_transparent_pixels(rgba: &[u8]) -> usize {
    rgba.as_chunks::<4>().0.iter().filter(|px| px[3] > 0).count()
}

fn build_two_frame_gif(delay_cs_0: u16, delay_cs_1: u16) -> Vec<u8> {
    let mut out = Vec::new();
    // Header
    out.extend_from_slice(b"GIF89a");
    // Logical Screen Descriptor: 1x1, GCT flag=1, color res=0, sort=0, size=0 (2 colors)
    out.extend_from_slice(&[1, 0, 1, 0, 0x80, 0, 0]);
    // Global Color Table: idx 0 = red, idx 1 = blue
    out.extend_from_slice(&[255, 0, 0, 0, 0, 255]);

    // Netscape 2.0 looping extension
    out.extend_from_slice(&[
        0x21, 0xFF, 0x0B, b'N', b'E', b'T', b'S', b'C', b'A', b'P', b'E', b'2', b'.', b'0', 0x03,
        0x01, 0x00, 0x00, 0x00,
    ]);

    // Frame 0 (color 0: LZW bytes [0x02, 0x44, 0x01])
    out.extend_from_slice(&[
        0x21,
        0xF9,
        0x04,
        0x04,
        (delay_cs_0 & 0xFF) as u8,
        (delay_cs_0 >> 8) as u8,
        0x00,
        0x00,
    ]);
    out.extend_from_slice(&[0x2C, 0, 0, 0, 0, 1, 0, 1, 0, 0]);
    out.extend_from_slice(&[0x02, 0x02, 0x44, 0x01, 0x00]);

    // Frame 1 (color 1: LZW bytes [0x02, 0x4C, 0x01])
    out.extend_from_slice(&[
        0x21,
        0xF9,
        0x04,
        0x04,
        (delay_cs_1 & 0xFF) as u8,
        (delay_cs_1 >> 8) as u8,
        0x00,
        0x00,
    ]);
    out.extend_from_slice(&[0x2C, 0, 0, 0, 0, 1, 0, 1, 0, 0]);
    out.extend_from_slice(&[0x02, 0x02, 0x4C, 0x01, 0x00]);

    out.push(0x3B);
    out
}

#[test]
fn rwh_platform_window_and_dispatcher_wiring() {
    // Win32 round-trip
    assert!(native_win32_window(0, None).is_none());
    let win32 = native_win32_window(0x1234, Some(0x5678)).expect("valid win32 handle");
    let rwh_win32 = RwhPlatformWindow::new(win32);
    assert_eq!(rwh_win32.native_window(), win32);
    assert!(matches!(
        rwh_win32.window_handle().unwrap().as_raw(),
        RawWindowHandle::Win32(h) if h.hwnd.get() == 0x1234 && h.hinstance.map(|x| x.get()) == Some(0x5678)
    ));
    assert!(matches!(
        rwh_win32.display_handle().unwrap().as_raw(),
        RawDisplayHandle::Windows(_)
    ));
    let roundtrip_win32 = RwhPlatformWindow::from_rwh(&rwh_win32, Some(&rwh_win32)).unwrap();
    assert_eq!(roundtrip_win32.native_window(), win32);

    // X11 Xlib vs XCB round-trip
    let x11 = NativeWindow::X11 {
        window: NonZeroU32::new(42).unwrap(),
        visual_id: Some(99),
    };
    let rwh_xlib = RwhPlatformWindow::new(x11);
    assert!(matches!(
        rwh_xlib.window_handle().unwrap().as_raw(),
        RawWindowHandle::Xlib(h) if h.window == 42 && h.visual_id == 99
    ));
    assert!(matches!(
        rwh_xlib.display_handle().unwrap().as_raw(),
        RawDisplayHandle::Xlib(d) if d.screen == 0
    ));
    assert_eq!(
        native_window_from_rwh(&rwh_xlib, Some(&rwh_xlib)),
        Some(x11)
    );

    let xcb_conn = NonZeroUsize::new(0xDEAD_BEEF).unwrap();
    let rwh_xcb = RwhPlatformWindow::new(x11).with_x11_display(Some(xcb_conn), 2);
    assert!(matches!(
        rwh_xcb.window_handle().unwrap().as_raw(),
        RawWindowHandle::Xcb(h) if h.window.get() == 42 && h.visual_id.map(|v| v.get()) == Some(99)
    ));
    assert!(matches!(
        rwh_xcb.display_handle().unwrap().as_raw(),
        RawDisplayHandle::Xcb(d) if d.connection.map(|p| p.addr()) == Some(xcb_conn) && d.screen == 2
    ));
    let roundtrip_xcb = RwhPlatformWindow::from_rwh(&rwh_xcb, Some(&rwh_xcb)).unwrap();
    assert_eq!(roundtrip_xcb.xcb_connection, Some(xcb_conn));
    assert_eq!(roundtrip_xcb.screen, 2);

    // Wayland round-trip
    let wayland = NativeWindow::Wayland {
        display: NonZeroUsize::new(0x1000).unwrap(),
        surface: NonZeroUsize::new(0x2000).unwrap(),
        layer_surface: Some(NonZeroUsize::new(0x3000).unwrap()),
    };
    let rwh_wl = RwhPlatformWindow::new(wayland);
    assert!(matches!(
        rwh_wl.window_handle().unwrap().as_raw(),
        RawWindowHandle::Wayland(h) if h.surface.addr().get() == 0x2000
    ));
    assert!(matches!(
        rwh_wl.display_handle().unwrap().as_raw(),
        RawDisplayHandle::Wayland(d) if d.display.addr().get() == 0x1000
    ));
    assert_eq!(
        native_window_from_rwh(&rwh_wl, Some(&rwh_wl)),
        Some(NativeWindow::Wayland {
            display: NonZeroUsize::new(0x1000).unwrap(),
            surface: NonZeroUsize::new(0x2000).unwrap(),
            layer_surface: None,
        })
    );

    // Headless yields HandleError::Unavailable
    let headless = RwhPlatformWindow::from(NativeWindow::Headless);
    assert!(matches!(
        headless.window_handle(),
        Err(HandleError::Unavailable)
    ));
    assert!(matches!(
        headless.display_handle(),
        Err(HandleError::Unavailable)
    ));

    // NonZeroIsize check
    assert!(
        native_win32_window(NonZeroIsize::new(7).unwrap().get(), None).is_some()
    );

    // QueueUiDispatcher check
    let dispatcher = QueueUiDispatcher::new();
    let count = Arc::new(AtomicUsize::new(0));
    let c1 = Arc::clone(&count);
    dispatcher.post(Box::new(move || {
        c1.fetch_add(1, Ordering::SeqCst);
    }));
    assert_eq!(dispatcher.pending_len(), 1);
    assert_eq!(dispatcher.drain(), 1);
    assert_eq!(dispatcher.pending_len(), 0);
    assert_eq!(count.load(Ordering::SeqCst), 1);
}

#[test]
fn look_and_hub_theme_all_25_designs_json_layouts_and_controllers() {
    let built_in = Designs::built_in();
    assert_eq!(built_in.len(), 25);
    assert!(built_in.iter().any(|d| d.id == Winter::DESIGN_ID));

    let festive = Look::from_design(Look::festive_design());
    assert!(festive.is_festive());
    assert!(!festive.instrument);

    let mut seen_classic = 0usize;
    let mut seen_instrument = 0usize;

    for design in built_in {
        let look = Look::from_design(design.clone());
        let theme = HubTheme::from_look(look.clone());

        assert_eq!(look.instrument, design.instrument);
        assert_eq!(look.aero, design.id == "aero");
        assert_eq!(look.prism, design.id == "liquid");

        if design.instrument {
            seen_instrument += 1;
            assert_eq!(look.pick("A", "B"), "A");
        } else {
            seen_classic += 1;
            assert_eq!(look.pick("A", "B"), "B");
        }

        // Heading capitalization
        let heading = look.heading("Settings");
        if design.caps {
            assert_eq!(heading, "SETTINGS");
        } else {
            assert_eq!(heading, "Settings");
        }

        // Contrast check: on_accent against accent >= 2.5, and ink against effective opaque panel >= 2.5
        assert!(
            Designs::contrast(theme.on_accent.argb(), theme.accent.argb()) >= 2.5,
            "low on_accent contrast for {}",
            design.id
        );
        let panel_opaque = design.panel | 0xFF00_0000;
        assert!(
            Designs::contrast(design.ink, panel_opaque) >= 2.5 || design.glass,
            "low panel ink contrast for {}",
            design.id
        );

        let _ = look.notch_fill();
        assert!(matches!(
            look.font_key(),
            "sans" | "mono" | "serif" | "plex" | "spectral"
        ));

        let primary = theme.action_tokens(true);
        let secondary = theme.action_tokens(false);
        assert_eq!(primary.fg, theme.on_accent);
        assert_eq!(secondary.fg, look.ink);
        let field = theme.field_tokens();
        assert_eq!(field.focused_border, theme.accent);
        let tile = theme.icon_tile_tokens(theme.accent, 32.0);
        assert_eq!(tile.size, 32.0);

        let shell = theme.settings_shell_geometry(900.0);
        assert_eq!(shell.sidebar_width, 232.0);
        assert!(shell.height <= 740.0);
    }
    assert!(seen_classic > 0 && seen_instrument > 0);

    // JSON theme parsing: Classic and Instrument + JSONC comments + contrast rejection
    let classic_json = r##"
    {
        // Classic custom theme
        "name": "Skokholm Sunset",
        "base": "classic",
        "layout": "classic",
        "fill": ["#1C1026", "#351A40", "#1C1026"],
        "fillKind": "conic",
        "ink": "#FFF7F0",
        "accent": "#FF7A59",
        "panel": "#1E1428",
        "sidebar": "#160F1F",
        "font": "spectral",
        "caps": false,
        "coverColors": true,
        "coverShade": 0.8
    }
    "##;
    let parsed_classic = Designs::parse(classic_json).expect("classic JSON theme");
    assert!(!parsed_classic.instrument);
    assert_eq!(parsed_classic.fill_kind, "conic");
    let look_classic = Look::from_design(parsed_classic);
    assert_eq!(look_classic.font_key(), "spectral");
    assert!(matches!(
        look_classic.notch_fill(),
        Brush::ConicGradient { .. }
    ));

    let instrument_json = r##"
    {
        "name": "Deck Zero",
        "base": "instrument",
        "layout": "instrument",
        "ink": "#F2F4F8",
        "accent": "#66D9EF",
        "panel": "#0E1014",
        "sidebar": "#07080A",
        "font": "plex",
        "caps": true,
        "corners": 4
    }
    "##;
    let parsed_inst = Designs::parse(instrument_json).expect("instrument JSON theme");
    assert!(parsed_inst.instrument);
    let look_inst = Look::from_design(parsed_inst);
    let theme_inst = HubTheme::from_look(look_inst.clone());
    assert_eq!(look_inst.font_key(), "plex");
    assert_eq!(look_inst.heading("Mixer"), "MIXER");
    assert_eq!(theme_inst.icon_tile_tokens(theme_inst.accent, 32.0).radius, 3.0);

    // Contrast rejection
    let low_contrast_json = r##"{"name":"Bad","ink":"#222222","panel":"#252525"}"##;
    assert!(Designs::parse(low_contrast_json).is_err());

    // AppSettings integration
    let settings = AppSettings {
        design: "aurora".to_string(),
        accent_color: "#FF5500".to_string(),
        ..Default::default()
    };
    let settings_theme = HubTheme::from_settings(&settings);
    assert_eq!(settings_theme.accent, Color32(0xFFFF_5500));

    // CoverWashController + SkyFadeController transitions
    let classic_look = Look::from_design(Designs::find(Some("classic"), &[]));
    let mut wash = CoverWashController::new();
    let tex_id = holm_ui::TextureId(99);
    wash.update(&classic_look, Some((tex_id, 24, 24)), 0.65, true, true, true, 0.0);
    assert!(wash.is_animating());
    assert!(wash.step(0.35));
    assert!(!wash.step(0.80));
    assert!((wash.front().opacity - 1.0).abs() < 1e-6);

    let mut wash_dl = DisplayList::new();
    wash.paint_layers(
        Rect::new(0.0, 0.0, 200.0, 100.0),
        Some(ClipShape::NotchOutline {
            x: 0.0,
            y: 0.0,
            w: 200.0,
            h: 100.0,
            r: 10.0,
            ear: ClipShape::MAX_EAR,
        }),
        &mut wash_dl,
    );
    assert!(wash_dl
        .commands
        .iter()
        .any(|c| matches!(c, DisplayCommand::DrawTexturedQuad { .. })));

    let mut sky_fade = SkyFadeController::new();
    sky_fade.update(true, &classic_look, true, false, true, 1.0);
    assert!(sky_fade.is_animating());
    assert!(sky_fade.step(1.03)); // still inside 60ms delay
    assert_eq!(sky_fade.opacity, 0.0);
    assert!(sky_fade.step(1.30));
    assert!(sky_fade.opacity > 0.0 && sky_fade.opacity < 1.0);
    assert!(!sky_fade.step(1.70));
    assert!((sky_fade.opacity - 1.0).abs() < 1e-6);
    sky_fade.update(true, &classic_look, true, true, true, 2.0); // media hides sky in 160ms
    assert!(!sky_fade.step(2.20));
    assert_eq!(sky_fade.opacity, 0.0);
}

struct MockMediaState {
    session: Option<MediaState>,
    timeline: Option<MediaTimeline>,
    cover: Option<Vec<u8>>,
}

type MediaListener = Arc<dyn Fn(bool) + Send + Sync>;

struct MockMediaPlatform {
    state: Mutex<MockMediaState>,
    listener: Mutex<Option<MediaListener>>,
    read_async_calls: AtomicUsize,
    read_timeline_calls: AtomicUsize,
    read_cover_calls: AtomicUsize,
    play_pause_calls: AtomicUsize,
}

impl MockMediaPlatform {
    fn new(session: Option<MediaState>, cover: Option<Vec<u8>>) -> Self {
        let timeline = session.as_ref().and_then(|s| s.timeline);
        Self {
            state: Mutex::new(MockMediaState {
                session,
                timeline,
                cover,
            }),
            listener: Mutex::new(None),
            read_async_calls: AtomicUsize::new(0),
            read_timeline_calls: AtomicUsize::new(0),
            read_cover_calls: AtomicUsize::new(0),
            play_pause_calls: AtomicUsize::new(0),
        }
    }

    fn emit(&self, full: bool) {
        if let Some(cb) = self.listener.lock().unwrap().clone() {
            cb(full);
        }
    }
}

impl MediaPlatform for MockMediaPlatform {
    fn start_async(&self) -> BoxFuture<'_, ()> {
        Box::pin(std::future::ready(()))
    }

    fn subscribe_changed(&self, cb: Arc<dyn Fn(bool) + Send + Sync>) -> Subscription {
        *self.listener.lock().unwrap() = Some(cb);
        Subscription::empty()
    }

    fn read_async(&self) -> BoxFuture<'_, Option<MediaState>> {
        self.read_async_calls.fetch_add(1, Ordering::SeqCst);
        let sess = self.state.lock().unwrap().session.clone();
        Box::pin(std::future::ready(sess))
    }

    fn read_timeline(&self) -> Option<MediaTimeline> {
        self.read_timeline_calls.fetch_add(1, Ordering::SeqCst);
        self.state.lock().unwrap().timeline
    }

    fn read_cover_async(&self) -> BoxFuture<'_, Option<Vec<u8>>> {
        self.read_cover_calls.fetch_add(1, Ordering::SeqCst);
        let cov = self.state.lock().unwrap().cover.clone();
        Box::pin(std::future::ready(cov))
    }

    fn play_pause(&self) {
        self.play_pause_calls.fetch_add(1, Ordering::SeqCst);
    }
    fn play(&self) {}
    fn pause(&self) {}
    fn next(&self) {}
    fn previous(&self) {}
    fn seek(&self, _position: jiff::SignedDuration) {}
    fn set_shuffle(&self, _on: bool) {}
    fn set_repeat(&self, _mode: i32) {}
}

#[tokio::test]
async fn media_service_debounce_same_timeline_fast_path_and_cover_math() {
    // 1. CoverMath decode_cover verification with a real PNG
    let mut rgba = vec![0u8; 32 * 32 * 4];
    for px in rgba.as_chunks_mut::<4>().0 {
        px.copy_from_slice(&[240, 90, 40, 255]);
    }
    let cover_png = encode_test_png(32, 32, &rgba);
    let decoded_direct = decode_cover(&cover_png).expect("decode_cover");
    assert_eq!(decoded_direct.backdrop.width, CoverMath::BACKDROP_SIZE as u32);
    assert_eq!(decoded_direct.backdrop.height, CoverMath::BACKDROP_SIZE as u32);
    assert!(decoded_direct.shade > 0.0 && decoded_direct.shade <= 1.0);
    assert!(decoded_direct.art.width <= 160);

    // 2. MediaInfo timeline extrapolation & SameTimeline/SameAs checks
    let t0 = jiff::Timestamp::from_millisecond(1_700_000_000_000).unwrap();
    let info_a = MediaInfo {
        title: "Track A".into(),
        artist: "Artist A".into(),
        is_playing: true,
        rate: 1.0,
        position: jiff::SignedDuration::from_secs(10),
        duration: jiff::SignedDuration::from_secs(180),
        position_stamp: Some(t0),
        ..Default::default()
    };
    let t_plus_1s = jiff::Timestamp::from_millisecond(1_700_000_001_000).unwrap();
    assert_eq!(
        info_a.current_position_at(t_plus_1s),
        jiff::SignedDuration::from_secs(11)
    );

    let info_b = MediaInfo {
        position: jiff::SignedDuration::from_millis(10_200),
        position_stamp: Some(t0),
        ..info_a.clone()
    };
    assert!(info_a.same_timeline_at(&info_b, t_plus_1s));
    assert!(info_a.same_as_at(&info_b, t_plus_1s));

    let info_c = MediaInfo {
        position: jiff::SignedDuration::from_millis(10_800),
        position_stamp: Some(t0),
        ..info_a.clone()
    };
    assert!(!info_a.same_timeline_at(&info_c, t_plus_1s));
    assert!(!info_a.same_as_at(&info_c, t_plus_1s));

    // 3. Full MediaService pipeline: debounce coalescing, fast-path, cover decode, texture store
    let initial = MediaState {
        title: "Skokholm".into(),
        artist: "Islet".into(),
        album: "Coast".into(),
        app: "Spotify".into(),
        app_id: "spotify".into(),
        is_playing: true,
        rate: 1.0,
        timeline: Some(MediaTimeline {
            position: jiff::SignedDuration::from_secs(15),
            duration: jiff::SignedDuration::from_secs(200),
            stamp: jiff::Timestamp::now(),
        }),
        ..Default::default()
    };
    let platform = Arc::new(MockMediaPlatform::new(Some(initial), Some(cover_png)));
    let dispatcher = Arc::new(QueueUiDispatcher::new());
    let textures = Arc::new(Mutex::new(TextureStore::new()));
    let service = MediaService::with_texture_store(
        platform.clone(),
        dispatcher.clone(),
        textures.clone(),
    );

    let notifications = Arc::new(Mutex::new(Vec::<(Option<String>, bool)>::new()));
    let notif_ref = notifications.clone();
    service.on_changed(Arc::new(move |info, track_changed| {
        notif_ref
            .lock()
            .unwrap()
            .push((info.map(|m| m.title.clone()), track_changed));
    }));

    service.start().await;

    // Rapid burst of 5 pokes should coalesce via 120ms debounce into 1 refresh
    for _ in 0..5 {
        platform.emit(true);
    }
    let mut drained = 0usize;
    let deadline = tokio::time::Instant::now() + Duration::from_secs(2);
    while tokio::time::Instant::now() < deadline {
        drained += dispatcher.drain();
        if drained >= 1 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    tokio::time::sleep(Duration::from_millis(100)).await;
    drained += dispatcher.drain();
    assert_eq!(drained, 1);
    assert_eq!(platform.read_async_calls.load(Ordering::SeqCst), 1);
    assert_eq!(platform.read_cover_calls.load(Ordering::SeqCst), 1);

    let shown = service.shown().expect("shown MediaInfo");
    assert_eq!(shown.title, "Skokholm");
    assert!(shown.art.is_some());
    assert!(shown.backdrop.is_some());
    {
        let store = textures.lock().unwrap();
        assert!(store.get(shown.art.as_ref().unwrap().texture_id).is_some());
        assert!(store.get(shown.backdrop.as_ref().unwrap().texture_id).is_some());
    }

    let old_art_id = shown.art.as_ref().unwrap().texture_id;
    let old_bg_id = shown.backdrop.as_ref().unwrap().texture_id;

    // Unchanged-timeline fast-path: `poke(false)` within < 500 ms must NOT call `read_async`
    service.poke(false);
    service.refresh_now().await;
    assert_eq!(platform.read_timeline_calls.load(Ordering::SeqCst), 1);
    assert_eq!(platform.read_async_calls.load(Ordering::SeqCst), 1);
    assert_eq!(dispatcher.drain(), 0);

    // SameAs dedupe on `poke(true)` when nothing changed
    service.poke(true);
    service.refresh_now().await;
    assert_eq!(platform.read_async_calls.load(Ordering::SeqCst), 2);
    assert_eq!(platform.read_cover_calls.load(Ordering::SeqCst), 1);
    assert_eq!(dispatcher.drain(), 0);

    // Track change triggers new cover read, listener notification, and evicts old textures
    let mut blue_rgba = vec![0u8; 16 * 16 * 4];
    for px in blue_rgba.as_chunks_mut::<4>().0 {
        px.copy_from_slice(&[20, 120, 240, 255]);
    }
    let blue_png = encode_test_png(16, 16, &blue_rgba);
    {
        let mut st = platform.state.lock().unwrap();
        st.session.as_mut().unwrap().title = "New Tide".into();
        st.cover = Some(blue_png);
    }
    service.poke(true);
    service.refresh_now().await;
    assert_eq!(dispatcher.drain(), 1);
    assert_eq!(platform.read_cover_calls.load(Ordering::SeqCst), 2);
    let shown2 = service.shown().unwrap();
    assert_eq!(shown2.title, "New Tide");
    let new_art_id = shown2.art.as_ref().unwrap().texture_id;
    let new_bg_id = shown2.backdrop.as_ref().unwrap().texture_id;
    {
        let store = textures.lock().unwrap();
        assert!(store.get(old_art_id).is_none(), "old art texture must be evicted");
        assert!(store.get(old_bg_id).is_none(), "old backdrop texture must be evicted");
        assert!(store.get(new_art_id).is_some());
        assert!(store.get(new_bg_id).is_some());
    }

    // Session cleared (`None`) must also evict active art/backdrop textures
    {
        let mut st = platform.state.lock().unwrap();
        st.session = None;
    }
    service.poke(true);
    service.refresh_now().await;
    assert_eq!(dispatcher.drain(), 1);
    assert!(service.shown().is_none());
    {
        let store = textures.lock().unwrap();
        assert!(store.get(new_art_id).is_none(), "cleared session must evict art");
        assert!(store.get(new_bg_id).is_none(), "cleared session must evict backdrop");
    }

    let recorded = notifications.lock().unwrap().clone();
    assert_eq!(
        recorded,
        vec![
            (Some("Skokholm".to_string()), true),
            (Some("New Tide".to_string()), true),
            (None, false),
        ]
    );

    service.play_pause();
    assert_eq!(platform.play_pause_calls.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn gif_player_25fps_cap_gating_and_holm_gif_cache_integration() {
    assert_eq!(effective_frame_delay_ms(10), 40);
    assert_eq!(effective_frame_delay_ms(20), 40);
    assert_eq!(effective_frame_delay_ms(80), 80);
    assert!((fit_gif_height(150.0, 300, 50) - 50.0).abs() < 1e-4);
    assert!((fit_gif_height(150.0, 100, 300) - 210.0).abs() < 1e-4);
    assert_eq!(fit_gif_height(-10.0, 100, 100), 0.0);
    assert_eq!(fit_gif_height(0.0, 100, 100), 0.0);
    assert_eq!(fit_gif_height(f32::NAN, 100, 100), 0.0);
    assert_eq!(fit_gif_height(f32::INFINITY, 100, 100), 0.0);

    // Real GIF bytes -> disk cache -> holm_gif::GifCache -> GifPlayer
    let dir = tempfile::tempdir().unwrap();
    let cache = GifCache::with_folder(dir.path().to_path_buf());
    let url = "https://media.giphy.com/media/skokholm123/giphy.gif";
    let gif_bytes = build_two_frame_gif(2, 8); // 20 ms & 80 ms delays
    std::fs::write(cache.file_for(url), &gif_bytes).unwrap();

    let player = GifPlayer::new(120.0, 80.0, 10.0, Color32::BLACK, Color32::WHITE)
        .with_options(true, true, false);
    assert_eq!(player.snapshot_placeholder().0, "GIF");

    player.load_from_cache(&cache, url, 320, 120, 1000).await;
    assert!(!player.snapshot_placeholder().2); // not unavailable
    assert_eq!(player.snapshot_size(), (120.0, 120.0)); // 1x1 -> 120x120
    assert_eq!(player.current_delay_ms(), Some(40)); // 20ms clamped to 40ms (25 fps cap)

    let mut textures = TextureStore::new();
    // Detached -> gated off
    assert!(!player.is_timer_active());
    assert!(!player.tick(1050, &mut textures));

    // Attach -> starts timer
    player.set_attached(true, 1000);
    assert!(player.is_timer_active());
    assert!(player.upload_current_frame(&mut textures).is_some());
    assert_eq!(player.uploaded_frame_count(), 1);

    // 39 ms later: still blocked by 25 fps (40 ms) floor
    assert!(!player.tick(1039, &mut textures));
    assert_eq!(player.current_frame_index(), 0);

    // 40 ms later: advances to frame 1 (delay 80 ms)
    assert!(player.tick(1040, &mut textures));
    assert_eq!(player.current_frame_index(), 1);
    assert_eq!(player.current_delay_ms(), Some(80));
    // Only the shown frame stays uploaded.
    assert_eq!(player.uploaded_frame_count(), 1);

    // Visibility / active-window / animate gating
    player.set_visible(false, 1050);
    assert!(!player.is_timer_active());
    assert!(!player.tick(5000, &mut textures));
    player.set_visible(true, 5000);
    assert!(player.is_timer_active());
    // Resuming resets baseline so immediate tick at 5010 does NOT jump
    assert!(!player.tick(5010, &mut textures));
    assert!(player.tick(5080, &mut textures));
    assert_eq!(player.current_frame_index(), 0);

    player.set_window_active(false, 5100);
    assert!(!player.is_timer_active());
    player.set_window_active(true, 5100);
    assert!(player.is_timer_active());

    player.set_animate(false, 5110);
    assert!(!player.is_timer_active());
    player.set_animate(true, 5110);
    assert!(player.is_timer_active());

    // Hover-only gating
    let hover_player = GifPlayer::new(100.0, 100.0, 8.0, Color32::BLACK, Color32::WHITE)
        .with_options(true, false, true);
    hover_player.set_attached(true, 1000);
    hover_player
        .load_from_cache(&cache, url, 320, 120, 1000)
        .await;
    assert!(!hover_player.is_timer_active());
    hover_player.set_hovered(true, 1000);
    assert!(hover_player.is_timer_active());

    // BGRA8Premul conversion & PlayBrush stop handle
    let bgra_anim = Arc::new(GifAnimation {
        width: 1,
        height: 1,
        format: PixelFormat::Bgra8Premul,
        frames: vec![
            GifFrame {
                width: 1,
                height: 1,
                pixels: vec![10, 20, 200, 255],
            },
            GifFrame {
                width: 1,
                height: 1,
                pixels: vec![200, 20, 10, 255],
            },
        ],
        delays_ms: vec![15, 50],
        total_duration_ms: 65,
        bytes: 8,
    });
    let bgra_player = GifPlayer::new(60.0, 60.0, 6.0, Color32::BLACK, Color32::WHITE);
    bgra_player.set_animation(Some(Arc::clone(&bgra_anim)), 0);
    let tid = bgra_player.upload_current_frame(&mut textures).unwrap();
    // Swizzled from BGRA [10,20,200,255] -> RGBA [200,20,10,255]
    assert_eq!(textures.get(tid).unwrap().rgba_premul, vec![200, 20, 10, 255]);

    // Replacing animation must queue & evict superseded TextureIds from TextureStore
    bgra_player.set_animation(Some(Arc::clone(&bgra_anim)), 10);
    assert!(textures.get(tid).is_some(), "deferred until store flush/upload");
    let tid2 = bgra_player.upload_current_frame(&mut textures).unwrap();
    assert_ne!(tid, tid2);
    assert!(textures.get(tid).is_none(), "old GIF frame texture must be evicted on upload");
    assert!(textures.get(tid2).is_some());
    bgra_player.set_animation_with_store(Some(Arc::clone(&bgra_anim)), 20, &mut textures);
    assert!(textures.get(tid2).is_none(), "set_animation_with_store must evict immediately");
    let tid3 = bgra_player.upload_current_frame(&mut textures).unwrap();
    assert!(textures.get(tid3).is_some());

    let (mut brush, stop) = PlayBrush::start(bgra_anim, 0);
    assert!(brush.is_running());
    assert!(brush.tick(39, &mut textures).is_some());
    assert_eq!(brush.current_index(), 0);
    assert!(brush.tick(40, &mut textures).is_some());
    assert_eq!(brush.current_index(), 1);
    stop.stop();
    assert!(!brush.is_running());
    assert!(brush.tick(200, &mut textures).is_none());

    // Hub close cleanup
    GifPlayer::release_decoded(&cache, &[&player, &hover_player, &bgra_player], &mut textures);
    assert_eq!(player.uploaded_frame_count(), 0);
    assert!(!player.is_timer_active());
}

#[test]
fn all_13_procedural_controls_render_2x_png_and_behave_interactively() {
    let mut text = TextEngine::new(false);
    let classic = Look::from_design(Designs::find(Some("classic"), &[]));
    let instrument = Look::from_design(Designs::find(Some("instrument"), &[]));
    let aero = Look::from_design(Designs::find(Some("aero"), &[]));
    let prism_look = Look::from_design(Designs::find(Some("liquid"), &[]));

    // 1. AeroScenery
    let aero_notch = AeroScenery::new(false);
    let aero_sidebar = AeroScenery::new(true);
    assert_eq!(aero_notch.detail_opacity(32.0), 0.0);
    assert!(aero_notch.detail_opacity(65.0) > 0.4 && aero_notch.detail_opacity(65.0) < 0.6);
    assert_eq!(aero_notch.detail_opacity(120.0), 1.0);
    assert_eq!(aero_sidebar.detail_opacity(20.0), 1.0);

    // 2. BatteryGlyph
    let bat_low = BatteryGlyph::from_look(15.0, false, &classic);
    let bat_mid = BatteryGlyph::from_look(65.0, false, &classic);
    let bat_chg = BatteryGlyph::from_look(80.0, true, &classic);
    assert_eq!(bat_low.fill_color(), BatteryGlyph::RED);
    assert_eq!(bat_mid.fill_color(), classic.ink);
    assert_eq!(bat_chg.fill_color(), BatteryGlyph::GREEN);

    // 3. DesignDetail
    assert!(DesignDetail::from_design(&classic.current, false).is_none());
    let dd_bp = DesignDetail::from_design(&Designs::find(Some("blueprint"), &[]), false).unwrap();
    let dd_mn = DesignDetail::from_design(&Designs::find(Some("marginnotes"), &[]), false).unwrap();
    let dd_cd = DesignDetail::from_design(&Designs::find(Some("commanddeck"), &[]), true).unwrap();

    // 4. DotMatrix & DotTextBlock
    assert_eq!(DotMatrix::ALL_SUPPORTED_CHARS.len(), DotMatrix::GLYPH_COUNT);
    let all_chars: String = DotMatrix::ALL_SUPPORTED_CHARS.iter().collect();
    assert!(DotMatrix::try_layout(&all_chars).is_some());
    assert!(DotMatrix::try_layout("HELLO 12:34!").is_some());
    let dot_block = DotTextBlock::new(
        "12:45",
        TextStyle {
            font_size: 20.0,
            color: Color32::WHITE,
            ..TextStyle::default()
        },
        DotMatrix::DESIGN_ID,
    );
    assert!(dot_block.uses_dots().is_some());
    let dot_fallback = DotTextBlock::new("Hello", TextStyle::default(), "classic");
    assert!(dot_fallback.uses_dots().is_none());

    // 5. MiniSlider (interactive drag + Scene::dispatch_pointer_* + capture + offset rect)
    let changing = Arc::new(Mutex::new(Vec::<f64>::new()));
    let committed = Arc::new(Mutex::new(Vec::<f64>::new()));
    let slider = MiniSlider::new(&prism_look).with_value(0.25);
    let ch_c = changing.clone();
    slider.set_on_changing(Some(Arc::new(move |v| ch_c.lock().unwrap().push(v))));
    let co_c = committed.clone();
    slider.set_on_committed(Some(Arc::new(move |v| co_c.lock().unwrap().push(v))));

    let mut slider_scene = Scene::new();
    slider_scene.set_style(
        slider_scene.root,
        Style {
            size: Size {
                width: length(200.0),
                height: length(24.0),
            },
            padding: taffy::Rect {
                left: length(20.0),
                right: length(0.0),
                top: length(4.0),
                bottom: length(0.0),
            },
            ..Default::default()
        },
    );
    let root = slider_scene.root;
    let slider_node = slider.attach_to_scene(
        &mut slider_scene,
        root,
        Style {
            size: Size {
                width: length(160.0),
                height: length(16.0),
            },
            ..Default::default()
        },
    );
    slider_scene.layout(200.0, 24.0, &mut text);
    assert_eq!(
        slider_scene.nodes[slider_node].window_rect,
        Rect::new(20.0, 4.0, 160.0, 16.0)
    );
    assert_eq!(slider.bar_thickness(), 4.0);
    // Hover enter via Scene::dispatch_pointer_move
    slider_scene.dispatch_pointer_move(60.0, 12.0);
    assert!(slider.is_hover());
    assert_eq!(slider.bar_thickness(), 7.0);
    // Right-click must NOT capture or drag
    slider_scene.dispatch_pointer_down(60.0, 12.0, PointerButton::Right);
    assert_eq!(slider_scene.captured_node, None);
    assert!(!slider.is_dragging());
    // Left-click at midpoint (x = 20 + 80 = 100) captures and sets 0.5
    slider_scene.dispatch_pointer_down(100.0, 12.0, PointerButton::Left);
    assert_eq!(slider_scene.captured_node, Some(slider_node));
    assert!(slider.is_dragging());
    assert!((slider.value() - 0.5).abs() < 1e-4);
    // Drag outside vertical bounds (y = 80.0) still routes via capture (x = 140 -> 120/160 = 0.75)
    slider_scene.dispatch_pointer_move(140.0, 80.0);
    assert!((slider.value() - 0.75).abs() < 1e-4);
    // Drag past left and right edges clamps to [0.0, 1.0], then return to 0.75
    slider_scene.dispatch_pointer_move(0.0, 80.0);
    assert!((slider.value() - 0.0).abs() < 1e-4);
    slider_scene.dispatch_pointer_move(250.0, 80.0);
    assert!((slider.value() - 1.0).abs() < 1e-4);
    slider_scene.dispatch_pointer_move(140.0, 80.0);
    assert!((slider.value() - 0.75).abs() < 1e-4);
    // Release outside bounds releases capture & fires on_committed
    slider_scene.dispatch_pointer_up(140.0, 80.0, PointerButton::Left);
    assert_eq!(slider_scene.captured_node, None);
    assert!(!slider.is_dragging());
    assert_eq!(committed.lock().unwrap().as_slice(), &[0.75]);
    assert_eq!(changing.lock().unwrap().len(), 5);
    // Subsequent move outside bounds fires on_pointer_exit
    slider_scene.dispatch_pointer_move(140.0, 80.0);
    assert!(!slider.is_hover());
    assert_eq!(slider.bar_thickness(), 4.0);

    // 6. NotchButton (Default, Row, Pill across Classic & Instrument)
    let clicks = Arc::new(AtomicUsize::new(0));
    let btn_round = NotchButton::default_round(&classic, NotchButtonContent::Icon('\u{E768}', 14.0));
    let cl_c = clicks.clone();
    btn_round.set_on_click(Some(Arc::new(move || {
        cl_c.fetch_add(1, Ordering::SeqCst);
    })));
    btn_round.pointer_down();
    assert!(!btn_round.pointer_up(false)); // outside bounds -> no click
    btn_round.pointer_down();
    assert!(btn_round.pointer_up(true)); // inside -> click!
    assert_eq!(clicks.load(Ordering::SeqCst), 1);

    let btn_row = NotchButton::row(&instrument, NotchButtonContent::Label("Audio".into()));
    let btn_pill = NotchButton::pill(&classic, "Open", None);
    btn_pill.pointer_enter();
    let (kind, _, scale, opacity, _, over, _) = btn_pill.state_snapshot();
    assert_eq!(kind, NotchButtonKind::Pill);
    assert!((scale - 0.94).abs() < 1e-4);
    assert!((opacity - 0.82).abs() < 1e-4);
    assert!(over);
    assert_eq!(btn_row.state_snapshot().0, NotchButtonKind::Row);

    // 7. PrismGlass (outline + pointer light + rounded surface)
    let prism_outline = PrismGlass::new(14.0);
    prism_outline.apply_outline(
        ClipShape::notch_outline_path(10.0, 0.0, 200.0, 40.0, 10.0, ClipShape::MAX_EAR),
        40.0,
    );
    prism_outline.aim_light(100.0, 200.0);
    assert_eq!(prism_outline.light_center(), Some(0.5));
    let prism_hub = PrismGlass::new(16.0);

    // 8. SkyLayer (day vs starry night)
    let sky_night = SkyLayer::new(Some(Sky::sky_for(23, None, None)));
    let sky_day = SkyLayer::new(Some(Sky::sky_for(12, None, None)));

    // 9. ToggleSwitch (Classic, Instrument, Prism, Aero + BackEaseOut animation)
    let toggle_classic = ToggleSwitch::new(&classic, false);
    assert_eq!(toggle_classic.logical_size(), (40.0, 24.0));
    toggle_classic.set(true, true, 0.0);
    assert!(toggle_classic.is_animating());
    assert!(toggle_classic.step(0.12));
    assert!(!toggle_classic.step(0.25));
    assert!((toggle_classic.position() - 1.0).abs() < 1e-6);

    let toggle_inst = ToggleSwitch::new(&instrument, true);
    assert_eq!(toggle_inst.logical_size(), (32.0, 18.0));
    let toggle_prism = ToggleSwitch::new(&prism_look, true);
    let toggle_aero = ToggleSwitch::new(&aero, true);

    // 10. UpdateBadge (idle vs progress ring)
    let badge_idle = UpdateBadge::new(20.0);
    let mut badge_prog = UpdateBadge::new(24.0);
    badge_prog.set_progress(65.0);

    // 11. UsageRing & AiMarks (Claude 13-ray spark + Codex knot + spinner)
    assert_eq!(UsageRing::color_of(Some(20.0)), AMPLE_COLOR);
    assert_eq!(UsageRing::color_of(Some(55.0)), WATCH_COLOR);
    assert_eq!(UsageRing::color_of(Some(85.0)), CRITICAL_COLOR);
    let ring = UsageRing::new(28.0, Color32::WHITE);
    ring.update(
        &AiUsageSnapshot {
            tool: AiTool::ClaudeCode,
            percent: Some(74.0),
            label: "5h".into(),
            resets_at: None,
            tokens_in_window: 1000,
            active: vec![AiSession {
                tool: AiTool::ClaudeCode,
                project: "Holm".into(),
                step: None,
                last_active: jiff::Timestamp::now(),
            }],
            is_limit: false,
            limits: vec![],
            reported_at: None,
            is_stale: false,
            week_percent: None,
            busiest_tokens: 0,
        },
        true,
    );
    assert!(ring.is_spinning());
    assert!(ring.step(0.35));

    // 12 & 13. VerityFace & VerityLane (+ TreatView)
    let petted = Arc::new(AtomicUsize::new(0));
    let ate_count = Arc::new(AtomicUsize::new(0));
    let lane = VerityLane::new(Color32::WHITE, 7);
    let pet_c = petted.clone();
    lane.set_on_petted(Some(Arc::new(move || {
        pet_c.fetch_add(1, Ordering::SeqCst);
    })));
    let ate_c = ate_count.clone();
    lane.set_on_ate(Some(Arc::new(move || {
        ate_c.fetch_add(1, Ordering::SeqCst);
    })));
    lane.set_active(true, 0.0);
    lane.set_mood(VerityMood::Dancing, 0.25);
    assert!(lane.is_timer_active());
    lane.face.express(VerityCue::Cheer, 0.30);
    assert!(lane.face.needs_frames_at(0.40));
    lane.feed(300.0);
    assert!(lane.position().3); // treat dropped!
    lane.tick(0.033, 0.40, Rect::new(0.0, 0.0, 300.0, 46.0), &[]);
    lane.pointer_down(150.0, 30.0, 0.50);
    lane.pointer_up(0.55); // click-up without drag -> pet callback!
    assert_eq!(petted.load(Ordering::SeqCst), 1);

    let free = VerityLane::free_stretches(
        Rect::new(0.0, 0.0, 300.0, 46.0),
        &[Rect::new(100.0, 10.0, 40.0, 24.0)],
    );
    assert_eq!(free.len(), 2);

    // Render all 13 controls onto one 2x DisplayList -> CpuRenderer::render_offscreen_png
    let mut list = DisplayList::new();
    list.push(DisplayCommand::FillRoundedRect {
        rect: Rect::new(0.0, 0.0, 640.0, 360.0),
        radii: [0.0; 4],
        brush: Brush::Solid(Color32(0xFF14_161A)),
        shadow: None,
    });

    aero_notch.paint(Rect::new(10.0, 10.0, 180.0, 96.0), &mut list);
    aero_sidebar.paint(Rect::new(200.0, 10.0, 120.0, 96.0), &mut list);
    sky_night.paint(Rect::new(330.0, 10.0, 300.0, 120.0), &mut list);
    sky_day.paint(Rect::new(330.0, 140.0, 300.0, 80.0), &mut list);

    bat_low.paint(Rect::new(16.0, 120.0, 25.0, 12.0), &mut list);
    bat_chg.paint(Rect::new(50.0, 120.0, 25.0, 12.0), &mut list);
    dd_bp.paint(Rect::new(90.0, 116.0, 80.0, 32.0), &mut list);
    dd_mn.paint(Rect::new(180.0, 116.0, 60.0, 32.0), &mut list);
    dd_cd.paint(Rect::new(250.0, 116.0, 60.0, 32.0), &mut list);

    dot_block.paint(Rect::new(16.0, 160.0, 180.0, 28.0), &mut list, &mut text);
    slider.paint(Rect::new(16.0, 200.0, 160.0, 16.0), &mut list);
    btn_round.paint(Rect::new(190.0, 194.0, 28.0, 28.0), &mut list, &mut text);
    btn_row.paint(Rect::new(230.0, 194.0, 90.0, 28.0), &mut list, &mut text);
    btn_pill.paint(Rect::new(330.0, 195.0, 64.0, 26.0), &mut list, &mut text);

    prism_outline.paint(Rect::new(10.0, 236.0, 220.0, 44.0), &mut list);
    prism_hub.paint(Rect::new(240.0, 236.0, 100.0, 44.0), &mut list);

    toggle_classic.paint(Rect::new(16.0, 294.0, 40.0, 24.0), &mut list);
    toggle_inst.paint(Rect::new(66.0, 297.0, 32.0, 18.0), &mut list);
    toggle_prism.paint(Rect::new(108.0, 294.0, 40.0, 24.0), &mut list);
    toggle_aero.paint(Rect::new(158.0, 294.0, 40.0, 24.0), &mut list);

    badge_idle.paint(Rect::new(212.0, 296.0, 20.0, 20.0), &mut list);
    badge_prog.paint(Rect::new(242.0, 294.0, 24.0, 24.0), &mut list);

    ring.paint(Rect::new(278.0, 292.0, 28.0, 28.0), &mut list);
    AiMarks::paint(
        AiTool::Codex,
        Rect::new(316.0, 294.0, 24.0, 24.0),
        Some(Color32::WHITE),
        &mut list,
    );

    let sleepy_face = VerityFace::new(Color32::WHITE);
    sleepy_face.set_mood(VerityMood::Asleep, 1.0);
    sleepy_face.paint(Rect::new(354.0, 290.0, 32.0, 32.0), &mut list, &mut text);
    lane.paint(Rect::new(400.0, 280.0, 220.0, 48.0), &mut list, &mut text);

    let textures = TextureStore::new();
    let png = CpuRenderer::render_offscreen_png(&list, &text.atlas, &textures, 640, 360, 2.0)
        .expect("2x offscreen PNG");
    let (pw, ph, rgba) = decode_png_rgba(&png);
    assert_eq!((pw, ph), (1280, 720));
    // Verify rich varied pixels (not solid/blank)
    let unique_samples: HashSet<[u8; 4]> = rgba
        .as_chunks::<4>()
        .0
        .iter()
        .step_by(97)
        .map(|px| [px[0], px[1], px[2], px[3]])
        .collect();
    assert!(
        unique_samples.len() > 25,
        "expected rich 2x control render, got {} unique sampled colors",
        unique_samples.len()
    );
    assert!(count_non_transparent_pixels(&rgba) == 1280 * 720);
}

fn px_at(rgba: &[u8], phys_w: u32, lx: f32, ly: f32, scale: f32) -> [u8; 4] {
    let px = (lx * scale).floor() as usize;
    let py = (ly * scale).floor() as usize;
    let idx = (py * phys_w as usize + px) * 4;
    [rgba[idx], rgba[idx + 1], rgba[idx + 2], rgba[idx + 3]]
}

fn assert_px_near(actual: [u8; 4], expected: [u8; 4], tol: i16, label: &str) {
    for ch in 0..4 {
        let diff = (actual[ch] as i16 - expected[ch] as i16).abs();
        assert!(
            diff <= tol,
            "{label}: channel {ch} mismatch actual={actual:?} expected={expected:?} (tol={tol})"
        );
    }
}

fn bright_bbox_in_phys_rect(
    rgba: &[u8],
    phys_w: u32,
    phys_x_range: std::ops::Range<u32>,
    phys_y_range: std::ops::Range<u32>,
) -> (usize, u32, u32, u32, u32, u8) {
    let mut count = 0usize;
    let mut min_x = u32::MAX;
    let mut max_x = 0u32;
    let mut min_y = u32::MAX;
    let mut max_y = 0u32;
    let mut max_alpha = 0u8;
    for py in phys_y_range {
        for px in phys_x_range.clone() {
            let idx = (py as usize * phys_w as usize + px as usize) * 4;
            let a = rgba[idx + 3];
            max_alpha = max_alpha.max(a);
            if rgba[idx] > 100 && a > 100 {
                count += 1;
                min_x = min_x.min(px);
                max_x = max_x.max(px);
                min_y = min_y.min(py);
                max_y = max_y.max(py);
            }
        }
    }
    (count, min_x, max_x, min_y, max_y, max_alpha)
}

fn push_text_at(
    text: &mut TextEngine,
    content: &str,
    font_size: f32,
    color: Color32,
    origin_x: f32,
    origin_y: f32,
    list: &mut DisplayList,
) {
    let style = TextStyle {
        font_family: "sans".to_string(),
        font_size,
        color,
        ..TextStyle::default()
    };
    let laid = text.layout_text(content, &style, None);
    for batch in &laid.runs {
        let glyphs = batch
            .glyphs
            .iter()
            .map(|g| PositionedGlyph {
                glyph_key: g.glyph_key,
                x: origin_x + g.x,
                y: origin_y + g.y,
            })
            .collect();
        list.push(DisplayCommand::DrawGlyphRun {
            color: batch.color,
            glyphs,
        });
    }
}

#[test]
fn gpu_primary_probe_and_cpu_fallback_parity() {
    // 1. Validate WGSL shaders offline (always runs even without GPU)
    WgpuRenderer::validate_wgsl_shaders().expect("WGSL shaders valid");

    // 2. Headless AutoGpuWithCpuFallback gracefully falls back to CpuRenderer
    assert_eq!(
        RenderBackend::resolve(None, None, None),
        RenderBackend::AutoGpuWithCpuFallback
    );
    assert!(matches!(
        WgpuRenderer::new(NativeWindow::Headless, 200, 100, 2.0),
        Err(RenderError::NoHardwareAdapter)
    ));
    let mut active = ActiveRenderer::new_for_window(
        RenderBackend::AutoGpuWithCpuFallback,
        NativeWindow::Headless,
        200,
        140,
        2.0,
    )
    .expect("CPU fallback");
    assert!(!active.is_gpu());

    // X11 window without an Xlib Display* / XCB connection pointer must return Err and fall back
    // to CpuRenderer rather than panicking inside wgpu_hal.
    let x11_no_display = NativeWindow::X11 {
        window: NonZeroU32::new(1).unwrap(),
        visual_id: None,
    };
    assert!(matches!(
        WgpuRenderer::new(x11_no_display, 200, 100, 1.0),
        Err(RenderError::Gpu(_))
    ));
    let x11_fallback = ActiveRenderer::new_for_window(
        RenderBackend::AutoGpuWithCpuFallback,
        x11_no_display,
        200,
        100,
        1.0,
    )
    .expect("X11 without display pointer falls back cleanly to CpuRenderer");
    assert!(!x11_fallback.is_gpu());

    // 3. Build shared 160x140 @ 2.0x DisplayList exercising all parity-critical primitives
    let mut textures = TextureStore::new();
    let tex_id = TextureId(777);
    let white_4x4 = vec![255u8; 4 * 4 * 4];
    textures.insert_rgba_premul(tex_id, 4, 4, white_4x4);

    let mut list = DisplayList::new();
    // (a) Solid FillRoundedRect (left, center, right)
    list.push(DisplayCommand::FillRoundedRect {
        rect: Rect::new(6.0, 6.0, 60.0, 28.0),
        radii: [4.0; 4],
        brush: Brush::Solid(Color32::from_argb(255, 30, 160, 220)),
        shadow: None,
    });
    // (b) LinearGradient FillRoundedRect with unsorted stops
    list.push(DisplayCommand::FillRoundedRect {
        rect: Rect::new(72.0, 6.0, 80.0, 28.0),
        radii: [4.0; 4],
        brush: Brush::LinearGradient {
            start: [0.0, 0.0],
            end: [1.0, 0.0],
            stops: vec![
                GradientStop {
                    offset: 1.0,
                    color: Color32::from_argb(255, 20, 60, 240),
                },
                GradientStop {
                    offset: 0.0,
                    color: Color32::from_argb(255, 240, 40, 30),
                },
                GradientStop {
                    offset: 0.5,
                    color: Color32::from_argb(255, 40, 220, 80),
                },
            ],
        },
        shadow: None,
    });
    // (c) Centered StrokeRoundedRect & StrokeEllipse
    list.push(DisplayCommand::StrokeRoundedRect {
        rect: Rect::new(8.0, 42.0, 44.0, 20.0),
        radii: [4.0; 4],
        brush: Brush::Solid(Color32::from_argb(255, 240, 200, 40)),
        width: 2.0,
    });
    list.push(DisplayCommand::StrokeEllipse {
        center: [76.0, 52.0],
        rx: 12.0,
        ry: 12.0,
        brush: Brush::Solid(Color32::from_argb(255, 80, 220, 160)),
        width: 3.0,
    });
    // (d) Tinted DrawTexturedQuad (semi-transparent tint tests u32 CPU math & GPU tint.a premul)
    list.push(DisplayCommand::DrawTexturedQuad {
        dst: Rect::new(100.0, 42.0, 24.0, 20.0),
        uv: Rect::new(0.0, 0.0, 1.0, 1.0),
        texture: tex_id,
        tint: Color32::from_argb(128, 255, 255, 255),
        filter: TextureFilter::Nearest,
        radii: [0.0; 4],
    });
    // (e) PatternTile at non-zero origin (131, 43) and 2x scale
    list.push(DisplayCommand::FillRoundedRect {
        rect: Rect::new(131.0, 43.0, 24.0, 24.0),
        radii: [0.0; 4],
        brush: Brush::PatternTile {
            key: PatternKey::BlueprintGrid,
            width: 16.0,
            height: 16.0,
            color: Color32::from_argb(255, 60, 140, 255),
        },
        shadow: None,
    });
    // (f) StrokePath with glow
    let mut pb = VectorPathBuilder::new();
    pb.move_to([10.0, 82.0]).line_to([50.0, 82.0]);
    list.push(DisplayCommand::StrokePath {
        path: pb.build(),
        brush: Brush::Solid(Color32::WHITE),
        width: 2.0,
        cap: LineCap::Round,
        join: LineJoin::Round,
        glow: Some((Color32::from_argb(200, 255, 40, 180), 4.0)),
    });
    // (g) Negative-origin ClipShape::Rect (completely offscreen left & partially negative)
    list.push(DisplayCommand::PushClip(ClipShape::Rect(Rect::new(
        -20.0, 74.0, 15.0, 20.0,
    ))));
    list.push(DisplayCommand::FillRoundedRect {
        rect: Rect::new(0.0, 74.0, 12.0, 20.0),
        radii: [0.0; 4],
        brush: Brush::Solid(Color32::from_argb(255, 255, 0, 0)),
        shadow: None,
    });
    list.push(DisplayCommand::PopClip);

    list.push(DisplayCommand::PushClip(ClipShape::Rect(Rect::new(
        -10.0, 74.0, 100.0, 20.0,
    ))));
    list.push(DisplayCommand::FillRoundedRect {
        rect: Rect::new(70.0, 74.0, 40.0, 20.0),
        radii: [0.0; 4],
        brush: Brush::Solid(Color32::from_argb(255, 250, 120, 40)),
        shadow: None,
    });
    list.push(DisplayCommand::PopClip);

    // (h) Nested stencil clips: outer 118..154, inner 126..142
    list.push(DisplayCommand::PushClip(ClipShape::RoundedRect {
        rect: Rect::new(118.0, 72.0, 36.0, 24.0),
        radii: [6.0; 4],
    }));
    list.push(DisplayCommand::PushClip(ClipShape::RoundedRect {
        rect: Rect::new(126.0, 76.0, 16.0, 16.0),
        radii: [4.0; 4],
    }));
    list.push(DisplayCommand::FillRoundedRect {
        rect: Rect::new(110.0, 70.0, 50.0, 28.0),
        radii: [0.0; 4],
        brush: Brush::Solid(Color32::from_argb(255, 40, 220, 80)),
        shadow: None,
    });
    list.push(DisplayCommand::PopClip);
    list.push(DisplayCommand::FillRoundedRect {
        rect: Rect::new(144.0, 72.0, 16.0, 24.0),
        radii: [0.0; 4],
        brush: Brush::Solid(Color32::from_argb(255, 40, 200, 240)),
        shadow: None,
    });
    list.push(DisplayCommand::PopClip);

    let mut text = TextEngine::new(false);
    // (i) DrawGlyphRun ("Holm", font_size = 14.0, scale = 2.0) in lower-left band
    push_text_at(&mut text, "Holm", 14.0, Color32::WHITE, 8.0, 106.0, &mut list);

    // (j) Zero-size FillRoundedRect (0x0) & FillEllipse (rx=0, ry=0) must produce no stray dots
    list.push(DisplayCommand::FillRoundedRect {
        rect: Rect::new(66.0, 114.0, 0.0, 0.0),
        radii: [4.0; 4],
        brush: Brush::Solid(Color32::WHITE),
        shadow: None,
    });
    list.push(DisplayCommand::FillEllipse {
        center: [74.0, 114.0],
        rx: 0.0,
        ry: 0.0,
        brush: Brush::Solid(Color32::WHITE),
    });

    // (k) PushLayer { opacity: 0.5 } + StrokePath { glow: Some(...) } core & halo parity
    list.push(DisplayCommand::PushLayer {
        opacity: 0.5,
        transform: Affine2D::IDENTITY,
    });
    let mut gpb = VectorPathBuilder::new();
    gpb.move_to([84.0, 116.0]).line_to([112.0, 116.0]);
    list.push(DisplayCommand::StrokePath {
        path: gpb.build(),
        brush: Brush::Solid(Color32::WHITE),
        width: 3.0,
        cap: LineCap::Round,
        join: LineJoin::Round,
        glow: Some((Color32::from_argb(255, 0, 220, 255), 4.0)),
    });
    list.push(DisplayCommand::PopLayer);

    // (l) Off-center RadialGradient { origin != center } on both SDF rect & FillPath
    let off_center_radial = Brush::RadialGradient {
        center: [0.5, 0.5],
        origin: [0.25, 0.5],
        radius: [0.5, 0.5],
        stops: vec![
            GradientStop {
                offset: 0.0,
                color: Color32::from_argb(255, 255, 40, 20),
            },
            GradientStop {
                offset: 1.0,
                color: Color32::from_argb(255, 20, 80, 255),
            },
        ],
    };
    list.push(DisplayCommand::FillRoundedRect {
        rect: Rect::new(122.0, 102.0, 32.0, 16.0),
        radii: [0.0; 4],
        brush: off_center_radial.clone(),
        shadow: None,
    });
    let mut rpb = VectorPathBuilder::new();
    rpb.move_to([122.0, 120.0])
        .line_to([154.0, 120.0])
        .line_to([154.0, 136.0])
        .line_to([122.0, 136.0])
        .close();
    list.push(DisplayCommand::FillPath {
        path: rpb.build(),
        brush: off_center_radial,
        even_odd: false,
    });

    active.render(&list, &text.atlas, &textures).expect("CPU render");
    let mut cpu = CpuRenderer::new(NativeWindow::Headless, 160, 140, 2.0);
    cpu.render_to_pixmap(&list, &text.atlas, &textures);
    let cpu_w = cpu.pixmap().width();
    let cpu_h = cpu.pixmap().height();
    assert_eq!((cpu_w, cpu_h), (320, 280));
    let cpu_premul = cpu.pixmap().data();

    // Verify CPU assertions across all primitives
    assert_eq!(px_at(cpu_premul, cpu_w, 12.25, 20.25, 2.0), [30, 160, 220, 255]);
    assert_eq!(px_at(cpu_premul, cpu_w, 36.25, 20.25, 2.0), [30, 160, 220, 255]);
    assert_eq!(px_at(cpu_premul, cpu_w, 60.25, 20.25, 2.0), [30, 160, 220, 255]);
    assert_eq!(px_at(cpu_premul, cpu_w, 112.25, 52.25, 2.0), [128, 128, 128, 128]);
    assert_eq!(px_at(cpu_premul, cpu_w, 131.25, 43.25, 2.0), [60, 140, 255, 255]);
    assert_eq!(px_at(cpu_premul, cpu_w, 133.25, 45.25, 2.0), [0, 0, 0, 0]);
    assert_eq!(px_at(cpu_premul, cpu_w, 147.25, 59.25, 2.0), [60, 140, 255, 255]);
    assert!(px_at(cpu_premul, cpu_w, 30.25, 79.25, 2.0)[3] > 0);
    assert_eq!(px_at(cpu_premul, cpu_w, 4.25, 84.25, 2.0), [0, 0, 0, 0]);
    assert_eq!(px_at(cpu_premul, cpu_w, 80.25, 84.25, 2.0), [250, 120, 40, 255]);
    assert_eq!(px_at(cpu_premul, cpu_w, 95.25, 84.25, 2.0), [0, 0, 0, 0]);
    assert_eq!(px_at(cpu_premul, cpu_w, 134.25, 84.25, 2.0), [40, 220, 80, 255]);
    assert_eq!(px_at(cpu_premul, cpu_w, 148.25, 84.25, 2.0), [40, 200, 240, 255]);
    assert_eq!(px_at(cpu_premul, cpu_w, 156.25, 84.25, 2.0), [0, 0, 0, 0]);

    // CPU DrawGlyphRun ("Holm" at 2.0x) sanity checks
    let (cpu_glyph_count, cpu_gx0, cpu_gx1, cpu_gy0, cpu_gy1, _) =
        bright_bbox_in_phys_rect(cpu_premul, cpu_w, 0..120, 204..276);
    let cpu_glyph_h = cpu_gy1.saturating_sub(cpu_gy0) + 1;
    assert!(
        cpu_glyph_count > 300,
        "expected >300 bright glyph pixels at 2x on CPU, got {cpu_glyph_count}"
    );
    assert!(
        cpu_glyph_h >= 18,
        "expected glyph bbox height >= 18 at 2x on CPU, got {cpu_glyph_h} (y={cpu_gy0}..={cpu_gy1})"
    );
    assert_eq!(px_at(cpu_premul, cpu_w, 66.25, 114.25, 2.0), [0, 0, 0, 0]);
    assert_eq!(px_at(cpu_premul, cpu_w, 74.25, 114.25, 2.0), [0, 0, 0, 0]);

    // 4. Real offscreen WgpuRenderer parity against CpuRenderer (skipped only if no hardware GPU)
    let mut gpu = match WgpuRenderer::new_offscreen(160, 140, 2.0) {
        Ok(r) => r,
        Err(RenderError::NoHardwareAdapter) => {
            eprintln!("gpu_primary_probe_and_cpu_fallback_parity: skipped GPU parity (NoHardwareAdapter)");
            return;
        }
        Err(e) => panic!("unexpected WgpuRenderer::new_offscreen error: {e}"),
    };
    eprintln!("gpu_primary_probe_and_cpu_fallback_parity: running real hardware WgpuRenderer parity");
    let (gpu_w, gpu_h, gpu_premul) = gpu
        .render_offscreen_to_rgba(&list, &text.atlas, &textures)
        .expect("GPU offscreen render");
    assert_eq!((gpu_w, gpu_h), (cpu_w, cpu_h));

    // Solid rect left, center, right (catches TriangleStrip left-drop & right double-blend)
    for lx in [12.25, 36.25, 60.25] {
        assert_px_near(
            px_at(&gpu_premul, gpu_w, lx, 20.25, 2.0),
            px_at(cpu_premul, cpu_w, lx, 20.25, 2.0),
            2,
            "solid rect parity",
        );
    }
    // Linear gradient left, center, right (also catches unsorted stops)
    for lx in [76.25, 112.25, 148.25] {
        assert_px_near(
            px_at(&gpu_premul, gpu_w, lx, 20.25, 2.0),
            px_at(cpu_premul, cpu_w, lx, 20.25, 2.0),
            8,
            "linear gradient parity",
        );
    }
    // Centered StrokeRoundedRect & StrokeEllipse alignment (outer half + center + hollow interior)
    assert_px_near(
        px_at(&gpu_premul, gpu_w, 30.25, 42.25, 2.0),
        px_at(cpu_premul, cpu_w, 30.25, 42.25, 2.0),
        2,
        "stroke rect centerline",
    );
    assert!(
        px_at(&gpu_premul, gpu_w, 30.25, 41.25, 2.0)[3] >= 160,
        "StrokeRoundedRect outer half must be covered (centered stroke)"
    );
    assert_eq!(px_at(&gpu_premul, gpu_w, 30.25, 46.25, 2.0), [0, 0, 0, 0]);
    assert_px_near(
        px_at(&gpu_premul, gpu_w, 76.25, 40.25, 2.0),
        px_at(cpu_premul, cpu_w, 76.25, 40.25, 2.0),
        2,
        "stroke ellipse centerline",
    );
    assert!(
        px_at(&gpu_premul, gpu_w, 76.25, 39.25, 2.0)[3] >= 100,
        "StrokeEllipse outer half must be covered (centered stroke)"
    );
    assert_eq!(px_at(&gpu_premul, gpu_w, 76.25, 52.25, 2.0), [0, 0, 0, 0]);

    // Tinted DrawTexturedQuad premultiplied RGBA parity
    let gpu_tinted = px_at(&gpu_premul, gpu_w, 112.25, 52.25, 2.0);
    assert!(gpu_tinted[0] <= gpu_tinted[3] + 1, "tinted RGB must be premultiplied: {gpu_tinted:?}");
    assert_px_near(
        gpu_tinted,
        px_at(cpu_premul, cpu_w, 112.25, 52.25, 2.0),
        2,
        "tinted quad parity",
    );

    // PatternTile at non-zero origin and 2x scale
    for (lx, ly) in [(131.25, 43.25), (133.25, 45.25), (147.25, 59.25)] {
        assert_px_near(
            px_at(&gpu_premul, gpu_w, lx, ly, 2.0),
            px_at(cpu_premul, cpu_w, lx, ly, 2.0),
            2,
            "pattern tile 2x non-zero origin parity",
        );
    }

    // StrokePath with glow halo
    assert_px_near(
        px_at(&gpu_premul, gpu_w, 30.25, 82.25, 2.0),
        px_at(cpu_premul, cpu_w, 30.25, 82.25, 2.0),
        4,
        "stroke path core",
    );
    let gpu_halo = px_at(&gpu_premul, gpu_w, 30.25, 79.25, 2.0);
    assert!(
        gpu_halo[3] > 5 && gpu_halo[0] > gpu_halo[1],
        "expected pink glow halo on GPU at (30.25, 79.25), got {gpu_halo:?}"
    );

    // Negative-origin ClipShape::Rect scissor clamping
    assert_eq!(px_at(&gpu_premul, gpu_w, 4.25, 84.25, 2.0), [0, 0, 0, 0]);
    assert_px_near(
        px_at(&gpu_premul, gpu_w, 80.25, 84.25, 2.0),
        [250, 120, 40, 255],
        2,
        "negative-origin clip inside",
    );
    assert_eq!(px_at(&gpu_premul, gpu_w, 95.25, 84.25, 2.0), [0, 0, 0, 0]);

    // Nested stencil clips restore outer clip on PopClip
    assert_px_near(
        px_at(&gpu_premul, gpu_w, 134.25, 84.25, 2.0),
        [40, 220, 80, 255],
        2,
        "nested stencil inner",
    );
    assert_px_near(
        px_at(&gpu_premul, gpu_w, 148.25, 84.25, 2.0),
        [40, 200, 240, 255],
        2,
        "nested stencil restored outer",
    );
    assert_eq!(px_at(&gpu_premul, gpu_w, 156.25, 84.25, 2.0), [0, 0, 0, 0]);

    // DrawGlyphRun ("Holm" at 2.0x) GPU vs CPU bbox & pixel parity
    let (gpu_glyph_count, gpu_gx0, gpu_gx1, gpu_gy0, gpu_gy1, _) =
        bright_bbox_in_phys_rect(&gpu_premul, gpu_w, 0..120, 204..276);
    let gpu_glyph_h = gpu_gy1.saturating_sub(gpu_gy0) + 1;
    assert!(
        (gpu_glyph_h as i32 - cpu_glyph_h as i32).abs() <= 1,
        "DrawGlyphRun 2x height mismatch: gpu={gpu_glyph_h} (y={gpu_gy0}..={gpu_gy1}) vs cpu={cpu_glyph_h} (y={cpu_gy0}..={cpu_gy1})"
    );
    assert!(
        (gpu_gy0 as i32 - cpu_gy0 as i32).abs() <= 1
            && (gpu_gx0 as i32 - cpu_gx0 as i32).abs() <= 1
            && (gpu_gx1 as i32 - cpu_gx1 as i32).abs() <= 1,
        "DrawGlyphRun 2x bbox origin/extent mismatch: gpu=({gpu_gx0}..={gpu_gx1}, {gpu_gy0}..={gpu_gy1}) vs cpu=({cpu_gx0}..={cpu_gx1}, {cpu_gy0}..={cpu_gy1})"
    );
    assert!(
        (gpu_glyph_count as i32 - cpu_glyph_count as i32).abs()
            <= (gpu_glyph_count as i32 / 10).max(8),
        "DrawGlyphRun 2x bright pixel count mismatch: gpu={gpu_glyph_count} vs cpu={cpu_glyph_count}"
    );

    // Zero-size FillRoundedRect (0x0) & FillEllipse (rx=0, ry=0) parity
    assert_eq!(px_at(&gpu_premul, gpu_w, 66.25, 114.25, 2.0), [0, 0, 0, 0]);
    assert_eq!(px_at(&gpu_premul, gpu_w, 74.25, 114.25, 2.0), [0, 0, 0, 0]);

    // PushLayer { opacity: 0.5 } + StrokePath { glow: Some(...) } core & halo parity
    assert_px_near(
        px_at(&gpu_premul, gpu_w, 98.25, 116.25, 2.0),
        px_at(cpu_premul, cpu_w, 98.25, 116.25, 2.0),
        4,
        "translucent glow stroke core",
    );
    let gpu_layer_halo = px_at(&gpu_premul, gpu_w, 98.25, 112.25, 2.0);
    assert!(
        gpu_layer_halo[3] > 5,
        "expected translucent glow halo on GPU, got {gpu_layer_halo:?}"
    );
    assert_px_near(
        gpu_layer_halo,
        px_at(cpu_premul, cpu_w, 98.25, 112.25, 2.0),
        4,
        "translucent glow stroke halo",
    );

    // RadialGradient { center: [0.5, 0.5], origin: [0.25, 0.5], radius: [0.5, 0.5] } parity
    for (label, ly) in [("sdf_rect", 110.25), ("vector_path", 128.25)] {
        assert_px_near(
            px_at(&gpu_premul, gpu_w, 130.25, ly, 2.0),
            px_at(cpu_premul, cpu_w, 130.25, ly, 2.0),
            8,
            &format!("radial gradient near origin ({label})"),
        );
        assert_px_near(
            px_at(&gpu_premul, gpu_w, 138.25, ly, 2.0),
            px_at(cpu_premul, cpu_w, 138.25, ly, 2.0),
            8,
            &format!("radial gradient near center ({label})"),
        );
    }
}

#[test]
fn draw_glyph_run_scale_and_affine_transform_parity() {
    // 1. Compare 1x vs 2x DrawGlyphRun scaling on CpuRenderer & WgpuRenderer
    let mut text = TextEngine::new(false);
    let mut list_scale = DisplayList::new();
    push_text_at(&mut text, "Holm", 14.0, Color32::WHITE, 10.0, 12.0, &mut list_scale);

    let textures = TextureStore::new();
    let mut cpu_1x = CpuRenderer::new(NativeWindow::Headless, 160, 60, 1.0);
    cpu_1x.render_to_pixmap(&list_scale, &text.atlas, &textures);
    let (cpu_1x_count, _, _, cpu_1x_y0, cpu_1x_y1, _) =
        bright_bbox_in_phys_rect(cpu_1x.pixmap().data(), 160, 0..160, 0..60);
    let cpu_1x_h = cpu_1x_y1.saturating_sub(cpu_1x_y0) + 1;
    assert!(cpu_1x_count > 60 && cpu_1x_h >= 8);

    let mut cpu_2x = CpuRenderer::new(NativeWindow::Headless, 160, 60, 2.0);
    cpu_2x.render_to_pixmap(&list_scale, &text.atlas, &textures);
    let (cpu_2x_count, cpu_2x_x0, cpu_2x_x1, cpu_2x_y0, cpu_2x_y1, _) =
        bright_bbox_in_phys_rect(cpu_2x.pixmap().data(), 320, 0..320, 0..120);
    let cpu_2x_h = cpu_2x_y1.saturating_sub(cpu_2x_y0) + 1;
    assert!(
        (cpu_2x_h as i32 - (cpu_1x_h as i32 * 2)).abs() <= 1,
        "2x CPU glyph height should be 2 * 1x: 1x={cpu_1x_h}, 2x={cpu_2x_h}"
    );
    assert!(
        cpu_2x_count >= cpu_1x_count * 3,
        "2x CPU bright pixel count should be ~4x 1x: 1x={cpu_1x_count}, 2x={cpu_2x_count}"
    );

    // 2. Rotated & skewed PushLayer DrawGlyphRun at 2x
    let mut list_affine = DisplayList::new();
    let affine = Affine2D::translate(80.0, 40.0)
        * Affine2D::rotate_deg(30.0)
        * Affine2D::skew_x_deg(15.0)
        * Affine2D::translate(-80.0, -40.0);
    list_affine.push(DisplayCommand::PushLayer {
        opacity: 0.75,
        transform: affine,
    });
    push_text_at(
        &mut text,
        "Holm",
        14.0,
        Color32::WHITE,
        60.0,
        32.0,
        &mut list_affine,
    );
    list_affine.push(DisplayCommand::PopLayer);

    let mut cpu_rot = CpuRenderer::new(NativeWindow::Headless, 160, 80, 2.0);
    cpu_rot.render_to_pixmap(&list_affine, &text.atlas, &textures);
    let (cpu_rot_count, cpu_rx0, cpu_rx1, cpu_ry0, cpu_ry1, cpu_rot_max_a) =
        bright_bbox_in_phys_rect(cpu_rot.pixmap().data(), 320, 0..320, 0..160);
    let cpu_rot_h = cpu_ry1.saturating_sub(cpu_ry0) + 1;
    assert!(
        cpu_rot_count > 150,
        "expected >150 rotated/skewed bright pixels on CPU, got {cpu_rot_count}"
    );
    assert!(
        cpu_rot_h > cpu_2x_h + 6,
        "rotated/skewed 2x glyph height ({cpu_rot_h}) should exceed unrotated 2x height ({cpu_2x_h})"
    );
    assert!(
        cpu_rot_max_a <= 193,
        "expected opacity=0.75 max alpha <= 193 on CPU, got {cpu_rot_max_a}"
    );

    // 3. Hardware GPU parity (skipped only if no hardware GPU)
    if let Ok(mut gpu_1x) = WgpuRenderer::new_offscreen(160, 60, 1.0) {
        let (gw, gh, gpu_rgba) = gpu_1x
            .render_offscreen_to_rgba(&list_scale, &text.atlas, &textures)
            .expect("GPU 1x glyph render");
        assert_eq!((gw, gh), (160, 60));
        let (gpu_1x_count, _, _, gpu_1x_y0, gpu_1x_y1, _) =
            bright_bbox_in_phys_rect(&gpu_rgba, gw, 0..gw, 0..gh);
        let gpu_1x_h = gpu_1x_y1.saturating_sub(gpu_1x_y0) + 1;
        assert!((gpu_1x_h as i32 - cpu_1x_h as i32).abs() <= 1);
        assert!((gpu_1x_y0 as i32 - cpu_1x_y0 as i32).abs() <= 1);
        assert!(
            (gpu_1x_count as i32 - cpu_1x_count as i32).abs()
                <= (gpu_1x_count as i32 * 15 / 100).max(8),
            "1x glyph count mismatch: gpu={gpu_1x_count} vs cpu={cpu_1x_count}"
        );
    }
    if let Ok(mut gpu_2x) = WgpuRenderer::new_offscreen(160, 60, 2.0) {
        let (gw, gh, gpu_rgba) = gpu_2x
            .render_offscreen_to_rgba(&list_scale, &text.atlas, &textures)
            .expect("GPU 2x glyph render");
        assert_eq!((gw, gh), (320, 120));
        let (gpu_2x_count, gpu_2x_x0, gpu_2x_x1, gpu_2x_y0, gpu_2x_y1, _) =
            bright_bbox_in_phys_rect(&gpu_rgba, gw, 0..gw, 0..gh);
        let gpu_2x_h = gpu_2x_y1.saturating_sub(gpu_2x_y0) + 1;
        assert!((gpu_2x_h as i32 - cpu_2x_h as i32).abs() <= 1);
        assert!(
            (gpu_2x_x0 as i32 - cpu_2x_x0 as i32).abs() <= 1
                && (gpu_2x_x1 as i32 - cpu_2x_x1 as i32).abs() <= 1
                && (gpu_2x_y0 as i32 - cpu_2x_y0 as i32).abs() <= 1
                && (gpu_2x_y1 as i32 - cpu_2x_y1 as i32).abs() <= 1
        );
        assert!(
            (gpu_2x_count as i32 - cpu_2x_count as i32).abs()
                <= (gpu_2x_count as i32 * 15 / 100).max(8),
            "2x glyph count mismatch: gpu={gpu_2x_count} vs cpu={cpu_2x_count}"
        );
    }
    if let Ok(mut gpu_rot) = WgpuRenderer::new_offscreen(160, 80, 2.0) {
        let (gw, gh, gpu_rgba) = gpu_rot
            .render_offscreen_to_rgba(&list_affine, &text.atlas, &textures)
            .expect("GPU rotated/skewed glyph render");
        assert_eq!((gw, gh), (320, 160));
        let (gpu_rot_count, gpu_rx0, gpu_rx1, gpu_ry0, gpu_ry1, gpu_rot_max_a) =
            bright_bbox_in_phys_rect(&gpu_rgba, gw, 0..gw, 0..gh);
        assert!(
            (gpu_rx0 as i32 - cpu_rx0 as i32).abs() <= 2
                && (gpu_rx1 as i32 - cpu_rx1 as i32).abs() <= 2
                && (gpu_ry0 as i32 - cpu_ry0 as i32).abs() <= 2
                && (gpu_ry1 as i32 - cpu_ry1 as i32).abs() <= 2,
            "rotated/skewed DrawGlyphRun bbox mismatch: gpu=({gpu_rx0}..={gpu_rx1}, {gpu_ry0}..={gpu_ry1}) vs cpu=({cpu_rx0}..={cpu_rx1}, {cpu_ry0}..={cpu_ry1})"
        );
        assert!(
            (gpu_rot_count as i32 - cpu_rot_count as i32).abs()
                <= (gpu_rot_count as i32 * 15 / 100).max(8),
            "rotated/skewed DrawGlyphRun count mismatch: gpu={gpu_rot_count} vs cpu={cpu_rot_count}"
        );
        assert!(
            gpu_rot_max_a <= 193,
            "expected opacity=0.75 max alpha <= 193 on GPU, got {gpu_rot_max_a}"
        );
        eprintln!("draw_glyph_run_scale_and_affine_transform_parity: verified 1x/2x/affine GPU parity");
    }
}

#[test]
fn non_finite_and_domain_guards_prevent_panics_and_stuck_animations() {
    assert_eq!(fit_gif_height(-10.0, 100, 100), 0.0);
    assert_eq!(fit_gif_height(f32::NAN, 100, 100), 0.0);
    assert!(usage_arc_path(0.0, 10.0, f64::NAN).is_none());
    assert!(usage_arc_path(f32::NAN, 10.0, 50.0).is_none());
    assert!(usage_arc_path(0.0, -5.0, 50.0).is_none());

    let classic = Look::from_design(Designs::find(Some("classic"), &[]));
    let mut sky = SkyFadeController::new();
    sky.update(true, &classic, true, false, true, 0.0);
    assert!(sky.is_animating());
    assert!(!sky.step(f64::NAN));
    assert!(!sky.is_animating());
    assert!(sky.opacity.is_finite());

    let mut wash = CoverWashController::new();
    wash.update(&classic, Some((TextureId(1), 24, 24)), 0.5, true, true, true, 0.0);
    assert!(wash.is_animating());
    assert!(!wash.step(f64::NAN));
    assert!(!wash.is_animating());

    let toggle = ToggleSwitch::new(&classic, false);
    toggle.set(true, true, 0.0);
    assert!(toggle.is_animating());
    assert!(!toggle.step(f64::NAN));
    assert!(!toggle.is_animating());
    assert!(toggle.position().is_finite());

    let text = TextEngine::new(false);
    let textures = TextureStore::new();
    assert!(matches!(
        CpuRenderer::render_offscreen_png(&DisplayList::new(), &text.atlas, &textures, 16, 16, f64::NAN),
        Err(RenderError::InvalidSize(16, 16))
    ));
}

#[tokio::test]
async fn concurrent_media_service_refresh_now_coalesces_without_lost_wakeup() {
    struct BarrierMediaPlatform {
        state: Mutex<MockMediaState>,
        entered_first_read: Arc<tokio::sync::Notify>,
        release_first_read: Arc<tokio::sync::Notify>,
        read_calls: AtomicUsize,
    }

    impl MediaPlatform for BarrierMediaPlatform {
        fn start_async(&self) -> BoxFuture<'_, ()> {
            Box::pin(std::future::ready(()))
        }
        fn subscribe_changed(&self, _cb: Arc<dyn Fn(bool) + Send + Sync>) -> Subscription {
            Subscription::empty()
        }
        fn read_async(&self) -> BoxFuture<'_, Option<MediaState>> {
            let call = self.read_calls.fetch_add(1, Ordering::SeqCst);
            let entered = Arc::clone(&self.entered_first_read);
            let release = Arc::clone(&self.release_first_read);
            Box::pin(async move {
                if call == 0 {
                    entered.notify_one();
                    release.notified().await;
                }
                self.state.lock().unwrap().session.clone()
            })
        }
        fn read_timeline(&self) -> Option<MediaTimeline> {
            self.state.lock().unwrap().timeline
        }
        fn read_cover_async(&self) -> BoxFuture<'_, Option<Vec<u8>>> {
            Box::pin(std::future::ready(None))
        }
        fn play_pause(&self) {}
        fn play(&self) {}
        fn pause(&self) {}
        fn next(&self) {}
        fn previous(&self) {}
        fn seek(&self, _position: jiff::SignedDuration) {}
        fn set_shuffle(&self, _on: bool) {}
        fn set_repeat(&self, _mode: i32) {}
    }

    let entered = Arc::new(tokio::sync::Notify::new());
    let release = Arc::new(tokio::sync::Notify::new());
    let platform = Arc::new(BarrierMediaPlatform {
        state: Mutex::new(MockMediaState {
            session: Some(MediaState {
                title: "Track 1".into(),
                artist: "Artist".into(),
                app: "App".into(),
                ..Default::default()
            }),
            timeline: None,
            cover: None,
        }),
        entered_first_read: Arc::clone(&entered),
        release_first_read: Arc::clone(&release),
        read_calls: AtomicUsize::new(0),
    });
    let dispatcher = Arc::new(QueueUiDispatcher::new());
    let service = MediaService::new(platform.clone(), dispatcher);

    let s1 = service.clone();
    let h1 = tokio::spawn(async move {
        s1.refresh_now().await;
    });
    entered.notified().await;

    // Update track while first refresh is suspended, then issue concurrent refresh_now()
    {
        let mut st = platform.state.lock().unwrap();
        st.session.as_mut().unwrap().title = "Track 2".into();
    }
    let s2 = service.clone();
    let h2 = tokio::spawn(async move {
        s2.refresh_now().await;
    });
    tokio::task::yield_now().await;

    // Let first read finish; coalesced second pass must see Track 2 before h2 resolves
    release.notify_one();
    h1.await.unwrap();
    h2.await.unwrap();
    assert_eq!(platform.read_calls.load(Ordering::SeqCst), 2);
    assert_eq!(service.shown().unwrap().title, "Track 2");
}

#[test]
fn winter_controls_snowfall_santa_hat_village_candle_and_verity_winter() {
    let mut text = TextEngine::new(false);
    let festive = Look::from_design(Look::festive_design());
    let paper = Look::from_design(Designs::find(Some("paper"), &[]));

    // WinterArt palette checks across dark/light designs
    let icy_dark = WinterArt::icy_accent(&festive, Color32::from_argb(255, 200, 40, 40));
    let icy_light = WinterArt::icy_accent(&paper, Color32::from_argb(255, 200, 40, 40));
    assert_ne!(icy_dark, icy_light);
    assert!(!WinterArt::snowflake_path().segments.is_empty());

    // Snowfall scene configuration, advancement, sleigh, sparkle & rendering
    let snowfall = Snowfall::new(&festive)
        .with_corner_radius(14.0)
        .with_full_width_lights(true);
    let scene = WinterScene {
        flakes: Winter::MAX_FLAKES,
        animate: true,
        snow_trim: true,
        lights: true,
        sleigh: true,
        sparkle: true,
    };
    assert!(scene.is_visible());
    assert!(scene.is_moving());
    snowfall.set_scene(scene);
    assert!(snowfall.advance(0.05, 160.0));
    assert!(snowfall.step(1.0, 160.0));
    assert!(snowfall.step(1.033, 160.0));

    // VerityWinter paw prints + snowball
    let vw = VerityWinter::new(&festive);
    assert!(!vw.advance(0.03, 20.0, 40.0, true, true, false)); // first grounded sets last_print
    assert!(vw.advance(0.03, 30.0, 40.0, true, true, false)); // >= 8px delta adds a paw print
    assert_eq!(vw.print_count(), 1);
    vw.toss(30.0, 20.0, 200.0);
    assert!(vw.is_ball_active());
    assert!(vw.advance(0.1, 40.0, 40.0, true, true, true));

    // VerityFace wearing Santa hat + VerityLane winter dressing
    let hat_face = VerityFace::new(festive.ink).with_santa_hat(true);
    assert!(hat_face.wears_santa_hat());
    let lane = VerityLane::new(festive.ink, 42);
    lane.set_winter_look(&festive);
    lane.set_active(true, 0.0);
    lane.dress_for_winter(true, true);
    lane.tick(0.033, 0.1, Rect::new(0.0, 0.0, 240.0, 46.0), &[]);
    lane.toss_snowball();
    assert!(lane.winter().unwrap().is_ball_active());

    // MiniSlider frosted rim
    let frosted_slider = MiniSlider::new(&festive)
        .with_value(0.6)
        .with_frosted(true);
    assert!(frosted_slider.is_frosted());

    // Render all winter controls offscreen at 2x
    let mut list = DisplayList::new();
    list.push(DisplayCommand::FillRoundedRect {
        rect: Rect::new(0.0, 0.0, 420.0, 200.0),
        radii: [0.0; 4],
        brush: Brush::Solid(Color32(0xFF11_1B2D)),
        shadow: None,
    });
    snowfall.paint(Rect::new(10.0, 10.0, 400.0, 180.0), &mut list);
    WinterVillage::new(&festive).paint(Rect::new(20.0, 150.0, 120.0, 22.0), &mut list);
    SantaHat.paint(Rect::new(150.0, 140.0, 38.0, 25.0), &mut list);
    WinterCandle::new(&festive).paint(Rect::new(200.0, 145.0, 14.0, 16.0), &mut list);
    hat_face.paint(Rect::new(230.0, 140.0, 24.0, 24.0), &mut list, &mut text);
    lane.paint(Rect::new(20.0, 80.0, 240.0, 46.0), &mut list, &mut text);
    frosted_slider.paint(Rect::new(20.0, 40.0, 180.0, 16.0), &mut list);

    let textures = TextureStore::new();
    let png = CpuRenderer::render_offscreen_png(&list, &text.atlas, &textures, 420, 200, 2.0)
        .expect("winter offscreen PNG");
    let (pw, ph, rgba) = decode_png_rgba(&png);
    assert_eq!((pw, ph), (840, 400));
    assert_eq!(count_non_transparent_pixels(&rgba), 840 * 400);
}

#[test]
fn usage_ring_and_ai_marks_all_six_local_tools_antigravity_and_disabled() {
    assert!(!svg_path_to_vector_path(ANTIGRAVITY_SVG).segments.is_empty());

    let mut textures = TextureStore::new();
    let launcher_tex = AiMarks::upload_launcher_textures(&mut textures);
    assert!(launcher_tex.gemini.is_some());
    assert!(launcher_tex.copilot.is_some());

    let mut text = TextEngine::new(false);
    let mut list = DisplayList::new();
    let tools = [
        LocalAiTool::ClaudeCode,
        LocalAiTool::Codex,
        LocalAiTool::GeminiCli,
        LocalAiTool::Antigravity,
        LocalAiTool::GitHubCopilot,
        LocalAiTool::Pi,
    ];
    for (idx, &tool) in tools.iter().enumerate() {
        assert!(!UsageRing::name_of_local(tool).is_empty());
        let ring = UsageRing::new(28.0, Color32::WHITE).with_launcher_textures(launcher_tex);
        let snap = LocalAiUsageSnapshot {
            tool,
            local_usage: Some(AiLocalUsage {
                tokens: 4800,
                prompts: 2,
                sessions: 1,
            }),
            snapshot: Some(AiUsageSnapshot {
                tool: AiTool::ClaudeCode,
                percent: Some(35.0),
                label: String::new(),
                resets_at: None,
                tokens_in_window: 0,
                active: vec![],
                is_limit: true,
                limits: vec![AiUsageLimit::new(35.0, Some(300), None)],
                reported_at: None,
                is_stale: false,
                week_percent: None,
                busiest_tokens: 0,
            }),
        };
        ring.update_local(&snap, false);
        assert_eq!(ring.tool(), tool);
        assert!(!ring.is_disabled());
        ring.paint_with_text(
            Rect::new(10.0 + (idx as f32) * 36.0, 10.0, 28.0, 28.0),
            &mut list,
            Some(&mut text),
        );
    }

    // Disabled / paused Antigravity limits ring
    let agy_ring = UsageRing::new(34.0, Color32::WHITE);
    let disabled_limits = vec![
        AiUsageLimit::new(100.0, Some(300), None)
            .with_group("Claude and GPT models")
            .with_disabled(true),
    ];
    agy_ring.update_limits(
        LocalAiTool::Antigravity,
        Some(100.0),
        &disabled_limits,
        false,
        false,
        false,
    );
    assert!(agy_ring.is_disabled());
    assert_eq!(UsageRing::color_of_limit(&disabled_limits[0]), holm_ui::TRACK_COLOR);
    agy_ring.paint_with_text(Rect::new(10.0, 50.0, 34.0, 34.0), &mut list, Some(&mut text));

    let png = CpuRenderer::render_offscreen_png(&list, &text.atlas, &textures, 260, 100, 2.0)
        .expect("all 6 AI rings PNG");
    let (pw, ph, rgba) = decode_png_rgba(&png);
    assert_eq!((pw, ph), (520, 200));
    assert!(count_non_transparent_pixels(&rgba) > 100);
}

#[test]
fn hub_theme_rank_badge_and_ring_and_fonts_mono() {
    assert_eq!(FONT_MONO, "plex");
    let theme = HubTheme::from_design(Look::festive_design());
    assert!(theme.rank_badge_tokens(DevRank::None).is_none());
    assert!(theme.rank_ring(36.0, DevRank::None).is_none());

    let dev = theme.rank_badge_tokens(DevRank::Dev).unwrap();
    assert_eq!(dev.label, "Dev");
    assert_eq!(dev.bg, theme.accent);

    let admin = theme.rank_badge_tokens(DevRank::Admin).unwrap();
    assert_eq!(admin.label, "Admin");
    assert_eq!(admin.bg, theme.gold);

    let ring = theme.rank_ring(40.0, DevRank::Admin).unwrap();
    assert!((ring.width - 2.0).abs() < 1e-5);
    let large_ring = theme.rank_ring(60.0, DevRank::Dev).unwrap();
    assert!((large_ring.width - 3.0).abs() < 1e-5);
}

#[tokio::test]
async fn media_service_delayed_cover_retry_and_rewind_handling() {
    assert_eq!(COVER_RETRY_DELAYS_MS, &[350, 900, 1800, 3500]);

    let initial = MediaState {
        title: "Delayed Cover Track".into(),
        artist: "Spotify".into(),
        app: "Spotify".into(),
        is_playing: true,
        rate: 1.0,
        timeline: Some(MediaTimeline {
            position: jiff::SignedDuration::from_secs(40),
            duration: jiff::SignedDuration::from_secs(180),
            stamp: jiff::Timestamp::now(),
        }),
        ..Default::default()
    };
    let platform = Arc::new(MockMediaPlatform::new(Some(initial), None));
    let dispatcher = Arc::new(QueueUiDispatcher::new());
    let service = MediaService::new(platform.clone(), dispatcher.clone());
    service.on_changed(Arc::new(|_, _| {}));

    service.refresh_now().await;
    assert_eq!(dispatcher.drain(), 1);
    let first = service.shown().expect("track without art publishes");
    assert!(first.art.is_none());
    assert_eq!(platform.read_cover_calls.load(Ordering::SeqCst), 1);

    // Delayed cover art arrives before the first 350 ms retry fires automatically.
    let cover_png = encode_test_png(16, 16, &vec![220u8; 16 * 16 * 4]);
    {
        let mut st = platform.state.lock().unwrap();
        st.cover = Some(cover_png.clone());
    }
    tokio::time::sleep(Duration::from_millis(COVER_RETRY_DELAYS_MS[0] + 150)).await;
    assert_eq!(dispatcher.drain(), 1);
    assert_eq!(platform.read_cover_calls.load(Ordering::SeqCst), 2);
    assert!(service.shown().unwrap().art.is_some());

    // New track with missing cover: timeline poke(false) while art is None must NOT skip read_cover_async
    {
        let mut st = platform.state.lock().unwrap();
        st.session.as_mut().unwrap().title = "Second Delayed Track".into();
        st.cover = None;
    }
    service.poke(true);
    service.refresh_now().await;
    assert_eq!(dispatcher.drain(), 1);
    assert!(service.shown().unwrap().art.is_none());
    let calls_before_poke = platform.read_cover_calls.load(Ordering::SeqCst);

    {
        let mut st = platform.state.lock().unwrap();
        st.cover = Some(cover_png);
    }
    service.poke(false);
    let mut drained = 0usize;
    let deadline = tokio::time::Instant::now() + Duration::from_secs(2);
    while tokio::time::Instant::now() < deadline {
        drained += dispatcher.drain();
        if drained >= 1 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    tokio::time::sleep(Duration::from_millis(100)).await;
    drained += dispatcher.drain();
    assert_eq!(drained, 1);
    assert_eq!(
        platform.read_cover_calls.load(Ordering::SeqCst),
        calls_before_poke + 1
    );
    assert!(service.shown().unwrap().art.is_some());

    // Rewind on the same track (> 500ms jump backward) must update position cleanly
    {
        let mut st = platform.state.lock().unwrap();
        let rewound = MediaTimeline {
            position: jiff::SignedDuration::from_secs(5),
            duration: jiff::SignedDuration::from_secs(180),
            stamp: jiff::Timestamp::now(),
        };
        st.timeline = Some(rewound);
        st.session.as_mut().unwrap().timeline = Some(rewound);
    }
    service.poke(false);
    let mut drained = 0usize;
    let deadline = tokio::time::Instant::now() + Duration::from_secs(2);
    while tokio::time::Instant::now() < deadline {
        drained += dispatcher.drain();
        if drained >= 1 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    tokio::time::sleep(Duration::from_millis(100)).await;
    drained += dispatcher.drain();
    assert_eq!(drained, 1);
    let after_rewind = service.shown().unwrap();
    assert!(after_rewind.position < jiff::SignedDuration::from_secs(10));
}

//! `MediaService` wiring, `MediaBitmap` texture upload/eviction, 25fps equalizer
//! (`BAR_REST`/`BAR_LOW`/`BAR_SECONDS`/`BAR_FLOOR`), `CoverWashController`, and `SleepTimer`.

use std::f64::consts::PI;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use holm_core::settings::AppSettings;
use holm_core::tools::SleepTimer;
use holm_platform::{AudioPlatform, PlatformServices, UiDispatcher};
use holm_ui::display_list::{
    Brush, Color32, LineCap, LineJoin, PathSegment, Rect, VectorPath, VectorPathBuilder,
};
use holm_ui::text::{TextStyle, TextTrimming};
use holm_ui::{
    CoverWashController, DirtyFlags, ImageNodeData, Look, MediaInfo, MediaService, MiniSlider,
    MotionScheduler, NodeId, NodeKind, NotchButton, NotchButtonContent, Scene, TextureFilter,
    TextureId, TextureStore, UiEngine, VectorNodeData, svg_path_to_vector_path,
};
use jiff::{SignedDuration, Timestamp};
use taffy::prelude::*;

use crate::state::NotchState;
use crate::windows::notch::ai_wings::wire_notch_button;
use crate::windows::notch::lyrics::LyricsController;
use crate::windows::notch::motion::NotchMotion;
use crate::windows::notch::shape::NotchShape;
use crate::windows::notch::winter::{WINTER_ICE_COLOR, icy_accent_color};

pub const BAR_REST: [f64; 4] = [0.45, 0.85, 0.60, 0.75];
pub const BAR_LOW: [f64; 4] = [0.30, 0.40, 0.25, 0.35];
pub const BAR_SECONDS: [f64; 4] = [0.42, 0.55, 0.37, 0.49];
pub const BAR_FLOOR: f64 = 0.22;

pub const TIMER_EQ_INTERVAL_S: f64 = 0.040;
/// Own range (201+) for the notch tools' timers: 13 was `TIMER_HUB_GIF_40MS`, which the hub
/// switches off every frame, so the sleep timer never fired.
pub const TIMER_SLEEP: u64 = 201;

pub const PLAY_SVG: &str = "M3,1 L16,9 L3,17 Z";
pub const PAUSE_SVG: &str = "M3,1 L7,1 L7,17 L3,17 Z M11,1 L15,1 L15,17 L11,17 Z";
pub const NEXT_SVG: &str = "M1,2 L9,9 L1,16 Z M9,2 L17,9 L9,16 Z";
pub const PREV_SVG: &str = "M17,2 L9,9 L17,16 Z M9,2 L1,9 L9,16 Z";
const TIMER_ORANGE: Color32 = Color32(0xFFFF_9F0A);

/// Uniformly scales an SVG path to fit `[icon_w, icon_h]` and centers it inside
/// `[0, box_w] x [0, box_h]`, matching C# `IconPath(Geometry, width, height)` (`Stretch.Uniform`).
pub fn fit_icon_vector_path_in(
    svg_d: &str,
    icon_w: f32,
    icon_h: f32,
    box_w: f32,
    box_h: f32,
) -> VectorPath {
    let raw = svg_path_to_vector_path(svg_d);
    let b = raw.bounds();
    if b.width <= 1e-4 || b.height <= 1e-4 || icon_w <= 0.0 || icon_h <= 0.0 {
        return raw;
    }
    let scale = (icon_w / b.width).min(icon_h / b.height);
    let src_cx = b.x + b.width * 0.5;
    let src_cy = b.y + b.height * 0.5;
    let dst_cx = box_w * 0.5;
    let dst_cy = box_h * 0.5;
    let map = |pt: [f32; 2]| -> [f32; 2] {
        [
            (pt[0] - src_cx) * scale + dst_cx,
            (pt[1] - src_cy) * scale + dst_cy,
        ]
    };

    let mut pb = VectorPathBuilder::new();
    for seg in &raw.segments {
        match *seg {
            PathSegment::MoveTo(p) => {
                pb.move_to(map(p));
            }
            PathSegment::LineTo(p) => {
                pb.line_to(map(p));
            }
            PathSegment::QuadTo(c, p) => {
                pb.quad_to(map(c), map(p));
            }
            PathSegment::CubicTo(c1, c2, p) => {
                pb.cubic_to(map(c1), map(c2), map(p));
            }
            PathSegment::ArcTo {
                rx,
                ry,
                x_rot_deg,
                large_arc,
                sweep_cw,
                end,
            } => {
                pb.arc_to(
                    rx * scale,
                    ry * scale,
                    x_rot_deg,
                    large_arc,
                    sweep_cw,
                    map(end),
                );
            }
            PathSegment::Close => {
                pb.close();
            }
        }
    }
    pb.build()
}

/// Uniformly scales and centers an SVG path inside `[0, box_w] x [0, box_h]`.
pub fn fit_icon_vector_path(svg_d: &str, box_w: f32, box_h: f32) -> VectorPath {
    fit_icon_vector_path_in(svg_d, box_w, box_h, box_w, box_h)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SleepTickOutcome {
    None,
    UpdatedLabel,
    PausedMusic,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaCommand {
    None,
    Prev,
    PlayPause,
    Next,
    Shuffle,
    Repeat,
    SleepMenu,
}

#[derive(Debug, Clone, Default)]
pub struct MediaUpdateSummary {
    pub changed: bool,
    pub track_changed_playing_titled: bool,
    pub stopped_playing: bool,
}

type PendingMediaSlot = Arc<Mutex<Option<(Option<Arc<MediaInfo>>, bool)>>>;

pub struct MediaEqController {
    pub media: MediaService,
    pub info: Option<Arc<MediaInfo>>,
    pub info_seq: u64,
    pub sleep_timer: SleepTimer,
    pub eq_running: bool,
    pub eq_reactive: bool,
    pub eq_shown: [f64; 4],
    pub eq_started_s: f64,
    pub eq_last_s: f64,
    pub art_texture: Option<TextureId>,
    pub backdrop_texture: Option<TextureId>,
    pending_media: PendingMediaSlot,

    // Compact view nodes
    pub compact_view: NodeId,
    pub compact_art_box: NodeId,
    pub compact_art_img: NodeId,
    pub compact_right_stack: NodeId,
    pub compact_badge_logos: NodeId,
    pub compact_badge_pill: NodeId,
    pub compact_badge_text: NodeId,
    pub compact_focumon: NodeId,
    pub compact_focumon_img: NodeId,
    pub compact_focumon_fallback: NodeId,
    pub compact_focumon_fallback_text: NodeId,
    pub compact_focumon_time: NodeId,
    pub compact_focumon_candle: NodeId,
    pub compact_timer_text: NodeId,
    pub eq_panel: NodeId,
    pub eq_bars: [NodeId; 4],

    // Expanded media panel nodes
    pub media_panel: NodeId,
    pub media_head: NodeId,
    pub big_art_box: NodeId,
    pub big_art_placeholder: NodeId,
    pub big_art_img: NodeId,
    pub player_texts: NodeId,
    pub title_text: NodeId,
    pub artist_text: NodeId,
    pub app_text: NodeId,
    pub progress_row: NodeId,
    pub pos_text: NodeId,
    pub progress_slider: MiniSlider,
    pub progress_node: NodeId,
    pub remain_text: NodeId,
    pub controls_row: NodeId,
    pub shuffle_btn_node: NodeId,
    pub shuffle_icon: NodeId,
    pub prev_btn_node: NodeId,
    pub play_btn_node: NodeId,
    pub play_icon_vector: NodeId,
    pub next_btn_node: NodeId,
    pub repeat_btn_node: NodeId,
    pub repeat_icon: NodeId,
    pub lyrics: LyricsController,
    pub winter_icy: bool,
    pub winter_frosted: bool,

    // Sleep button in tool_row
    pub sleep_wrap: NodeId,
    pub sleep_btn_node: NodeId,
    pub sleep_btn: NotchButton,
    pub sleep_text: NodeId,
    sleep_rest_ink: Color32,

    pending_seek: Arc<Mutex<Option<f64>>>,
    pending_cmd: Arc<Mutex<Option<MediaCommand>>>,
    sleep_clicked: Arc<AtomicBool>,
    prev_btn: NotchButton,
    play_btn: NotchButton,
    next_btn: NotchButton,
    shuffle_btn: NotchButton,
    repeat_btn: NotchButton,
    last_media_accent: Color32,
}

impl MediaEqController {
    #[allow(clippy::too_many_arguments)]
    pub fn build(
        scene: &mut Scene,
        platform: &PlatformServices,
        dispatcher: Arc<dyn UiDispatcher>,
        island_content: NodeId,
        main_section: NodeId,
        tool_row_right: NodeId,
        look: &Look,
        now_s: f64,
    ) -> Self {
        let media = MediaService::new(Arc::clone(&platform.media), dispatcher);
        let pending_media = Arc::new(Mutex::new(None));
        let pm = Arc::clone(&pending_media);
        media.on_changed(Arc::new(move |info, track_changed| {
            *pm.lock().unwrap_or_else(|e| e.into_inner()) = Some((info, track_changed));
        }));

        // Compact view (`NotchWindow.Views.cs:48-55, 160-173`)
        let compact_view = scene.add_node(
            island_content,
            Style {
                position: Position::Absolute,
                inset: taffy::Rect {
                    left: length(0.0),
                    right: length(0.0),
                    top: length(0.0),
                    bottom: length(0.0),
                },
                flex_direction: FlexDirection::Row,
                justify_content: JustifyContent::SPACE_BETWEEN,
                align_items: AlignItems::CENTER,
                margin: taffy::Rect {
                    left: length(9.0),
                    top: length(0.0),
                    right: length(12.0),
                    bottom: length(0.0),
                },
                display: Display::None,
                ..Default::default()
            },
            NodeKind::Container {
                bg: None,
                border: None,
                radii: [0.0; 4],
                shadow: None,
            },
        );
        if let Some(n) = scene.nodes.get_mut(compact_view) {
            n.transform.opacity = 0.0;
            n.hit_test_visible = false;
            n.handlers.transparent_to_hit = true;
        }

        let compact_r = look.pick(3.0, 5.0);
        let compact_art_box = scene.add_node(
            compact_view,
            Style {
                size: Size {
                    width: length(20.0),
                    height: length(20.0),
                },
                flex_shrink: 0.0,
                ..Default::default()
            },
            NodeKind::Container {
                bg: Some(Brush::Solid(look.art_fallback)),
                border: None,
                radii: [compact_r; 4],
                shadow: None,
            },
        );
        let compact_art_img = scene.add_node(
            compact_art_box,
            Style {
                size: Size {
                    width: length(20.0),
                    height: length(20.0),
                },
                display: Display::None,
                ..Default::default()
            },
            NodeKind::Image(ImageNodeData {
                texture: TextureId(0),
                intrinsic_size: [20.0, 20.0],
                uv: Rect::new(0.0, 0.0, 1.0, 1.0),
                tint: Color32::WHITE,
                filter: TextureFilter::Linear,
                radii: [compact_r; 4],
            }),
        );

        let compact_right_stack = scene.add_node(
            compact_view,
            Style {
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::CENTER,
                ..Default::default()
            },
            NodeKind::Container {
                bg: None,
                border: None,
                radii: [0.0; 4],
                shadow: None,
            },
        );

        let compact_badge_logos = scene.add_node(
            compact_right_stack,
            Style {
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::CENTER,
                display: Display::None,
                ..Default::default()
            },
            NodeKind::Container {
                bg: None,
                border: None,
                radii: [0.0; 4],
                shadow: None,
            },
        );

        let compact_badge_pill = scene.add_node(
            compact_right_stack,
            Style {
                size: Size {
                    width: auto(),
                    height: length(16.0),
                },
                min_size: Size {
                    width: length(16.0),
                    height: length(16.0),
                },
                padding: taffy::Rect {
                    left: length(5.0),
                    top: length(0.0),
                    right: length(5.0),
                    bottom: length(0.0),
                },
                margin: taffy::Rect {
                    left: length(0.0),
                    top: length(0.0),
                    right: length(look.pick(9.0, 7.0)),
                    bottom: length(0.0),
                },
                justify_content: JustifyContent::CENTER,
                align_items: AlignItems::CENTER,
                display: Display::None,
                ..Default::default()
            },
            NodeKind::Container {
                bg: Some(Brush::Solid(Color32(0xFFFF_453A))),
                border: None,
                radii: [look.pick(3.0, 8.0); 4],
                shadow: None,
            },
        );
        let compact_badge_text = scene.add_node(
            compact_badge_pill,
            Style::default(),
            NodeKind::Text(Box::new(holm_ui::TextNodeData::new(
                "1",
                TextStyle {
                    font_family: look.font_key().to_string(),
                    font_size: 11.0,
                    weight: 600,
                    color: Color32::WHITE,
                    ..TextStyle::default()
                },
            ))),
        );

        // Compact Focumon (`NotchWindow.Focumon.cs`)
        let compact_focumon = scene.add_node(
            compact_right_stack,
            Style {
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::CENTER,
                margin: taffy::Rect {
                    left: length(0.0),
                    top: length(0.0),
                    right: length(2.0),
                    bottom: length(0.0),
                },
                display: Display::None,
                ..Default::default()
            },
            NodeKind::Container {
                bg: None,
                border: None,
                radii: [0.0; 4],
                shadow: None,
            },
        );
        let compact_focumon_img_box = scene.add_node(
            compact_focumon,
            Style {
                size: Size {
                    width: length(18.0),
                    height: length(18.0),
                },
                margin: taffy::Rect {
                    left: length(0.0),
                    top: length(0.0),
                    right: length(6.0),
                    bottom: length(0.0),
                },
                align_items: AlignItems::CENTER,
                justify_content: JustifyContent::CENTER,
                ..Default::default()
            },
            NodeKind::Container {
                bg: Some(Brush::Solid(look.art_fallback)),
                border: None,
                radii: [5.0; 4],
                shadow: None,
            },
        );
        let compact_focumon_img = scene.add_node(
            compact_focumon_img_box,
            Style {
                size: Size {
                    width: length(18.0),
                    height: length(18.0),
                },
                display: Display::None,
                ..Default::default()
            },
            NodeKind::Image(ImageNodeData {
                texture: TextureId(0),
                intrinsic_size: [18.0, 18.0],
                uv: Rect::new(0.0, 0.0, 1.0, 1.0),
                tint: Color32::WHITE,
                filter: TextureFilter::Linear,
                radii: [5.0; 4],
            }),
        );
        let compact_focumon_fallback = scene.add_node(
            compact_focumon_img_box,
            Style {
                align_items: AlignItems::CENTER,
                justify_content: JustifyContent::CENTER,
                ..Default::default()
            },
            NodeKind::Container {
                bg: None,
                border: None,
                radii: [0.0; 4],
                shadow: None,
            },
        );
        let compact_focumon_fallback_text = scene.add_node(
            compact_focumon_fallback,
            Style::default(),
            NodeKind::Text(Box::new(holm_ui::TextNodeData::new(
                "F",
                TextStyle {
                    font_family: look.font_key().to_string(),
                    font_size: 10.0,
                    weight: 600,
                    color: look.dim_notch,
                    ..TextStyle::default()
                },
            ))),
        );
        let compact_focumon_candle = super::home::add_candle(scene, compact_focumon, look, 6.0);
        let compact_focumon_time = scene.add_node(
            compact_focumon,
            Style::default(),
            NodeKind::Text(Box::new(holm_ui::TextNodeData::new(
                "0:00",
                TextStyle {
                    font_family: look.font_key().to_string(),
                    font_size: 13.0,
                    weight: 600,
                    color: look.ink,
                    ..TextStyle::default()
                },
            ))),
        );

        let compact_timer_text = scene.add_node(
            compact_right_stack,
            Style {
                display: Display::None,
                ..Default::default()
            },
            NodeKind::Text(Box::new(holm_ui::TextNodeData::new(
                "0:00",
                TextStyle {
                    font_family: look.font_key().to_string(),
                    font_size: 13.0,
                    weight: 600,
                    color: TIMER_ORANGE,
                    ..TextStyle::default()
                },
            ))),
        );

        let eq_panel = scene.add_node(
            compact_right_stack,
            Style {
                flex_direction: FlexDirection::Row,
                size: Size {
                    width: auto(),
                    height: length(14.0),
                },
                align_items: AlignItems::CENTER,
                ..Default::default()
            },
            NodeKind::Container {
                bg: None,
                border: None,
                radii: [0.0; 4],
                shadow: None,
            },
        );
        let mut eq_bars = [eq_panel; 4];
        for (i, slot) in eq_bars.iter_mut().enumerate() {
            let bar = scene.add_node(
                eq_panel,
                Style {
                    size: Size {
                        width: length(3.0),
                        height: length(14.0),
                    },
                    margin: taffy::Rect {
                        left: length(1.0),
                        top: length(0.0),
                        right: length(1.0),
                        bottom: length(0.0),
                    },
                    ..Default::default()
                },
                NodeKind::Container {
                    bg: Some(Brush::Solid(look.ink)),
                    border: None,
                    radii: [1.5; 4],
                    shadow: None,
                },
            );
            if let Some(n) = scene.nodes.get_mut(bar) {
                n.transform.origin = [0.5, 0.5];
                n.transform.scale = [1.0, BAR_REST[i] as f32];
            }
            *slot = bar;
        }

        // Expanded media panel (`NotchWindow.Views.cs:199-247`)
        let media_panel = scene.add_node(
            main_section,
            Style {
                flex_direction: FlexDirection::Column,
                size: Size {
                    width: percent(1.0),
                    height: auto(),
                },
                display: Display::None,
                ..Default::default()
            },
            NodeKind::Container {
                bg: None,
                border: None,
                radii: [0.0; 4],
                shadow: None,
            },
        );

        let media_head = scene.add_node(
            media_panel,
            Style {
                display: Display::Grid,
                grid_template_columns: vec![auto(), fr(1.0), auto()],
                align_items: AlignItems::CENTER,
                size: Size {
                    width: percent(1.0),
                    height: auto(),
                },
                ..Default::default()
            },
            NodeKind::Container {
                bg: None,
                border: None,
                radii: [0.0; 4],
                shadow: None,
            },
        );

        let big_r = look.pick(4.0, 12.0);
        let big_art_box = scene.add_node(
            media_head,
            Style {
                size: Size {
                    width: length(58.0),
                    height: length(58.0),
                },
                justify_content: JustifyContent::CENTER,
                align_items: AlignItems::CENTER,
                flex_shrink: 0.0,
                ..Default::default()
            },
            NodeKind::Container {
                bg: Some(Brush::Solid(look.art_fallback)),
                border: None,
                radii: [big_r; 4],
                shadow: None,
            },
        );
        let big_art_placeholder = scene.add_node(
            big_art_box,
            Style::default(),
            NodeKind::Icon {
                codepoint: '\u{EC4F}',
                size: 22.0,
                color: look.faint_notch,
            },
        );
        let big_art_img = scene.add_node(
            big_art_box,
            Style {
                position: Position::Absolute,
                inset: taffy::Rect {
                    left: length(0.0),
                    top: length(0.0),
                    right: length(0.0),
                    bottom: length(0.0),
                },
                display: Display::None,
                ..Default::default()
            },
            NodeKind::Image(ImageNodeData {
                texture: TextureId(0),
                intrinsic_size: [58.0, 58.0],
                uv: Rect::new(0.0, 0.0, 1.0, 1.0),
                tint: Color32::WHITE,
                filter: TextureFilter::Linear,
                radii: [big_r; 4],
            }),
        );

        let player_texts = scene.add_node(
            media_head,
            Style {
                flex_direction: FlexDirection::Column,
                justify_content: JustifyContent::CENTER,
                margin: taffy::Rect {
                    left: length(14.0),
                    top: length(0.0),
                    right: length(0.0),
                    bottom: length(0.0),
                },
                min_size: Size {
                    width: length(0.0),
                    height: auto(),
                },
                ..Default::default()
            },
            NodeKind::Container {
                bg: None,
                border: None,
                radii: [0.0; 4],
                shadow: None,
            },
        );
        let title_text = scene.add_node(
            player_texts,
            Style::default(),
            NodeKind::Text(Box::new(holm_ui::TextNodeData::new(
                "",
                TextStyle {
                    font_family: look.font_key().to_string(),
                    font_size: 15.0,
                    weight: 600,
                    color: look.ink,
                    trimming: TextTrimming::CharacterEllipsis,
                    ..TextStyle::default()
                },
            ))),
        );
        let artist_text = scene.add_node(
            player_texts,
            Style {
                margin: taffy::Rect {
                    left: length(0.0),
                    top: length(1.0),
                    right: length(0.0),
                    bottom: length(0.0),
                },
                ..Default::default()
            },
            NodeKind::Text(Box::new(holm_ui::TextNodeData::new(
                "",
                TextStyle {
                    font_family: look.font_key().to_string(),
                    font_size: 13.0,
                    color: look.dim_notch,
                    trimming: TextTrimming::CharacterEllipsis,
                    ..TextStyle::default()
                },
            ))),
        );
        let app_text = scene.add_node(
            player_texts,
            Style {
                margin: taffy::Rect {
                    left: length(0.0),
                    top: length(3.0),
                    right: length(0.0),
                    bottom: length(0.0),
                },
                ..Default::default()
            },
            NodeKind::Text(Box::new(holm_ui::TextNodeData::new(
                "",
                TextStyle {
                    font_family: look.font_key().to_string(),
                    font_size: 11.0,
                    color: look.faint_notch,
                    trimming: TextTrimming::CharacterEllipsis,
                    ..TextStyle::default()
                },
            ))),
        );

        let progress_row = scene.add_node(
            media_panel,
            Style {
                display: Display::Grid,
                grid_template_columns: vec![length(42.0), fr(1.0), length(42.0)],
                align_items: AlignItems::CENTER,
                size: Size {
                    width: percent(1.0),
                    height: auto(),
                },
                margin: taffy::Rect {
                    left: length(0.0),
                    top: length(12.0),
                    right: length(0.0),
                    bottom: length(0.0),
                },
                ..Default::default()
            },
            NodeKind::Container {
                bg: None,
                border: None,
                radii: [0.0; 4],
                shadow: None,
            },
        );
        let pos_text = scene.add_node(
            progress_row,
            Style::default(),
            NodeKind::Text(Box::new(holm_ui::TextNodeData::new(
                "0:00",
                TextStyle {
                    font_family: look.font_key().to_string(),
                    font_size: 11.0,
                    color: look.dim_notch,
                    ..TextStyle::default()
                },
            ))),
        );
        let pending_seek = Arc::new(Mutex::new(None));
        let ps = Arc::clone(&pending_seek);
        let progress_slider = MiniSlider::new(look);
        progress_slider.set_on_committed(Some(Arc::new(move |val| {
            *ps.lock().unwrap_or_else(|e| e.into_inner()) = Some(val);
        })));
        let progress_node = progress_slider.attach_to_scene(
            scene,
            progress_row,
            Style {
                margin: taffy::Rect {
                    left: length(4.0),
                    top: length(0.0),
                    right: length(4.0),
                    bottom: length(0.0),
                },
                size: Size {
                    width: auto(),
                    height: length(16.0),
                },
                ..Default::default()
            },
        );
        let remain_text = scene.add_node(
            progress_row,
            Style {
                justify_self: Some(AlignItems::END),
                ..Default::default()
            },
            NodeKind::Text(Box::new(holm_ui::TextNodeData::new(
                "-0:00",
                TextStyle {
                    font_family: look.font_key().to_string(),
                    font_size: 11.0,
                    color: look.dim_notch,
                    ..TextStyle::default()
                },
            ))),
        );

        let controls_row = scene.add_node(
            media_panel,
            Style {
                flex_direction: FlexDirection::Row,
                justify_content: JustifyContent::CENTER,
                align_items: AlignItems::CENTER,
                margin: taffy::Rect {
                    left: length(0.0),
                    top: length(6.0),
                    right: length(0.0),
                    bottom: length(0.0),
                },
                ..Default::default()
            },
            NodeKind::Container {
                bg: None,
                border: None,
                radii: [0.0; 4],
                shadow: None,
            },
        );

        let pending_cmd = Arc::new(Mutex::new(None));
        let make_cmd_btn = |scene: &mut Scene,
                            w: f32,
                            h: f32,
                            margin_lr: [f32; 2],
                            cmd: MediaCommand|
         -> (NotchButton, NodeId) {
            let btn = NotchButton::default_round(look, NotchButtonContent::None);
            let pc = Arc::clone(&pending_cmd);
            btn.set_on_click(Some(Arc::new(move || {
                *pc.lock().unwrap_or_else(|e| e.into_inner()) = Some(cmd);
            })));
            let nid = scene.add_node(
                controls_row,
                Style {
                    size: Size {
                        width: length(w),
                        height: length(h),
                    },
                    margin: taffy::Rect {
                        left: length(margin_lr[0]),
                        top: length(0.0),
                        right: length(margin_lr[1]),
                        bottom: length(0.0),
                    },
                    justify_content: JustifyContent::CENTER,
                    align_items: AlignItems::CENTER,
                    flex_shrink: 0.0,
                    ..Default::default()
                },
                NodeKind::Custom(Box::new(btn.clone())),
            );
            wire_notch_button(scene, nid, &btn);
            (btn, nid)
        };

        let (shuffle_btn, shuffle_btn_node) =
            make_cmd_btn(scene, 34.0, 34.0, [0.0, 14.0], MediaCommand::Shuffle);
        let shuffle_icon = scene.add_node(
            shuffle_btn_node,
            Style::default(),
            NodeKind::Icon {
                codepoint: '\u{E8B1}',
                size: 14.0,
                color: look.dim_notch,
            },
        );
        if let Some(n) = scene.nodes.get_mut(shuffle_icon) {
            n.handlers.transparent_to_hit = true;
        }

        let (prev_btn, prev_btn_node) =
            make_cmd_btn(scene, 42.0, 42.0, [0.0, 0.0], MediaCommand::Prev);
        let prev_vec = scene.add_node(
            prev_btn_node,
            Style {
                size: Size {
                    width: length(42.0),
                    height: length(42.0),
                },
                ..Default::default()
            },
            NodeKind::Vector(Box::new(VectorNodeData {
                path: fit_icon_vector_path_in(PREV_SVG, 21.0, 15.0, 42.0, 42.0),
                fill: Some(Brush::Solid(look.ink)),
                even_odd: false,
                stroke: Some((
                    Brush::Solid(look.ink),
                    1.6,
                    LineCap::Round,
                    LineJoin::Round,
                )),
                glow: None,
            })),
        );
        if let Some(n) = scene.nodes.get_mut(prev_vec) {
            n.handlers.transparent_to_hit = true;
        }

        let (play_btn, play_btn_node) =
            make_cmd_btn(scene, 46.0, 46.0, [16.0, 16.0], MediaCommand::PlayPause);
        let play_icon_vector = scene.add_node(
            play_btn_node,
            Style {
                size: Size {
                    width: length(46.0),
                    height: length(46.0),
                },
                ..Default::default()
            },
            NodeKind::Vector(Box::new(VectorNodeData {
                path: fit_icon_vector_path_in(PLAY_SVG, 18.0, 20.0, 46.0, 46.0),
                fill: Some(Brush::Solid(look.ink)),
                even_odd: false,
                stroke: Some((
                    Brush::Solid(look.ink),
                    1.6,
                    LineCap::Round,
                    LineJoin::Round,
                )),
                glow: None,
            })),
        );
        if let Some(n) = scene.nodes.get_mut(play_icon_vector) {
            n.handlers.transparent_to_hit = true;
        }

        let (next_btn, next_btn_node) =
            make_cmd_btn(scene, 42.0, 42.0, [0.0, 0.0], MediaCommand::Next);
        let next_vec = scene.add_node(
            next_btn_node,
            Style {
                size: Size {
                    width: length(42.0),
                    height: length(42.0),
                },
                ..Default::default()
            },
            NodeKind::Vector(Box::new(VectorNodeData {
                path: fit_icon_vector_path_in(NEXT_SVG, 21.0, 15.0, 42.0, 42.0),
                fill: Some(Brush::Solid(look.ink)),
                even_odd: false,
                stroke: Some((
                    Brush::Solid(look.ink),
                    1.6,
                    LineCap::Round,
                    LineJoin::Round,
                )),
                glow: None,
            })),
        );
        if let Some(n) = scene.nodes.get_mut(next_vec) {
            n.handlers.transparent_to_hit = true;
        }

        let (repeat_btn, repeat_btn_node) =
            make_cmd_btn(scene, 34.0, 34.0, [14.0, 0.0], MediaCommand::Repeat);
        let repeat_icon = scene.add_node(
            repeat_btn_node,
            Style::default(),
            NodeKind::Icon {
                codepoint: '\u{E8EE}',
                size: 14.0,
                color: look.dim_notch,
            },
        );
        if let Some(n) = scene.nodes.get_mut(repeat_icon) {
            n.handlers.transparent_to_hit = true;
        }

        // Sleep timer moon button in tool_row_right (`NotchWindow.Sleep.cs:19-40`)
        let sleep_wrap = scene.add_node(
            tool_row_right,
            Style {
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::CENTER,
                display: Display::None,
                ..Default::default()
            },
            NodeKind::Container {
                bg: None,
                border: None,
                radii: [0.0; 4],
                shadow: None,
            },
        );
        let sleep_text = scene.add_node(
            sleep_wrap,
            Style {
                margin: taffy::Rect {
                    left: length(0.0),
                    top: length(0.0),
                    right: length(4.0),
                    bottom: length(0.0),
                },
                display: Display::None,
                ..Default::default()
            },
            NodeKind::Text(Box::new(holm_ui::TextNodeData::new(
                "",
                TextStyle {
                    font_family: look.font_key().to_string(),
                    font_size: 10.0,
                    weight: 600,
                    color: TIMER_ORANGE,
                    ..TextStyle::default()
                },
            ))),
        );
        let sleep_btn =
            NotchButton::default_round(look, NotchButtonContent::Icon('\u{E708}', 14.0));
        let sleep_clicked = Arc::new(AtomicBool::new(false));
        let sc = Arc::clone(&sleep_clicked);
        sleep_btn.set_on_click(Some(Arc::new(move || {
            sc.store(true, Ordering::Release);
        })));
        let sleep_btn_node = scene.add_node(
            sleep_wrap,
            Style {
                size: Size {
                    width: length(30.0),
                    height: length(30.0),
                },
                flex_shrink: 0.0,
                ..Default::default()
            },
            NodeKind::Custom(Box::new(sleep_btn.clone())),
        );
        wire_notch_button(scene, sleep_btn_node, &sleep_btn);

        let lyrics = LyricsController::build(scene, media_panel, look);

        Self {
            media,
            info: None,
            info_seq: 0,
            sleep_timer: SleepTimer::new(),
            eq_running: false,
            eq_reactive: false,
            eq_shown: BAR_REST,
            eq_started_s: now_s,
            eq_last_s: now_s,
            art_texture: None,
            backdrop_texture: None,
            pending_media,
            compact_view,
            compact_art_box,
            compact_art_img,
            compact_right_stack,
            compact_badge_logos,
            compact_badge_pill,
            compact_badge_text,
            compact_focumon,
            compact_focumon_img,
            compact_focumon_fallback,
            compact_focumon_fallback_text,
            compact_focumon_time,
            compact_focumon_candle,
            compact_timer_text,
            eq_panel,
            eq_bars,
            media_panel,
            media_head,
            big_art_box,
            big_art_placeholder,
            big_art_img,
            player_texts,
            title_text,
            artist_text,
            app_text,
            progress_row,
            pos_text,
            progress_slider,
            progress_node,
            remain_text,
            controls_row,
            shuffle_btn_node,
            shuffle_icon,
            prev_btn_node,
            play_btn_node,
            play_icon_vector,
            next_btn_node,
            repeat_btn_node,
            repeat_icon,
            lyrics,
            winter_icy: false,
            winter_frosted: false,
            sleep_wrap,
            sleep_btn_node,
            sleep_btn,
            sleep_text,
            sleep_rest_ink: look.faint_notch,
            pending_seek,
            pending_cmd,
            sleep_clicked,
            prev_btn,
            play_btn,
            next_btn,
            shuffle_btn,
            repeat_btn,
            last_media_accent: look.accent,
        }
    }

    pub fn current_accent(&self, look: &Look) -> Color32 {
        let regular = match &self.info {
            Some(i) => CoverWashController::media_accent(look, i.accent),
            None => look.accent,
        };
        if !self.winter_icy {
            return regular;
        }
        match &self.info {
            Some(i) if i.art.is_some() => icy_accent_color(i.accent),
            _ => WINTER_ICE_COLOR,
        }
    }

    pub fn apply_winter_colors(
        &mut self,
        scene: &mut Scene,
        look: &Look,
        icy: bool,
        frosted: bool,
    ) {
        if self.winter_icy == icy && self.winter_frosted == frosted {
            return;
        }
        self.winter_icy = icy;
        self.winter_frosted = frosted;
        self.lyrics
            .refresh_surface(scene, look, self.info.as_deref(), icy);
        self.progress_slider.set_frosted(frosted);
        self.refresh_media_ui(scene, look);
    }

    pub fn start(&self, rt: &tokio::runtime::Handle) {
        let m = self.media.clone();
        rt.spawn(async move {
            m.start().await;
        });
    }

    /// Processes any queued `MediaService::on_changed` update on the UI thread,
    /// uploading `MediaBitmap` textures and evicting superseded ones.
    /// A player update waits for `drain_pending_media`.
    pub fn has_pending_media(&self) -> bool {
        self.pending_media.lock().unwrap_or_else(|e| e.into_inner()).is_some()
    }

    pub fn drain_pending_media(
        &mut self,
        scene: &mut Scene,
        textures: &mut TextureStore,
        look: &Look,
        settings: &AppSettings,
        choosing_place: bool,
    ) -> MediaUpdateSummary {
        let next = self
            .pending_media
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
        let Some((info, track_changed)) = next else {
            return MediaUpdateSummary::default();
        };
        let was_playing = self.info.as_ref().is_some_and(|i| i.is_playing);
        let now_playing = info.as_ref().is_some_and(|i| i.is_playing);
        let track_changed_playing_titled = track_changed
            && info
                .as_ref()
                .is_some_and(|i| i.is_playing && !i.title.is_empty());
        let stopped_playing = was_playing && !now_playing;

        self.apply_media_info(scene, textures, look, settings, info, choosing_place);

        MediaUpdateSummary {
            changed: true,
            track_changed_playing_titled,
            stopped_playing,
        }
    }

    pub fn apply_media_info(
        &mut self,
        scene: &mut Scene,
        textures: &mut TextureStore,
        look: &Look,
        settings: &AppSettings,
        info: Option<Arc<MediaInfo>>,
        choosing_place: bool,
    ) {
        let new_art = info.as_ref().and_then(|i| i.art.as_ref()).map(|b| b.texture_id);
        let new_bg = info
            .as_ref()
            .and_then(|i| i.backdrop.as_ref())
            .map(|b| b.texture_id);

        if let Some(old_art) = self.art_texture
            && Some(old_art) != new_art
        {
            textures.remove(old_art);
        }
        if let Some(old_bg) = self.backdrop_texture
            && Some(old_bg) != new_bg
        {
            textures.remove(old_bg);
        }
        // A bitmap's id is new for each decoded picture: the same id is the same picture, already
        // uploaded, and a position or play/pause update needn't copy it again.
        let fresh = |id: TextureId, shown: Option<TextureId>, textures: &TextureStore| {
            shown != Some(id) || textures.get(id).is_none()
        };
        if let Some(ref i) = info {
            if let Some(ref art) = i.art
                && fresh(art.texture_id, self.art_texture, textures)
            {
                art.upload_to(textures);
            }
            if let Some(ref bg) = i.backdrop
                && fresh(bg.texture_id, self.backdrop_texture, textures)
            {
                bg.upload_to(textures);
            }
        }
        self.art_texture = new_art;
        self.backdrop_texture = new_bg;
        self.info = info;
        self.info_seq = self.info_seq.wrapping_add(1);
        let media_shown = settings.media_controls
            && self.info.as_ref().is_some_and(|i| !i.title.is_empty())
            && !choosing_place;
        scene.set_visible(self.media_panel, media_shown);
        self.refresh_media_ui(scene, look);
    }

    pub fn refresh_media_ui(&mut self, scene: &mut Scene, look: &Look) {
        let accent = self.current_accent(look);
        self.last_media_accent = accent;

        // Equalizer bars accent
        for &bar in &self.eq_bars {
            if let Some(n) = scene.nodes.get_mut(bar)
                && let NodeKind::Container { ref mut bg, .. } = n.kind
            {
                *bg = Some(Brush::Solid(accent));
                scene.mark_dirty(bar, DirtyFlags::PAINT);
            }
        }

        let Some(ref info) = self.info else {
            scene.set_visible(self.compact_art_img, false);
            scene.set_visible(self.big_art_img, false);
            scene.set_visible(self.big_art_placeholder, true);
            return;
        };

        // Art images
        if let Some(ref art) = info.art {
            for img_node in [self.compact_art_img, self.big_art_img] {
                if let Some(n) = scene.nodes.get_mut(img_node)
                    && let NodeKind::Image(ref mut data) = n.kind
                {
                    data.texture = art.texture_id;
                    data.intrinsic_size = [art.width as f32, art.height as f32];
                }
                scene.set_visible(img_node, true);
            }
            scene.set_visible(self.big_art_placeholder, false);
        } else {
            scene.set_visible(self.compact_art_img, false);
            scene.set_visible(self.big_art_img, false);
            scene.set_visible(self.big_art_placeholder, true);
        }

        // Metadata
        scene.set_text(
            self.title_text,
            if info.title.is_empty() {
                "Nothing playing".to_string()
            } else {
                info.title.clone()
            },
        );
        scene.set_text(self.artist_text, info.artist.clone());
        scene.set_visible(self.artist_text, !info.artist.is_empty());
        let source = album_and_app(&info.album, &info.app);
        scene.set_visible(self.app_text, !source.is_empty());
        scene.set_text(self.app_text, source);

        // Play/Pause vector path
        let path_svg = if info.is_playing { PAUSE_SVG } else { PLAY_SVG };
        if let Some(n) = scene.nodes.get_mut(self.play_icon_vector)
            && let NodeKind::Vector(ref mut v) = n.kind
        {
            v.path = fit_icon_vector_path_in(path_svg, 18.0, 20.0, 46.0, 46.0);
            scene.mark_dirty(self.play_icon_vector, DirtyFlags::PAINT);
        }
        self.play_btn.set_enabled(info.can_play_pause);
        self.prev_btn.set_enabled(info.can_previous);
        self.next_btn.set_enabled(info.can_next);

        // Shuffle / Repeat visibility (`NotchWindow.Views.cs:370-379`)
        let show_shuffle = info.can_shuffle && info.shuffle.is_some();
        self.shuffle_btn.set_enabled(show_shuffle);
        if let Some(n) = scene.nodes.get_mut(self.shuffle_btn_node) {
            n.transform.opacity = if show_shuffle { 1.0 } else { 0.0 };
            n.hit_test_visible = show_shuffle;
            scene.mark_dirty(self.shuffle_btn_node, DirtyFlags::TRANSFORM);
        }
        if let Some(n) = scene.nodes.get_mut(self.shuffle_icon)
            && let NodeKind::Icon { ref mut color, .. } = n.kind
        {
            *color = if info.shuffle == Some(true) {
                accent
            } else {
                look.dim_notch
            };
            scene.mark_dirty(self.shuffle_icon, DirtyFlags::PAINT);
        }

        let show_repeat = info.can_repeat && info.repeat.is_some();
        self.repeat_btn.set_enabled(show_repeat);
        if let Some(n) = scene.nodes.get_mut(self.repeat_btn_node) {
            n.transform.opacity = if show_repeat { 1.0 } else { 0.0 };
            n.hit_test_visible = show_repeat;
            scene.mark_dirty(self.repeat_btn_node, DirtyFlags::TRANSFORM);
        }
        if let Some(n) = scene.nodes.get_mut(self.repeat_icon)
            && let NodeKind::Icon {
                ref mut codepoint,
                ref mut color,
                ..
            } = n.kind
        {
            let mode = info.repeat.unwrap_or(0);
            *codepoint = if mode == 1 { '\u{E8ED}' } else { '\u{E8EE}' };
            *color = if mode != 0 { accent } else { look.dim_notch };
            scene.mark_dirty(self.repeat_icon, DirtyFlags::PAINT);
        }

        // Progress bar
        let has_dur = info.duration > SignedDuration::from_secs(1);
        scene.set_visible(self.progress_row, has_dur);
        self.progress_slider.set_interactive(info.can_seek);
        self.progress_slider.set_fill(Brush::Solid(accent));
        self.update_live_progress(scene);
    }

    pub fn update_live_progress(&self, scene: &mut Scene) {
        let Some(ref info) = self.info else {
            return;
        };
        if info.duration <= SignedDuration::from_secs(1) {
            return;
        }
        let pos = info.current_position();
        let dur_ns = info.duration.as_nanos().max(1) as f64;
        let frac = (pos.as_nanos() as f64 / dur_ns).clamp(0.0, 1.0);
        if !self.progress_slider.is_dragging() {
            self.progress_slider.set_value(frac);
            scene.mark_dirty(self.progress_node, DirtyFlags::PAINT);
        }
        scene.set_text(self.pos_text, format_media_time(pos));
        let rem = (info.duration - pos).max(SignedDuration::ZERO);
        scene.set_text(self.remain_text, format!("-{}", format_media_time(rem)));
    }

    pub fn update_backdrop(
        &self,
        shape: &NotchShape,
        look: &Look,
        state: NotchState,
        animations: bool,
        now_s: f64,
    ) -> bool {
        let backdrop_tex = self.info.as_ref().and_then(|i| {
            i.backdrop
                .as_ref()
                .map(|b| (b.texture_id, b.width, b.height))
        });
        let shade = self.info.as_ref().map_or(0.5, |i| i.backdrop_shade);
        let is_playing = self.info.as_ref().is_some_and(|i| i.is_playing);
        let expanded = state == NotchState::Expanded;

        let mut cw = shape.cover_wash.lock().unwrap_or_else(|e| e.into_inner());
        let before = cw.shown_backdrop;
        let before_anim = cw.is_animating();
        cw.update(
            look,
            backdrop_tex,
            shade,
            is_playing,
            expanded,
            animations,
            now_s,
        );
        cw.shown_backdrop != before || cw.is_animating() != before_anim
    }

    #[allow(clippy::too_many_arguments)]
    pub fn update_equalizer(
        &mut self,
        scene: &mut Scene,
        motion: &mut MotionScheduler,
        audio: &dyn AudioPlatform,
        settings: &AppSettings,
        state: NotchState,
        has_timer: bool,
        motion_running: bool,
        hidden: bool,
        now_s: f64,
    ) {
        let wanted = state == NotchState::Media && !has_timer && settings.animations && !hidden;
        let run = wanted && !motion_running;

        // The meter keeps listening while the notch moves (the bars only rest meanwhile):
        // stopping and restarting it on every hover cost more than the frames it saved.
        let meter = wanted && settings.reactive_equalizer;
        if meter != self.eq_reactive {
            self.eq_reactive = meter;
            if meter {
                audio.start_meter();
            } else {
                audio.stop_meter();
            }
        }

        if run == self.eq_running {
            return;
        }

        // No continuous frames: each TIMER_EQ_40MS tick marks the bars it moves (25 Hz, as C#).
        self.eq_running = run;

        if !run {
            motion.set_timer_enabled(crate::state::timers::TIMER_EQ_40MS, false, now_s);
            self.eq_shown = BAR_REST;
            for (i, &bar) in self.eq_bars.iter().enumerate() {
                if let Some(n) = scene.nodes.get_mut(bar) {
                    n.transform.scale = [1.0, BAR_REST[i] as f32];
                    scene.mark_dirty(bar, DirtyFlags::TRANSFORM);
                }
            }
        } else {
            self.eq_started_s = now_s;
            self.eq_last_s = now_s;
            motion.set_timer(
                crate::state::timers::TIMER_EQ_40MS,
                TIMER_EQ_INTERVAL_S,
                true,
                now_s,
            );
        }
    }

    pub fn tick_equalizer(&mut self, scene: &mut Scene, audio: &dyn AudioPlatform, now_s: f64) {
        if !self.eq_running {
            return;
        }
        let dt = (now_s - self.eq_last_s).clamp(0.001, 0.1);
        self.eq_last_s = now_s;
        let alpha = 1.0 - (-18.0 * dt).exp();
        let t = now_s - self.eq_started_s;
        let live = self.eq_reactive && audio.meter_working();

        for i in 0..4 {
            let target = if live {
                let sample = audio.meter_bar(i, 4).clamp(0.0, 1.0) as f64;
                BAR_FLOOR + (1.0 - BAR_FLOOR) * sample
            } else {
                BAR_LOW[i] + (1.0 - BAR_LOW[i]) * (0.5 - 0.5 * (PI * t / BAR_SECONDS[i]).cos())
            };
            self.eq_shown[i] += (target - self.eq_shown[i]) * alpha;
            let sy = self.eq_shown[i].clamp(0.05, 1.0) as f32;
            if let Some(n) = scene.nodes.get_mut(self.eq_bars[i]) {
                n.transform.scale = [1.0, sy];
                scene.mark_dirty(self.eq_bars[i], DirtyFlags::TRANSFORM);
            }
        }
    }

    pub fn drain_commands(&mut self, now_s: f64, motion: &mut NotchMotion, engine: &mut UiEngine, animations: bool) -> bool {
        if let Some(frac) = self
            .pending_seek
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
            && let Some(ref info) = self.info
            && info.can_seek
            && info.duration > SignedDuration::ZERO
        {
            let target_ns = ((info.duration.as_nanos() as f64) * frac.clamp(0.0, 1.0)).round() as i64;
            self.media.seek(SignedDuration::from_nanos(target_ns));
        }

        if self.sleep_clicked.swap(false, Ordering::AcqRel) {
            return true;
        }

        let cmd = self
            .pending_cmd
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
        if let Some(c) = cmd {
            match c {
                MediaCommand::Prev => {
                    motion.pulse_element(engine, self.prev_btn_node, animations, now_s);
                    self.media.previous();
                }
                MediaCommand::PlayPause => {
                    motion.pulse_element(engine, self.play_btn_node, animations, now_s);
                    if let Some(ref info) = self.info
                        && let Some(scene) = engine.scene_mut(holm_ui::SurfaceRole::OverlayNotch)
                        && let Some(n) = scene.nodes.get_mut(self.play_icon_vector)
                        && let NodeKind::Vector(ref mut v) = n.kind
                    {
                        let next_svg = if info.is_playing { PLAY_SVG } else { PAUSE_SVG };
                        v.path = fit_icon_vector_path_in(next_svg, 18.0, 20.0, 46.0, 46.0);
                        scene.mark_dirty(self.play_icon_vector, DirtyFlags::PAINT);
                    }
                    self.media.play_pause();
                }
                MediaCommand::Next => {
                    motion.pulse_element(engine, self.next_btn_node, animations, now_s);
                    self.media.next();
                }
                MediaCommand::Shuffle => {
                    if let Some(on) = self.info.as_ref().and_then(|i| i.shuffle) {
                        self.media.set_shuffle(!on);
                    }
                }
                MediaCommand::Repeat => {
                    if let Some(mode) = self.info.as_ref().and_then(|i| i.repeat) {
                        let next = match mode {
                            0 => 2,
                            2 => 1,
                            _ => 0,
                        };
                        self.media.set_repeat(next);
                    }
                }
                MediaCommand::SleepMenu => return true,
                MediaCommand::None => {}
            }
        }
        false
    }

    pub fn show_sleep(&self, scene: &mut Scene, settings: &AppSettings, now_utc: Timestamp) {
        let enabled = settings.media_controls && settings.sleep_timer;
        scene.set_visible(self.sleep_wrap, enabled);
        if !enabled {
            return;
        }
        let running = self.sleep_timer.running();
        // As C#: a faint moon at rest, an orange one while it counts down.
        self.sleep_btn
            .set_ink(if running { TIMER_ORANGE } else { self.sleep_rest_ink });
        scene.mark_dirty(self.sleep_btn_node, holm_ui::DirtyFlags::PAINT);
        if running {
            let left = SleepTimer::short(self.sleep_timer.remaining(now_utc));
            let tip = crate::l10n::L10n::format_str("Pauses the music in {0}", &[&left]);
            scene.set_text(self.sleep_text, left);
            scene.set_visible(self.sleep_text, true);
            scene.set_tooltip(self.sleep_btn_node, Some(&tip));
        } else {
            scene.set_visible(self.sleep_text, false);
            scene.set_tooltip(self.sleep_btn_node, Some("Sleep timer"));
        }
    }

    pub fn start_sleep(
        &mut self,
        scene: &mut Scene,
        motion: &mut MotionScheduler,
        settings: &AppSettings,
        minutes: u32,
        now_utc: Timestamp,
        now_s: f64,
    ) -> bool {
        if self
            .sleep_timer
            .start(SignedDuration::from_mins(minutes as i64), now_utc)
            .is_err()
        {
            return false;
        }
        self.show_sleep(scene, settings, now_utc);
        self.schedule_sleep_timer(motion, now_utc, now_s);
        true
    }

    pub fn cancel_sleep(&mut self, scene: &mut Scene, motion: &mut MotionScheduler, settings: &AppSettings, now_utc: Timestamp, now_s: f64) {
        self.sleep_timer.cancel();
        motion.set_timer_enabled(TIMER_SLEEP, false, now_s);
        self.show_sleep(scene, settings, now_utc);
    }

    pub fn schedule_sleep_timer(&self, motion: &mut MotionScheduler, now_utc: Timestamp, now_s: f64) {
        if !self.sleep_timer.running() {
            motion.set_timer_enabled(TIMER_SLEEP, false, now_s);
            return;
        }
        let left = self.sleep_timer.remaining(now_utc);
        let interval = SleepTimer::until_next_minute(left).as_secs_f64().max(0.05) + 0.015;
        motion.set_timer(TIMER_SLEEP, interval, true, now_s);
    }

    pub fn on_sleep_tick(
        &mut self,
        scene: &mut Scene,
        motion: &mut MotionScheduler,
        settings: &AppSettings,
        now_utc: Timestamp,
        now_s: f64,
    ) -> SleepTickOutcome {
        if self.sleep_timer.take_done(now_utc) {
            motion.set_timer_enabled(TIMER_SLEEP, false, now_s);
            self.show_sleep(scene, settings, now_utc);
            if self.info.as_ref().is_some_and(|i| i.is_playing) {
                self.media.pause();
                return SleepTickOutcome::PausedMusic;
            }
            return SleepTickOutcome::None;
        }
        self.show_sleep(scene, settings, now_utc);
        self.schedule_sleep_timer(motion, now_utc, now_s);
        SleepTickOutcome::UpdatedLabel
    }
}

pub fn format_media_time(d: SignedDuration) -> String {
    let secs = d.as_secs().max(0);
    if secs >= 3600 {
        format!("{}:{:02}:{:02}", secs / 3600, (secs / 60) % 60, secs % 60)
    } else {
        format!("{}:{:02}", secs / 60, secs % 60)
    }
}

/// The line under the artist: "Album · App", or whichever of the two is known (`Views.cs`).
pub fn album_and_app(album: &str, app: &str) -> String {
    match (album.is_empty(), app.is_empty()) {
        (false, false) => format!("{album} · {app}"),
        (false, true) => album.to_string(),
        _ => app.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::album_and_app;

    #[test]
    fn the_album_comes_before_the_app() {
        assert_eq!(album_and_app("Blue", "Spotify"), "Blue · Spotify");
        assert_eq!(album_and_app("Blue", ""), "Blue");
        assert_eq!(album_and_app("", "Spotify"), "Spotify");
        assert_eq!(album_and_app("", ""), "");
    }
}

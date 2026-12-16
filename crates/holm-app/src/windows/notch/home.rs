//! Open notch Home (`HomeLayout` 6 sections, `ArrangeHome`, `ShowHomeSections`, `SpaceHome`,
//! `SwapSides`), `Today` cards, `BigClock` full view, `SkyLayer` + `SkyFadeController`,
//! `WeatherIcons` (`svg_path_to_vector_path`), `Devices`, `Output`, `Shelf`, `Focumon`, and `Idle`.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use holm_core::layout::{BigClock, HomeLayout, Sky, SkyLook};
use holm_core::settings::AppSettings;
use holm_core::system::focumon::{FocumonPhase, FocumonStatus};
use holm_core::system::weather::{WeatherKind, WeatherNow};
use holm_core::tools::reminders::ReminderList;
use holm_core::tools::shelf::Shelf;
use holm_core::tools::today::{IdleStatus, Today};
use holm_platform::{AudioOutput, BluetoothDeviceState, DeviceGlyphs, PowerState};
use holm_ui::display_list::{
    Affine2D, Brush, Color32, DisplayCommand, DisplayList, LineCap, LineJoin, Rect, VectorPath,
    VectorPathBuilder,
};
use holm_ui::text::{TextEngine, TextStyle, TextTrimming};
use holm_ui::{
    CustomControl, DirtyFlags, DotTextBlock, Look, MediaInfo, MiniSlider, NodeId, NodeKind,
    NotchButton, NotchButtonContent, Scene, SkyFadeController, TextureFilter, TextureId,
    VectorNodeData, WinterVillage, svg_path_to_vector_path,
};
use jiff::Timestamp;
use taffy::prelude::*;

use crate::state::{ActiveTool, NotchState};
use crate::windows::notch::ai_wings::{FittedPill, set_text_color, wire_notch_button};
use crate::windows::notch::shape::NotchShape;
use crate::windows::notch::weather::WeatherSuggestController;
use crate::windows::notch::winter::WinterController;

const TIMER_ORANGE: Color32 = Color32(0xFFFF_9F0A);
const NOTE_YELLOW: Color32 = Color32(0xFFFF_D60A);
const GREEN: Color32 = Color32(0xFF30_D158);
const SHELF_GRAY: Color32 = Color32(0xFF8E_8E93);
/// `BluetoothGlyph` in `NotchWindow.Output.cs`.
pub const BLUETOOTH_GLYPH: char = '\u{E702}';
const CLOUD_SVG: &str = "M4.5,12.5 H11.8 A2.7,2.7 0 0 0 12,7.1 A4,4 0 0 0 4.6,7.8 A2.35,2.35 0 0 0 4.5,12.5 Z";
const CLOCK_PREV_SVG: &str = "M17,2 L9,9 L17,16 Z M9,2 L1,9 L9,16 Z";
const CLOCK_PLAY_SVG: &str = "M3,1 L16,9 L3,17 Z";
const CLOCK_PAUSE_SVG: &str = "M3,1 H7 V17 H3 Z M11,1 H15 V17 H11 Z";
const CLOCK_NEXT_SVG: &str = "M1,2 L9,9 L1,16 Z M9,2 L17,9 L9,16 Z";

#[derive(Debug, Clone, PartialEq)]
pub enum HomeEvent {
    None,
    OpenTool(ActiveTool),
    ToggleBigClock(bool),
    SaveSettings,
    OpenWeatherPlacePrompt,
    ChooseWeatherPlace,
    FocusWeatherInput(NodeId),
    WeatherInputChanged(String),
    SubmitWeatherPlace(String),
    ToggleAudioMute,
    SetVolume(f32),
    ToggleBluetooth(String),
    OpenBluetoothMenu,
    OpenOutputMenu,
    ShelfOpenPath(String),
    ShelfRemovePath(String),
    /// A press on a shelf chip (or the shelf title: all files) moved: drag them out.
    ShelfDragOut(Vec<String>),
    ShelfClear,
    OpenFocumon,
    BigClockMediaPrev,
    BigClockMediaPlayPause,
    BigClockMediaNext,
}

/// Lets a press on `node` that moves 4 px become a drag of `paths` out of the notch
/// (`NotchWindow.Shelf.cs`); a press that doesn't move stays a click of `button`.
pub fn wire_shelf_drag(
    scene: &mut Scene,
    node: NodeId,
    button: Option<NotchButton>,
    paths: Vec<String>,
    events: &Arc<Mutex<Vec<HomeEvent>>>,
) {
    let Some(n) = scene.nodes.get_mut(node) else {
        return;
    };
    let press: Arc<Mutex<Option<(f32, f32)>>> = Arc::new(Mutex::new(None));
    let inner_down = n.handlers.on_pointer_down.take();
    let down_press = Arc::clone(&press);
    n.handlers.on_pointer_down = Some(Arc::new(move |id, ev| {
        if ev.button == Some(holm_ui::PointerButton::Left) {
            *down_press.lock().unwrap_or_else(|e| e.into_inner()) = Some((ev.x, ev.y));
            // Keeps the moves coming here while the button is down.
            ev.capture = Some(true);
            ev.handled = true;
        }
        if let Some(ref f) = inner_down {
            f(id, ev);
        }
    }));
    let inner_up = n.handlers.on_pointer_up.take();
    let up_press = Arc::clone(&press);
    n.handlers.on_pointer_up = Some(Arc::new(move |id, ev| {
        up_press.lock().unwrap_or_else(|e| e.into_inner()).take();
        if let Some(ref f) = inner_up {
            f(id, ev);
        }
    }));
    let events = Arc::clone(events);
    n.handlers.on_pointer_move = Some(Arc::new(move |_, ev| {
        let mut held = press.lock().unwrap_or_else(|e| e.into_inner());
        let Some((x0, y0)) = *held else {
            return;
        };
        if (ev.x - x0).abs() < 4.0 && (ev.y - y0).abs() < 4.0 {
            return;
        }
        *held = None;
        // The drag takes the button-up: no click, and the press lets go of the pointer.
        if let Some(ref b) = button {
            b.pointer_capture_lost();
        }
        ev.capture = Some(false);
        ev.handled = true;
        events
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(HomeEvent::ShelfDragOut(paths.clone()));
    }));
}

/// `ShelfShown`: the open notch shows this many shelf items, then "+N".
const SHELF_SHOWN: usize = 8;

/// "Shelf · 1 item" / "Shelf · N items" (`ShowShelf`).
pub fn shelf_title(count: usize) -> String {
    if count == 1 {
        crate::l10n::L10n::t("Shelf · 1 item")
    } else {
        crate::l10n::L10n::format_str("Shelf · {0} items", &[&count.to_string()])
    }
}

/// The newest items first, at most [`SHELF_SHOWN`], and how many more there are.
pub fn shelf_shown(shelf: &[String]) -> (impl Iterator<Item = &String>, usize) {
    (shelf.iter().rev().take(SHELF_SHOWN), shelf.len().saturating_sub(SHELF_SHOWN))
}

/// What the weather lookup is doing while no weather shows (`ShowWeather`'s `_weatherAdd`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct WeatherStatus {
    pub locating: bool,
    pub location_attempted: bool,
    pub fetching: bool,
}

/// The line in place of the weather: locating, no place yet, loading, or a failed lookup.
pub fn weather_status_label(status: WeatherStatus, has_place: bool) -> String {
    if status.locating {
        crate::l10n::L10n::t("Finding approximate location…")
    } else if !has_place {
        if status.location_attempted {
            crate::l10n::L10n::t("Choose weather city")
        } else {
            format!("+ {}", crate::l10n::L10n::t("Weather"))
        }
    } else if status.fetching {
        crate::l10n::L10n::t("Loading weather…")
    } else {
        // A place is saved: the lookup failed, not the city.
        crate::l10n::L10n::t("Weather unavailable · will retry")
    }
}

/// Port of `Holm.App/WeatherIcons.cs`: 9 `WeatherKind` vector symbols in a `16x16` box.
#[derive(Clone, Debug)]
pub struct WeatherIconControl {
    pub kind: WeatherKind,
    pub day: bool,
    pub size: f32,
    pub color: Color32,
}

impl WeatherIconControl {
    pub fn new(kind: WeatherKind, day: bool, size: f32, color: Color32) -> Self {
        Self {
            kind,
            day,
            size,
            color,
        }
    }

    pub fn paths(kind: WeatherKind, day: bool) -> (Vec<VectorPath>, Vec<[f32; 3]>) {
        let mut strokes: Vec<VectorPath> = Vec::new();
        let mut circles: Vec<[f32; 3]> = Vec::new();

        let add_sun = |strokes: &mut Vec<VectorPath>,
                       circles: &mut Vec<[f32; 3]>,
                       cx: f32,
                       cy: f32,
                       r: f32,
                       inner: f32,
                       outer: f32| {
            circles.push([cx, cy, r]);
            let mut pb = VectorPathBuilder::new();
            for i in 0..8 {
                let a = (i as f32) * std::f32::consts::FRAC_PI_4;
                pb.move_to([cx + inner * a.cos(), cy + inner * a.sin()])
                    .line_to([cx + outer * a.cos(), cy + outer * a.sin()]);
            }
            strokes.push(pb.build());
        };

        let add_cloud = |strokes: &mut Vec<VectorPath>, dx: f32, dy: f32, scale: f32| {
            let base = svg_path_to_vector_path(CLOUD_SVG);
            let segs = base
                .segments
                .into_iter()
                .map(|seg| transform_segment(seg, dx, dy, scale))
                .collect();
            strokes.push(VectorPath::from_segments(segs));
        };

        match kind {
            WeatherKind::Clear if day => add_sun(&mut strokes, &mut circles, 8.0, 8.0, 3.0, 5.0, 6.6),
            WeatherKind::Clear => {
                strokes.push(svg_path_to_vector_path(
                    "M10,2.6 A5.6,5.6 0 1 0 13.4,11.2 A4.6,4.6 0 0 1 10,2.6 Z",
                ));
            }
            WeatherKind::PartlyCloudy => {
                if day {
                    add_sun(&mut strokes, &mut circles, 5.6, 5.4, 2.0, 3.4, 4.5);
                } else {
                    strokes.push(svg_path_to_vector_path(
                        "M5.6,1.8 A3.6,3.6 0 1 0 8.6,6.6 A2.8,2.8 0 0 1 5.6,1.8 Z",
                    ));
                }
                add_cloud(&mut strokes, 1.6, 1.8, 0.85);
            }
            WeatherKind::Cloudy => add_cloud(&mut strokes, 0.0, 0.0, 1.0),
            WeatherKind::Fog => {
                strokes.push(svg_path_to_vector_path(
                    "M2.5,5.5 H13.5 M4,8.5 H12 M2.5,11.5 H13.5",
                ));
            }
            WeatherKind::Drizzle => {
                add_cloud(&mut strokes, 0.0, -2.2, 1.0);
                strokes.push(svg_path_to_vector_path("M6,12.2 L5.5,13.6 M10,12.2 L9.5,13.6"));
            }
            WeatherKind::Rain => {
                add_cloud(&mut strokes, 0.0, -2.2, 1.0);
                strokes.push(svg_path_to_vector_path(
                    "M5,12 L4,14.6 M8,12 L7,14.6 M11,12 L10,14.6",
                ));
            }
            WeatherKind::Snow => {
                add_cloud(&mut strokes, 0.0, -2.2, 1.0);
                for (x, y) in [(5.0_f32, 13.0_f32), (8.0, 14.4), (11.0, 13.0)] {
                    circles.push([x, y, 0.55]);
                }
            }
            WeatherKind::Thunder => {
                add_cloud(&mut strokes, 0.0, -2.2, 1.0);
                strokes.push(svg_path_to_vector_path("M8.6,11 L7,13.2 H9 L7.6,15.4"));
            }
        }

        (strokes, circles)
    }

    pub fn paint(&self, bounds: Rect, list: &mut DisplayList) {
        let (strokes, circles) = Self::paths(self.kind, self.day);
        let scale = (bounds.width.min(bounds.height) / 16.0).max(0.1);
        list.push(DisplayCommand::PushLayer {
            opacity: 1.0,
            transform: Affine2D::translate(bounds.x, bounds.y) * Affine2D::scale(scale, scale),
        });
        let brush = Brush::Solid(self.color);
        for p in strokes {
            list.push(DisplayCommand::StrokePath {
                path: p,
                brush: brush.clone(),
                width: 1.3,
                cap: LineCap::Round,
                join: LineJoin::Round,
                glow: None,
            });
        }
        for [cx, cy, r] in circles {
            if self.kind == WeatherKind::Snow && r < 1.0 {
                list.push(DisplayCommand::FillEllipse {
                    center: [cx, cy],
                    rx: r,
                    ry: r,
                    brush: brush.clone(),
                });
            } else {
                list.push(DisplayCommand::StrokeEllipse {
                    center: [cx, cy],
                    rx: r,
                    ry: r,
                    brush: brush.clone(),
                    width: 1.3,
                });
            }
        }
        list.push(DisplayCommand::PopLayer);
    }
}

impl CustomControl for WeatherIconControl {
    fn measure(
        &self,
        known: taffy::Size<Option<f32>>,
        _available: taffy::Size<AvailableSpace>,
        _text: &mut TextEngine,
    ) -> taffy::Size<f32> {
        taffy::Size {
            width: known.width.unwrap_or(self.size),
            height: known.height.unwrap_or(self.size),
        }
    }

    fn paint(&self, bounds: Rect, list: &mut DisplayList, _text: &mut TextEngine) {
        WeatherIconControl::paint(self, bounds, list);
    }
}

fn transform_segment(
    seg: holm_ui::display_list::PathSegment,
    dx: f32,
    dy: f32,
    scale: f32,
) -> holm_ui::display_list::PathSegment {
    use holm_ui::display_list::PathSegment;
    let map = |[x, y]: [f32; 2]| -> [f32; 2] {
        [(x - 8.0) * scale + 8.0 + dx, (y - 8.0) * scale + 8.0 + dy]
    };
    match seg {
        PathSegment::MoveTo(p) => PathSegment::MoveTo(map(p)),
        PathSegment::LineTo(p) => PathSegment::LineTo(map(p)),
        PathSegment::QuadTo(c, p) => PathSegment::QuadTo(map(c), map(p)),
        PathSegment::CubicTo(c1, c2, p) => PathSegment::CubicTo(map(c1), map(c2), map(p)),
        PathSegment::ArcTo {
            rx,
            ry,
            x_rot_deg,
            large_arc,
            sweep_cw,
            end,
        } => PathSegment::ArcTo {
            rx: rx * scale,
            ry: ry * scale,
            x_rot_deg,
            large_arc,
            sweep_cw,
            end: map(end),
        },
        PathSegment::Close => PathSegment::Close,
    }
}

/// All retained `NodeId`s and substate for Home, Idle, Focumon, Sky, Weather, Devices, Output, Shelf, and BigClock.
pub struct HomeController {
    pub home_layout: HomeLayout,
    applied_layout: Option<HomeLayout>,
    pub sky_fade: SkyFadeController,
    pub sky_shown: Option<SkyLook>,

    // Idle view (`NotchWindow.Views.cs:40-45`, `Today.cs`, `Weather.cs`, `Vpn.cs`)
    pub idle_view: NodeId,
    pub idle_left: NodeId,
    pub idle_clock_ctrl: Arc<Mutex<DotTextBlock>>,
    pub idle_clock_node: NodeId,
    pub idle_weather: NodeId,
    pub idle_weather_icon: NodeId,
    pub idle_weather_temp: NodeId,
    pub idle_right: NodeId,
    pub idle_status_row: NodeId,
    pub idle_status_icon: NodeId,
    pub idle_status_text: NodeId,
    pub idle_lock_icon: NodeId,

    // Focumon closed view (`NotchWindow.Focumon.cs`)
    pub focumon_view: NodeId,
    pub focumon_sprite_box: NodeId,
    pub focumon_sprite_img: NodeId,
    pub focumon_fallback: NodeId,
    pub focumon_fallback_text: NodeId,
    pub focumon_timer_text: NodeId,
    pub focumon: Option<FocumonStatus>,
    focumon_closed_candle: NodeId,
    focumon_chip: NodeId,
    focumon_chip_img: NodeId,
    focumon_chip_initial: NodeId,
    focumon_chip_candle: NodeId,
    focumon_chip_time: NodeId,
    /// The monster's picture: its address and texture, once downloaded.
    pub focumon_sprite: Option<(String, TextureId)>,
    /// Focumon's switch and the Timer candle together (`RefreshFocumonCandle`).
    pub focumon_candle: bool,

    // Expanded view & sections
    pub expanded_view: NodeId,
    pub expanded_panel: NodeId,
    pub expanded_volume_view: NodeId,
    pub exp_vol_icon: NodeId,
    pub exp_vol_slider: MiniSlider,
    pub exp_vol_slider_node: NodeId,
    pub exp_vol_text: NodeId,

    pub tool_row: NodeId,
    pub tool_row_top: NodeId,
    pub media_clock_header: NodeId,
    pub media_clock_time: NodeId,
    pub media_clock_date: NodeId,
    pub tool_bar_host: NodeId,
    pub tool_row_right: NodeId,
    pub tool_row_instrument_slot: NodeId,
    pub media_weather: NodeId,
    media_weather_icon: NodeId,
    media_weather_temp: NodeId,

    pub main_section: NodeId,
    pub tool_page_host: NodeId,
    pub clock_panel: NodeId,
    pub clock_header: NodeId,
    pub clock_stack: NodeId,
    pub greeting_node: NodeId,
    pub clock_big_ctrl: Arc<Mutex<DotTextBlock>>,
    pub clock_big_node: NodeId,
    pub date_text: NodeId,
    pub winter_countdown_node: NodeId,
    pub winter_village_node: NodeId,
    big_winter_countdown: NodeId,
    big_winter_village: NodeId,
    pub weather_box: NodeId,
    pub weather_icon_node: NodeId,
    pub weather_temp: NodeId,
    pub weather_desc: NodeId,
    pub weather_place: NodeId,
    pub weather_add_btn: NodeId,
    weather_add_ctrl: NotchButton,
    /// What the weather lookup is doing, for the line shown while there is no weather.
    pub weather_status: WeatherStatus,
    pub weather_setup: NodeId,
    pub weather_input: NodeId,
    pub weather_hint: NodeId,
    pub weather_suggest: WeatherSuggestController,

    pub today_section: NodeId,
    pub today_cards: NodeId,
    pub today_reminder_btn: NotchButton,
    pub today_reminder_node: NodeId,
    pub today_reminder_title: NodeId,
    pub today_reminder_sub: NodeId,
    pub today_note_btn: NotchButton,
    pub today_note_node: NodeId,
    pub today_note_title: NodeId,
    pub today_note_sub: NodeId,

    pub live_section: NodeId,
    pub shelf_section: NodeId,
    pub shelf_row: NodeId,
    pub shelf_header: NodeId,
    shelf_title: NodeId,

    pub status_section: NodeId,
    pub status_line_above: NodeId,
    pub status_row: NodeId,
    pub devices_panel: NodeId,
    pub sound_panel: NodeId,
    pub vol_mute_btn_node: NodeId,
    pub vol_mute_btn: NotchButton,
    pub vol_icon: NodeId,
    pub vol_slider: MiniSlider,
    pub vol_slider_node: NodeId,
    pub output_buttons_panel: NodeId,
    /// The Bluetooth and output buttons, where their menus open.
    pub bluetooth_btn_node: Option<NodeId>,
    pub output_btn_node: Option<NodeId>,
    pub status_line_below: NodeId,

    // BigClock full view (`NotchWindow.ClockView.cs`)
    pub clock_full_view: NodeId,
    pub clock_view_open: bool,
    pub clock_pinned: bool,
    pub clock_customizing: bool,
    pub clock_back_btn: NotchButton,
    pub clock_back_node: NodeId,
    pub clock_cust_btn: NotchButton,
    pub clock_cust_node: NodeId,
    pub clock_pin_btn: NotchButton,
    pub clock_pin_node: NodeId,
    pub clock_full_time_ctrl: Arc<Mutex<DotTextBlock>>,
    pub clock_full_time_node: NodeId,
    pub clock_full_seconds: NodeId,
    pub clock_full_date: NodeId,
    pub clock_cust_panel: NodeId,
    pub clock_toggle_secs_btn: NotchButton,
    pub clock_toggle_date_btn: NotchButton,
    pub clock_toggle_media_btn: NotchButton,
    pub clock_style_btn: NotchButton,
    pub clock_color_nodes: Vec<(String, NodeId)>,
    pub clock_media_bar: NodeId,
    pub clock_media_art: NodeId,
    pub clock_media_title: NodeId,
    pub clock_media_artist: NodeId,
    /// Previous, play/pause and next under the big clock.
    clock_media_btns: Vec<NotchButton>,
    clock_play_vec: NodeId,

    // Live device/weather state
    pub power: PowerState,
    pub bt_devices: Vec<BluetoothDeviceState>,
    /// Whether Bluetooth is on; `None` without Bluetooth (the button hides).
    pub radio_on: Option<bool>,
    pub outputs: Vec<AudioOutput>,
    pub current_output: Option<String>,
    pub vpn_name: Option<String>,
    pub weather: Option<WeatherNow>,
    pub weather_at: Option<Timestamp>,
    pub choosing_place: bool,
    pub last_minute_text: String,
    pub volume_level: f32,
    pub volume_muted: bool,

    // Pending UI actions
    pending_events: Arc<Mutex<Vec<HomeEvent>>>,
    last_devices_key: Mutex<Option<DevicesSnapshotKey>>,
    last_outputs_key: Mutex<Option<OutputsSnapshotKey>>,
    last_shelf_key: Mutex<Option<ShelfSnapshotKey>>,
}

#[derive(Clone, PartialEq, Eq)]
struct DevicesSnapshotKey {
    power: PowerState,
    bt_devices: Vec<BluetoothDeviceState>,
    vpn_name: Option<String>,
    swap_status: bool,
    ink: u32,
    dim_notch: u32,
    instrument: bool,
    font_key: String,
}

#[derive(Clone, PartialEq, Eq)]
struct OutputsSnapshotKey {
    outputs: Vec<(String, String)>,
    current_id: Option<String>,
    current_name: Option<String>,
    radio_on: Option<bool>,
    ink: u32,
}

#[derive(Clone, PartialEq, Eq)]
struct ShelfSnapshotKey {
    shelf: Vec<String>,
    ink: u32,
    instrument: bool,
    font_key: String,
}

#[derive(Clone)]
struct SharedDotText(Arc<Mutex<DotTextBlock>>);

impl CustomControl for SharedDotText {
    fn measure(
        &self,
        known: taffy::Size<Option<f32>>,
        _available: taffy::Size<AvailableSpace>,
        text: &mut TextEngine,
    ) -> taffy::Size<f32> {
        let g = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let (w, h) = g.measure_size(text);
        taffy::Size {
            width: known.width.unwrap_or(w),
            height: known.height.unwrap_or(h),
        }
    }

    fn paint(&self, bounds: Rect, list: &mut DisplayList, text: &mut TextEngine) {
        self.0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .paint(bounds, list, text);
    }
}

impl HomeController {
    pub fn build(
        scene: &mut Scene,
        island_content: NodeId,
        look: &Look,
        settings: &AppSettings,
    ) -> Self {
        let pending_events = Arc::new(Mutex::new(Vec::new()));

        // 1. Idle view (`NotchWindow.Views.cs:40-45, 158`)
        let idle_view = scene.add_node(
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
                    left: length(14.0),
                    top: length(0.0),
                    right: length(14.0),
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
        if let Some(n) = scene.nodes.get_mut(idle_view) {
            n.transform.opacity = 0.0;
            n.hit_test_visible = false;
            n.handlers.transparent_to_hit = true;
        }

        let idle_left = scene.add_node(
            idle_view,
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
        let idle_clock_ctrl = Arc::new(Mutex::new(DotTextBlock::new(
            "00:00",
            TextStyle {
                font_family: look.font_key().to_string(),
                font_size: 11.0,
                weight: 600,
                color: look.dim_notch,
                ..TextStyle::default()
            },
            &look.current.id,
        )));
        let idle_clock_node = scene.add_node(
            idle_left,
            Style::default(),
            NodeKind::Custom(Box::new(SharedDotText(Arc::clone(&idle_clock_ctrl)))),
        );

        let idle_weather = scene.add_node(
            idle_left,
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
        let idle_weather_icon = scene.add_node(
            idle_weather,
            Style {
                size: Size {
                    width: length(12.0),
                    height: length(12.0),
                },
                margin: taffy::Rect {
                    left: length(0.0),
                    top: length(0.0),
                    right: length(4.0),
                    bottom: length(0.0),
                },
                ..Default::default()
            },
            NodeKind::Custom(Box::new(WeatherIconControl::new(
                WeatherKind::Clear,
                true,
                12.0,
                look.dim_notch,
            ))),
        );
        let idle_weather_temp = scene.add_node(
            idle_weather,
            Style::default(),
            NodeKind::Text(Box::new(holm_ui::TextNodeData::new(
                "",
                TextStyle {
                    font_family: look.font_key().to_string(),
                    font_size: 11.0,
                    weight: 600,
                    color: look.dim_notch,
                    ..TextStyle::default()
                },
            ))),
        );

        let idle_right = scene.add_node(
            idle_view,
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
        let idle_status_row = scene.add_node(
            idle_right,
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
        let idle_status_icon = scene.add_node(
            idle_status_row,
            Style {
                margin: taffy::Rect {
                    left: length(0.0),
                    top: length(0.0),
                    right: length(4.0),
                    bottom: length(0.0),
                },
                ..Default::default()
            },
            NodeKind::Icon {
                codepoint: '\u{EA8F}',
                size: 10.0,
                color: TIMER_ORANGE,
            },
        );
        let idle_status_text = scene.add_node(
            idle_status_row,
            Style::default(),
            NodeKind::Text(Box::new(holm_ui::TextNodeData::new(
                "",
                TextStyle {
                    font_family: look.font_key().to_string(),
                    font_size: 11.0,
                    weight: 600,
                    color: TIMER_ORANGE,
                    ..TextStyle::default()
                },
            ))),
        );
        let idle_lock_icon = scene.add_node(
            idle_right,
            Style {
                margin: taffy::Rect {
                    left: length(8.0),
                    top: length(0.0),
                    right: length(0.0),
                    bottom: length(0.0),
                },
                display: Display::None,
                ..Default::default()
            },
            NodeKind::Icon {
                codepoint: '\u{E72E}',
                size: 10.0,
                color: look.dim_notch,
            },
        );

        // 2. Focumon closed view (`NotchWindow.Focumon.cs`)
        let focumon_view = scene.add_node(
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
                    left: length(10.0),
                    top: length(0.0),
                    right: length(14.0),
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
        if let Some(n) = scene.nodes.get_mut(focumon_view) {
            n.transform.opacity = 0.0;
            n.hit_test_visible = false;
        }
        let focumon_sprite_box = scene.add_node(
            focumon_view,
            Style {
                size: Size {
                    width: length(20.0),
                    height: length(20.0),
                },
                justify_content: JustifyContent::CENTER,
                align_items: AlignItems::CENTER,
                ..Default::default()
            },
            NodeKind::Container {
                bg: Some(Brush::Solid(Color32(0xFF26_2628))),
                border: None,
                radii: [6.0; 4],
                shadow: None,
            },
        );
        let focumon_sprite_img = scene.add_node(
            focumon_sprite_box,
            Style {
                size: Size {
                    width: length(20.0),
                    height: length(20.0),
                },
                display: Display::None,
                ..Default::default()
            },
            NodeKind::Image(holm_ui::ImageNodeData {
                texture: TextureId(0),
                intrinsic_size: [20.0, 20.0],
                uv: Rect::new(0.0, 0.0, 1.0, 1.0),
                tint: Color32::WHITE,
                filter: TextureFilter::Linear,
                radii: [6.0; 4],
            }),
        );
        let focumon_fallback = scene.add_node(
            focumon_sprite_box,
            Style::default(),
            NodeKind::Container {
                bg: None,
                border: None,
                radii: [0.0; 4],
                shadow: None,
            },
        );
        let focumon_fallback_text = scene.add_node(
            focumon_fallback,
            Style::default(),
            NodeKind::Text(Box::new(holm_ui::TextNodeData::new(
                "F",
                TextStyle {
                    font_family: look.font_key().to_string(),
                    font_size: 11.0,
                    weight: 600,
                    color: look.dim_notch,
                    ..TextStyle::default()
                },
            ))),
        );
        let focumon_closed_candle = add_candle(scene, focumon_view, look, 0.0);
        if let Some(n) = scene.nodes.get(focumon_closed_candle) {
            let mut st = n.style.clone();
            st.margin.left = auto();
            scene.set_style(focumon_closed_candle, st);
        }
        let focumon_timer_text = scene.add_node(
            focumon_view,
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

        // 3. Expanded view (`NotchWindow.Views.cs:90-95`)
        let expanded_view = scene.add_node(
            island_content,
            Style {
                size: Size {
                    width: length(480.0),
                    height: auto(),
                },
                flex_shrink: 0.0,
                align_self: Some(AlignSelf::CENTER),
                margin: taffy::Rect {
                    left: length(0.0),
                    top: length(14.0),
                    right: length(0.0),
                    bottom: length(0.0),
                },
                flex_direction: FlexDirection::Column,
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
        if let Some(n) = scene.nodes.get_mut(expanded_view) {
            n.transform.opacity = 0.0;
            n.transform.origin = [0.5, 0.0];
            n.hit_test_visible = false;
            n.handlers.transparent_to_hit = true;
        }

        let expanded_panel = scene.add_node(
            expanded_view,
            Style {
                flex_direction: FlexDirection::Column,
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
        if let Some(n) = scene.nodes.get_mut(expanded_panel) {
            n.handlers.transparent_to_hit = true;
        }

        // Expanded volume indicator (Row 1 of expanded_view)
        let expanded_volume_view = scene.add_node(
            expanded_view,
            Style {
                size: Size {
                    width: length(218.0),
                    height: length(34.0),
                },
                margin: taffy::Rect {
                    left: length(0.0),
                    top: length(6.0),
                    right: length(0.0),
                    bottom: length(0.0),
                },
                align_self: Some(AlignSelf::CENTER),
                display: Display::Grid,
                grid_template_columns: vec![auto(), fr(1.0), length(40.0)],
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
        scene.set_visible(expanded_volume_view, false);
        if let Some(n) = scene.nodes.get_mut(expanded_volume_view) {
            n.hit_test_visible = false;
        }
        let exp_vol_icon = scene.add_node(
            expanded_volume_view,
            Style::default(),
            NodeKind::Icon {
                codepoint: '\u{E995}',
                size: 15.0,
                color: look.ink,
            },
        );
        let exp_vol_slider = MiniSlider::new(look).with_interactive(false);
        let exp_vol_slider_node = exp_vol_slider.attach_to_scene(
            scene,
            expanded_volume_view,
            Style {
                margin: taffy::Rect {
                    left: length(12.0),
                    top: length(0.0),
                    right: length(12.0),
                    bottom: length(0.0),
                },
                size: Size {
                    width: auto(),
                    height: length(16.0),
                },
                ..Default::default()
            },
        );
        let exp_vol_text = scene.add_node(
            expanded_volume_view,
            Style {
                justify_self: Some(AlignSelf::END),
                ..Default::default()
            },
            NodeKind::Text(Box::new(holm_ui::TextNodeData::new(
                "100%",
                TextStyle {
                    font_family: look.font_key().to_string(),
                    font_size: 12.0,
                    weight: 600,
                    color: look.ink,
                    ..TextStyle::default()
                },
            ))),
        );

        // 6 Home sections inside expanded_panel
        // Section 1: tool_row
        let tool_row = scene.add_node(
            expanded_panel,
            Style {
                flex_direction: FlexDirection::Column,
                size: Size {
                    width: percent(1.0),
                    height: auto(),
                },
                margin: taffy::Rect {
                    left: length(0.0),
                    top: length(0.0),
                    right: length(0.0),
                    bottom: length(12.0),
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
        let tool_row_top = scene.add_node(
            tool_row,
            Style {
                position: Position::Relative,
                display: Display::Grid,
                grid_template_columns: vec![auto(), fr(1.0), auto()],
                align_items: AlignItems::CENTER,
                size: Size {
                    width: percent(1.0),
                    height: auto(),
                },
                min_size: Size {
                    width: auto(),
                    height: length(32.0),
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
        let media_clock_header = scene.add_node(
            tool_row_top,
            Style {
                grid_column: taffy::Line {
                    start: line(1),
                    end: auto(),
                },
                grid_row: taffy::Line {
                    start: line(1),
                    end: auto(),
                },
                flex_direction: FlexDirection::Column,
                size: Size {
                    width: length(110.0),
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
        {
            let pe = Arc::clone(&pending_events);
            if let Some(n) = scene.nodes.get_mut(media_clock_header) {
                n.cursor = holm_ui::CursorKind::Pointer;
                n.handlers.on_click = Some(Arc::new(move |_, _| {
                    pe.lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .push(HomeEvent::ToggleBigClock(true));
                }));
            }
        }
        let media_clock_time = scene.add_node(
            media_clock_header,
            Style::default(),
            NodeKind::Text(Box::new(holm_ui::TextNodeData::new(
                "00:00",
                TextStyle {
                    font_family: look.font_key().to_string(),
                    font_size: 15.0,
                    weight: 600,
                    color: look.ink,
                    ..TextStyle::default()
                },
            ))),
        );
        let media_clock_date = scene.add_node(
            media_clock_header,
            Style::default(),
            NodeKind::Text(Box::new(holm_ui::TextNodeData::new(
                "",
                TextStyle {
                    font_family: look.font_key().to_string(),
                    font_size: 10.0,
                    color: look.dim_notch,
                    ..TextStyle::default()
                },
            ))),
        );
        let tool_bar_host = scene.add_node(
            tool_row_top,
            Style {
                grid_column: taffy::Line {
                    start: line(2),
                    end: auto(),
                },
                grid_row: taffy::Line {
                    start: line(1),
                    end: auto(),
                },
                justify_self: Some(if look.instrument {
                    AlignSelf::END
                } else {
                    AlignSelf::CENTER
                }),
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
        let tool_row_right = scene.add_node(
            tool_row_top,
            Style {
                grid_column: taffy::Line {
                    start: line(3),
                    end: auto(),
                },
                grid_row: taffy::Line {
                    start: line(1),
                    end: auto(),
                },
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::CENTER,
                justify_self: Some(AlignSelf::END),
                ..Default::default()
            },
            NodeKind::Container {
                bg: None,
                border: None,
                radii: [0.0; 4],
                shadow: None,
            },
        );
        // The weather beside the moon while music plays (`BuildToolRowRight`, `RefreshMediaWeather`).
        let media_weather = scene.add_node(
            tool_row_right,
            Style {
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::CENTER,
                min_size: Size {
                    width: auto(),
                    height: length(30.0),
                },
                margin: taffy::Rect {
                    left: length(8.0),
                    top: length(0.0),
                    right: length(8.0),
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
        {
            let pe = Arc::clone(&pending_events);
            if let Some(n) = scene.nodes.get_mut(media_weather) {
                n.cursor = holm_ui::CursorKind::Pointer;
                n.handlers.on_click = Some(Arc::new(move |_, _| {
                    pe.lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .push(HomeEvent::ChooseWeatherPlace);
                }));
            }
        }
        let media_weather_icon = scene.add_node(
            media_weather,
            Style {
                size: Size {
                    width: length(16.0),
                    height: length(16.0),
                },
                ..Default::default()
            },
            NodeKind::Custom(Box::new(WeatherIconControl::new(
                WeatherKind::Clear,
                true,
                16.0,
                look.ink,
            ))),
        );
        let media_weather_temp = scene.add_node(
            media_weather,
            Style {
                margin: taffy::Rect {
                    left: length(5.0),
                    top: length(0.0),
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
                    weight: 600,
                    color: look.ink,
                    ..TextStyle::default()
                },
            ))),
        );
        for child in [media_weather_icon, media_weather_temp] {
            if let Some(n) = scene.nodes.get_mut(child) {
                n.handlers.transparent_to_hit = true;
            }
        }
        // The Focumon chip beside the moon: the monster, the time; a click opens Focumon
        // (`BuildFocumon`).
        let focumon_chip = scene.add_node(
            tool_row_right,
            Style {
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::CENTER,
                min_size: Size {
                    width: auto(),
                    height: length(30.0),
                },
                padding: taffy::Rect {
                    left: length(5.0),
                    top: length(0.0),
                    right: length(10.0),
                    bottom: length(0.0),
                },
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
                radii: [15.0; 4],
                shadow: None,
            },
        );
        {
            let pe = Arc::clone(&pending_events);
            if let Some(n) = scene.nodes.get_mut(focumon_chip) {
                n.cursor = holm_ui::CursorKind::Pointer;
                n.handlers.on_click = Some(Arc::new(move |_, _| {
                    pe.lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .push(HomeEvent::OpenFocumon);
                }));
            }
        }
        let focumon_chip_sprite = scene.add_node(
            focumon_chip,
            Style {
                size: Size {
                    width: length(22.0),
                    height: length(22.0),
                },
                justify_content: JustifyContent::CENTER,
                align_items: AlignItems::CENTER,
                flex_shrink: 0.0,
                ..Default::default()
            },
            NodeKind::Container {
                bg: Some(Brush::Solid(look.art_fallback)),
                border: None,
                radii: [7.0; 4],
                shadow: None,
            },
        );
        let focumon_chip_img = scene.add_node(
            focumon_chip_sprite,
            Style {
                size: Size {
                    width: length(22.0),
                    height: length(22.0),
                },
                display: Display::None,
                ..Default::default()
            },
            NodeKind::Image(holm_ui::ImageNodeData {
                texture: TextureId(0),
                intrinsic_size: [22.0, 22.0],
                uv: Rect::new(0.0, 0.0, 1.0, 1.0),
                tint: Color32::WHITE,
                filter: TextureFilter::Nearest,
                radii: [7.0; 4],
            }),
        );
        let focumon_chip_initial = scene.add_node(
            focumon_chip_sprite,
            Style::default(),
            NodeKind::Text(Box::new(holm_ui::TextNodeData::new(
                "",
                TextStyle {
                    font_family: look.font_key().to_string(),
                    font_size: 11.0,
                    weight: 600,
                    color: look.dim_notch,
                    ..TextStyle::default()
                },
            ))),
        );
        let focumon_chip_candle = add_candle(scene, focumon_chip, look, 0.0);
        if let Some(n) = scene.nodes.get(focumon_chip_candle) {
            let mut st = n.style.clone();
            st.margin.left = length(7.0);
            scene.set_style(focumon_chip_candle, st);
        }
        let focumon_chip_time = scene.add_node(
            focumon_chip,
            Style {
                margin: taffy::Rect {
                    left: length(7.0),
                    top: length(0.0),
                    right: length(0.0),
                    bottom: length(0.0),
                },
                ..Default::default()
            },
            NodeKind::Text(Box::new(holm_ui::TextNodeData::new(
                "",
                TextStyle {
                    font_family: look.font_key().to_string(),
                    font_size: 12.0,
                    weight: 600,
                    color: look.ink,
                    ..TextStyle::default()
                },
            ))),
        );
        for child in [focumon_chip_sprite, focumon_chip_img, focumon_chip_initial, focumon_chip_time] {
            if let Some(n) = scene.nodes.get_mut(child) {
                n.handlers.transparent_to_hit = true;
            }
        }
        let tool_row_instrument_slot = scene.add_node(
            tool_row,
            Style {
                flex_direction: FlexDirection::Row,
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

        // Tool page host (inserted right before main_section by arrange_home)
        let tool_page_host = scene.add_node(
            expanded_panel,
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

        // Section 2: main_section (`_mediaPanel` + `_clockPanel`)
        let main_section = scene.add_node(
            expanded_panel,
            Style {
                flex_direction: FlexDirection::Column,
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
        let clock_panel = scene.add_node(
            main_section,
            Style {
                flex_direction: FlexDirection::Column,
                size: Size {
                    width: percent(1.0),
                    height: auto(),
                },
                margin: taffy::Rect {
                    left: length(2.0),
                    top: length(0.0),
                    right: length(2.0),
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
        let clock_header = scene.add_node(
            clock_panel,
            Style {
                display: Display::Grid,
                grid_template_columns: vec![fr(1.0), auto()],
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
        let clock_stack = scene.add_node(
            clock_header,
            Style {
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::FLEX_START,
                ..Default::default()
            },
            NodeKind::Container {
                bg: None,
                border: None,
                radii: [0.0; 4],
                shadow: None,
            },
        );
        {
            let pe = Arc::clone(&pending_events);
            if let Some(n) = scene.nodes.get_mut(clock_stack) {
                n.cursor = holm_ui::CursorKind::Pointer;
                n.handlers.on_click = Some(Arc::new(move |_, _| {
                    pe.lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .push(HomeEvent::ToggleBigClock(true));
                }));
            }
        }
        let greeting_node = scene.add_node(
            clock_stack,
            Style {
                margin: taffy::Rect {
                    left: length(1.0),
                    top: length(0.0),
                    right: length(0.0),
                    bottom: length(2.0),
                },
                display: if look.instrument {
                    Display::None
                } else {
                    Display::Flex
                },
                ..Default::default()
            },
            NodeKind::Text(Box::new(holm_ui::TextNodeData::new(
                "Hello",
                TextStyle {
                    font_family: look.font_key().to_string(),
                    font_size: 12.0,
                    weight: 600,
                    color: look.dim_notch,
                    ..TextStyle::default()
                },
            ))),
        );
        let clock_big_ctrl = Arc::new(Mutex::new(DotTextBlock::new(
            "00:00",
            TextStyle {
                font_family: look.font_key().to_string(),
                font_size: 40.0,
                weight: 300,
                color: look.ink,
                ..TextStyle::default()
            },
            &look.current.id,
        )));
        let clock_big_node = scene.add_node(
            clock_stack,
            Style {
                margin: taffy::Rect {
                    left: length(0.0),
                    top: length(-4.0),
                    right: length(0.0),
                    bottom: length(0.0),
                },
                ..Default::default()
            },
            NodeKind::Custom(Box::new(SharedDotText(Arc::clone(&clock_big_ctrl)))),
        );
        let date_text = scene.add_node(
            clock_stack,
            Style {
                margin: taffy::Rect {
                    left: length(1.0),
                    top: length(0.0),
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
                    ..TextStyle::default()
                },
            ))),
        );
        let winter_countdown_node = scene.add_node(
            clock_stack,
            Style {
                margin: taffy::Rect {
                    left: length(1.0),
                    top: length(4.0),
                    right: length(0.0),
                    bottom: length(0.0),
                },
                display: Display::None,
                ..Default::default()
            },
            NodeKind::Text(Box::new(holm_ui::TextNodeData::new(
                "",
                TextStyle {
                    font_family: "mono".to_string(),
                    font_size: 11.0,
                    weight: 600,
                    color: look.ink,
                    ..TextStyle::default()
                },
            ))),
        );
        // Tiny lit houses below the clock (`WinterVillage`, `NotchWindow.Winter.cs`).
        let winter_village_node = scene.add_node(
            clock_stack,
            Style {
                margin: taffy::Rect {
                    left: length(1.0),
                    top: length(4.0),
                    right: length(0.0),
                    bottom: length(0.0),
                },
                size: Size {
                    width: length(WinterVillage::WIDTH),
                    height: length(WinterVillage::HEIGHT),
                },
                display: Display::None,
                ..Default::default()
            },
            NodeKind::Custom(Box::new(WinterVillage::new(look))),
        );
        if let Some(n) = scene.nodes.get_mut(winter_village_node) {
            n.hit_test_visible = false;
        }

        // Weather right of clock_header
        let weather_right = scene.add_node(
            clock_header,
            Style {
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::FLEX_END,
                flex_shrink: 0.0,
                ..Default::default()
            },
            NodeKind::Container {
                bg: None,
                border: None,
                radii: [0.0; 4],
                shadow: None,
            },
        );
        let weather_box = scene.add_node(
            weather_right,
            Style {
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::FLEX_END,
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
        let weather_top = scene.add_node(
            weather_box,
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
        let weather_icon_node = scene.add_node(
            weather_top,
            Style {
                size: Size {
                    width: length(22.0),
                    height: length(22.0),
                },
                margin: taffy::Rect {
                    left: length(0.0),
                    top: length(0.0),
                    right: length(6.0),
                    bottom: length(0.0),
                },
                ..Default::default()
            },
            NodeKind::Custom(Box::new(WeatherIconControl::new(
                WeatherKind::Clear,
                true,
                22.0,
                look.ink,
            ))),
        );
        let weather_temp = scene.add_node(
            weather_top,
            Style::default(),
            NodeKind::Text(Box::new(holm_ui::TextNodeData::new(
                "",
                TextStyle {
                    font_family: look.font_key().to_string(),
                    font_size: 22.0,
                    weight: 300,
                    color: look.ink,
                    ..TextStyle::default()
                },
            ))),
        );
        let weather_desc = scene.add_node(
            weather_box,
            Style::default(),
            NodeKind::Text(Box::new(holm_ui::TextNodeData::new(
                "",
                TextStyle {
                    font_family: look.font_key().to_string(),
                    font_size: 11.0,
                    color: look.dim_notch,
                    ..TextStyle::default()
                },
            ))),
        );
        let weather_place = scene.add_node(
            weather_box,
            Style::default(),
            NodeKind::Text(Box::new(holm_ui::TextNodeData::new(
                "",
                TextStyle {
                    font_family: look.font_key().to_string(),
                    font_size: 10.5,
                    color: look.faint_notch,
                    ..TextStyle::default()
                },
            ))),
        );

        let weather_add_ctrl = NotchButton::pill(look, "+ Weather", None);
        {
            let pe = Arc::clone(&pending_events);
            weather_add_ctrl.set_on_click(Some(Arc::new(move || {
                pe.lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push(HomeEvent::ChooseWeatherPlace);
            })));
        }
        {
            let pe = Arc::clone(&pending_events);
            if let Some(n) = scene.nodes.get_mut(weather_box) {
                n.cursor = holm_ui::CursorKind::Pointer;
                n.handlers.on_click = Some(Arc::new(move |_, _| {
                    pe.lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .push(HomeEvent::ChooseWeatherPlace);
                }));
            }
        }
        let weather_add_btn = scene.add_node(
            weather_right,
            Style {
                display: Display::None,
                flex_shrink: 0.0,
                ..Default::default()
            },
            NodeKind::Custom(Box::new(FittedPill(weather_add_ctrl.clone()))),
        );
        wire_notch_button(scene, weather_add_btn, &weather_add_ctrl);

        let weather_setup = scene.add_node(
            clock_panel,
            Style {
                flex_direction: FlexDirection::Column,
                size: Size {
                    width: percent(1.0),
                    height: auto(),
                },
                margin: taffy::Rect {
                    left: length(0.0),
                    top: length(10.0),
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
        scene.set_visible(weather_setup, false);
        let weather_input_box = scene.add_node(
            weather_setup,
            Style {
                size: Size {
                    width: percent(1.0),
                    height: length(30.0),
                },
                padding: taffy::Rect {
                    left: length(10.0),
                    top: length(5.0),
                    right: length(10.0),
                    bottom: length(5.0),
                },
                ..Default::default()
            },
            NodeKind::Container {
                bg: Some(Brush::Solid(look.ink_a(0x16))),
                border: Some(holm_ui::BorderStyle {
                    brush: Brush::Solid(look.ink_a(0x28)),
                    width: 1.0,
                }),
                radii: [8.0; 4],
                shadow: None,
            },
        );
        let weather_input = scene.add_node(
            weather_input_box,
            Style {
                size: Size {
                    width: percent(1.0),
                    height: length(20.0),
                },
                ..Default::default()
            },
            NodeKind::TextInput(holm_ui::TextInputState {
                placeholder: "Your city, for the weather".to_string(),
                multiline: false,
                submit_on_enter: true,
                max_length: Some(80),
                style: TextStyle {
                    font_family: look.font_key().to_string(),
                    font_size: 12.5,
                    color: look.ink,
                    ..TextStyle::default()
                },
                caret_color: Some(look.accent),
                ..Default::default()
            }),
        );
        {
            let pe_focus = Arc::clone(&pending_events);
            let pe_change = Arc::clone(&pending_events);
            let pe_sub = Arc::clone(&pending_events);
            if let Some(n) = scene.nodes.get_mut(weather_input) {
                n.handlers.on_pointer_down = Some(Arc::new(move |_, _| {
                    pe_focus
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .push(HomeEvent::FocusWeatherInput(weather_input));
                }));
                n.handlers.on_change = Some(Arc::new(move |_, txt| {
                    pe_change
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .push(HomeEvent::WeatherInputChanged(txt.to_string()));
                }));
                n.handlers.on_submit = Some(Arc::new(move |_, txt| {
                    pe_sub
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .push(HomeEvent::SubmitWeatherPlace(txt.to_string()));
                }));
            }
        }
        let weather_suggest = WeatherSuggestController::build(scene, weather_setup, look);
        let weather_hint = scene.add_node(
            weather_setup,
            Style {
                margin: taffy::Rect {
                    left: length(2.0),
                    top: length(5.0),
                    right: length(0.0),
                    bottom: length(0.0),
                },
                ..Default::default()
            },
            NodeKind::Text(Box::new(holm_ui::TextNodeData::new(
                "Type a city and press Enter",
                TextStyle {
                    font_family: look.font_key().to_string(),
                    font_size: 11.0,
                    color: look.faint_notch,
                    ..TextStyle::default()
                },
            ))),
        );

        // Section 3: today_section (`NotchWindow.Today.cs`)
        let today_section = scene.add_node(
            expanded_panel,
            Style {
                flex_direction: FlexDirection::Column,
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
        let today_cards = scene.add_node(
            today_section,
            Style {
                display: Display::Grid,
                grid_template_columns: vec![fr(1.0), length(8.0), fr(1.0)],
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

        let build_today_card = |scene: &mut Scene,
                                icon_char: char,
                                icon_color: Color32,
                                tool: ActiveTool|
         -> (NotchButton, NodeId, NodeId, NodeId) {
            let btn = NotchButton::row(look, NotchButtonContent::None);
            let pe = Arc::clone(&pending_events);
            btn.set_on_click(Some(Arc::new(move || {
                pe.lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push(HomeEvent::OpenTool(tool));
            })));
            let card = scene.add_node(
                today_cards,
                Style {
                    flex_direction: FlexDirection::Row,
                    align_items: AlignItems::CENTER,
                    padding: taffy::Rect {
                        left: length(10.0),
                        top: length(8.0),
                        right: length(10.0),
                        bottom: length(8.0),
                    },
                    min_size: Size {
                        width: length(0.0),
                        height: length(44.0),
                    },
                    ..Default::default()
                },
                NodeKind::Custom(Box::new(btn.clone())),
            );
            wire_notch_button(scene, card, &btn);

            let ic = scene.add_node(
                card,
                Style {
                    margin: taffy::Rect {
                        left: length(0.0),
                        top: length(0.0),
                        right: length(9.0),
                        bottom: length(0.0),
                    },
                    flex_shrink: 0.0,
                    ..Default::default()
                },
                NodeKind::Icon {
                    codepoint: icon_char,
                    size: 13.0,
                    color: look.pick(look.dim_notch, icon_color),
                },
            );
            if let Some(n) = scene.nodes.get_mut(ic) {
                n.handlers.transparent_to_hit = true;
            }
            let col = scene.add_node(
                card,
                Style {
                    flex_direction: FlexDirection::Column,
                    flex_grow: 1.0,
                    flex_shrink: 1.0,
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
            if let Some(n) = scene.nodes.get_mut(col) {
                n.handlers.transparent_to_hit = true;
            }
            let title = scene.add_node(
                col,
                Style::default(),
                NodeKind::Text(Box::new(holm_ui::TextNodeData::new(
                    "",
                    TextStyle {
                        font_family: look.font_key().to_string(),
                        font_size: 12.0,
                        weight: 600,
                        color: look.ink,
                        trimming: TextTrimming::CharacterEllipsis,
                        ..TextStyle::default()
                    },
                ))),
            );
            let sub = scene.add_node(
                col,
                Style::default(),
                NodeKind::Text(Box::new(holm_ui::TextNodeData::new(
                    "",
                    TextStyle {
                        font_family: look.font_key().to_string(),
                        font_size: 11.0,
                        color: look.dim_notch,
                        trimming: TextTrimming::CharacterEllipsis,
                        ..TextStyle::default()
                    },
                ))),
            );
            (btn, card, title, sub)
        };

        let (today_reminder_btn, today_reminder_node, today_reminder_title, today_reminder_sub) =
            build_today_card(scene, '\u{EA8F}', TIMER_ORANGE, ActiveTool::Reminders);
        let _today_gap = scene.add_node(
            today_cards,
            Style::default(),
            NodeKind::Container {
                bg: None,
                border: None,
                radii: [0.0; 4],
                shadow: None,
            },
        );
        let (today_note_btn, today_note_node, today_note_title, today_note_sub) =
            build_today_card(scene, '\u{E70B}', NOTE_YELLOW, ActiveTool::Notes);

        // Section 4: live_section
        let live_section = scene.add_node(
            expanded_panel,
            Style {
                flex_direction: FlexDirection::Column,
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

        // Section 5: shelf_section
        let shelf_section = scene.add_node(
            expanded_panel,
            Style {
                flex_direction: FlexDirection::Column,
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
        // "Shelf · N items" and the button that clears it (`BuildShelf`).
        let shelf_header = scene.add_node(
            shelf_section,
            Style {
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::CENTER,
                justify_content: JustifyContent::SPACE_BETWEEN,
                margin: taffy::Rect {
                    left: length(2.0),
                    top: length(12.0),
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
        let shelf_title = scene.add_node(
            shelf_header,
            Style::default(),
            NodeKind::Text(Box::new(holm_ui::TextNodeData::new(
                "",
                TextStyle {
                    font_family: look.font_key().to_string(),
                    font_size: 11.0,
                    color: look.dim_notch,
                    ..TextStyle::default()
                },
            ))),
        );
        let shelf_clear = NotchButton::default_round(look, NotchButtonContent::Icon('\u{E711}', 10.0));
        {
            let pe = Arc::clone(&pending_events);
            shelf_clear.set_on_click(Some(Arc::new(move || {
                pe.lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push(HomeEvent::ShelfClear);
            })));
        }
        let shelf_clear_node = scene.add_node(
            shelf_header,
            Style {
                size: Size {
                    width: length(24.0),
                    height: length(24.0),
                },
                flex_shrink: 0.0,
                ..Default::default()
            },
            NodeKind::Custom(Box::new(shelf_clear.clone())),
        );
        wire_notch_button(scene, shelf_clear_node, &shelf_clear);
        scene.set_tooltip(
            shelf_clear_node,
            Some(&crate::l10n::L10n::t("Clear the shelf (the files stay where they are)")),
        );
        let shelf_row = scene.add_node(
            shelf_section,
            Style {
                flex_direction: FlexDirection::Row,
                flex_wrap: FlexWrap::Wrap,
                gap: Size {
                    width: length(6.0),
                    height: length(6.0),
                },
                margin: taffy::Rect {
                    left: length(0.0),
                    top: length(6.0),
                    right: length(0.0),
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

        // Section 6: status_section (`NotchWindow.Views.cs:265-280`)
        let status_section = scene.add_node(
            expanded_panel,
            Style {
                flex_direction: FlexDirection::Column,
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
        let hairline = look.ink_a(0x1A);
        let status_line_above = scene.add_node(
            status_section,
            Style {
                size: Size {
                    width: percent(1.0),
                    height: length(1.0),
                },
                margin: taffy::Rect {
                    left: length(0.0),
                    top: length(12.0),
                    right: length(0.0),
                    bottom: length(8.0),
                },
                ..Default::default()
            },
            NodeKind::Container {
                bg: Some(Brush::Solid(hairline)),
                border: None,
                radii: [0.0; 4],
                shadow: None,
            },
        );
        let status_row = scene.add_node(
            status_section,
            Style {
                display: Display::Grid,
                grid_template_columns: vec![fr(1.0), auto()],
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
        let devices_panel = scene.add_node(
            status_row,
            Style {
                flex_direction: FlexDirection::Row,
                flex_wrap: FlexWrap::Wrap,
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
        let sound_panel = scene.add_node(
            status_row,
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
        let vol_mute_btn = NotchButton::default_round(look, NotchButtonContent::None);
        {
            let pe = Arc::clone(&pending_events);
            vol_mute_btn.set_on_click(Some(Arc::new(move || {
                pe.lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push(HomeEvent::ToggleAudioMute);
            })));
        }
        let vol_mute_btn_node = scene.add_node(
            sound_panel,
            Style {
                size: Size {
                    width: length(30.0),
                    height: length(30.0),
                },
                justify_content: JustifyContent::CENTER,
                align_items: AlignItems::CENTER,
                flex_shrink: 0.0,
                ..Default::default()
            },
            NodeKind::Custom(Box::new(vol_mute_btn.clone())),
        );
        wire_notch_button(scene, vol_mute_btn_node, &vol_mute_btn);
        let vol_icon = scene.add_node(
            vol_mute_btn_node,
            Style::default(),
            NodeKind::Icon {
                codepoint: '\u{E995}',
                size: 14.0,
                color: look.dim_notch,
            },
        );
        if let Some(n) = scene.nodes.get_mut(vol_icon) {
            n.handlers.transparent_to_hit = true;
        }
        let vol_slider = MiniSlider::new(look);
        {
            let pe = Arc::clone(&pending_events);
            vol_slider.set_on_changing(Some(Arc::new(move |v| {
                pe.lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push(HomeEvent::SetVolume(v as f32));
            })));
        }
        let vol_slider_node = vol_slider.attach_to_scene(
            scene,
            sound_panel,
            Style {
                size: Size {
                    width: length(84.0),
                    height: length(16.0),
                },
                margin: taffy::Rect {
                    left: length(2.0),
                    top: length(0.0),
                    right: length(0.0),
                    bottom: length(0.0),
                },
                flex_shrink: 0.0,
                ..Default::default()
            },
        );
        let output_buttons_panel = scene.add_node(
            sound_panel,
            Style {
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::CENTER,
                margin: taffy::Rect {
                    left: length(6.0),
                    top: length(0.0),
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
        let status_line_below = scene.add_node(
            status_section,
            Style {
                size: Size {
                    width: percent(1.0),
                    height: length(1.0),
                },
                margin: taffy::Rect {
                    left: length(0.0),
                    top: length(8.0),
                    right: length(0.0),
                    bottom: length(12.0),
                },
                display: Display::None,
                ..Default::default()
            },
            NodeKind::Container {
                bg: Some(Brush::Solid(hairline)),
                border: None,
                radii: [0.0; 4],
                shadow: None,
            },
        );

        // BigClock full view (`NotchWindow.ClockView.cs`)
        let clock_full_view = scene.add_node(
            expanded_view,
            Style {
                flex_direction: FlexDirection::Column,
                size: Size {
                    width: percent(1.0),
                    height: auto(),
                },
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
        let clock_top_bar = scene.add_node(
            clock_full_view,
            Style {
                flex_direction: FlexDirection::Row,
                justify_content: JustifyContent::SPACE_BETWEEN,
                align_items: AlignItems::CENTER,
                size: Size {
                    width: percent(1.0),
                    height: auto(),
                },
                margin: taffy::Rect {
                    left: length(0.0),
                    top: length(0.0),
                    right: length(0.0),
                    bottom: length(6.0),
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
        let clock_back_btn =
            NotchButton::default_round(look, NotchButtonContent::Icon('\u{E72B}', 14.0));
        {
            let pe = Arc::clone(&pending_events);
            clock_back_btn.set_on_click(Some(Arc::new(move || {
                pe.lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push(HomeEvent::ToggleBigClock(false));
            })));
        }
        let clock_back_node = scene.add_node(
            clock_top_bar,
            Style {
                size: Size {
                    width: length(30.0),
                    height: length(30.0),
                },
                ..Default::default()
            },
            NodeKind::Custom(Box::new(clock_back_btn.clone())),
        );
        wire_notch_button(scene, clock_back_node, &clock_back_btn);

        let clock_top_right = scene.add_node(
            clock_top_bar,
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
        let clock_cust_btn =
            NotchButton::default_round(look, NotchButtonContent::Icon('\u{E713}', 14.0));
        let clock_cust_node = scene.add_node(
            clock_top_right,
            Style {
                size: Size {
                    width: length(30.0),
                    height: length(30.0),
                },
                margin: taffy::Rect {
                    left: length(0.0),
                    top: length(0.0),
                    right: length(4.0),
                    bottom: length(0.0),
                },
                ..Default::default()
            },
            NodeKind::Custom(Box::new(clock_cust_btn.clone())),
        );
        wire_notch_button(scene, clock_cust_node, &clock_cust_btn);

        let clock_pin_btn =
            NotchButton::default_round(look, NotchButtonContent::Icon('\u{E718}', 14.0));
        let clock_pin_node = scene.add_node(
            clock_top_right,
            Style {
                size: Size {
                    width: length(30.0),
                    height: length(30.0),
                },
                ..Default::default()
            },
            NodeKind::Custom(Box::new(clock_pin_btn.clone())),
        );
        wire_notch_button(scene, clock_pin_node, &clock_pin_btn);

        // Digits row
        let digits_row = scene.add_node(
            clock_full_view,
            Style {
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::BASELINE,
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
        let clock_full_time_ctrl = Arc::new(Mutex::new(DotTextBlock::new(
            "00:00",
            TextStyle {
                font_family: look.font_key().to_string(),
                font_size: 86.0,
                weight: 300,
                color: look.ink,
                ..TextStyle::default()
            },
            &look.current.id,
        )));
        let clock_full_time_node = scene.add_node(
            digits_row,
            Style::default(),
            NodeKind::Custom(Box::new(SharedDotText(Arc::clone(&clock_full_time_ctrl)))),
        );
        let clock_full_seconds = scene.add_node(
            digits_row,
            Style {
                margin: taffy::Rect {
                    left: length(4.0),
                    top: length(0.0),
                    right: length(0.0),
                    bottom: length(0.0),
                },
                ..Default::default()
            },
            NodeKind::Text(Box::new(holm_ui::TextNodeData::new(
                ":00",
                TextStyle {
                    font_family: look.font_key().to_string(),
                    font_size: 28.0,
                    weight: 300,
                    color: look.ink,
                    ..TextStyle::default()
                },
            ))),
        );
        if let Some(n) = scene.nodes.get_mut(clock_full_seconds) {
            n.transform.opacity = 0.72;
        }
        let clock_full_date = scene.add_node(
            clock_full_view,
            Style {
                margin: taffy::Rect {
                    left: length(0.0),
                    top: length(2.0),
                    right: length(0.0),
                    bottom: length(8.0),
                },
                ..Default::default()
            },
            NodeKind::Text(Box::new(holm_ui::TextNodeData::new(
                "",
                TextStyle {
                    font_family: look.font_key().to_string(),
                    font_size: 14.0,
                    color: look.dim_notch,
                    ..TextStyle::default()
                },
            ))),
        );

        // Winter under the date, centred (`_largeWinterCountdown`, `_largeWinterVillage`).
        let big_winter_countdown = scene.add_node(
            clock_full_view,
            Style {
                align_self: Some(AlignSelf::CENTER),
                margin: taffy::Rect {
                    left: length(0.0),
                    top: length(0.0),
                    right: length(0.0),
                    bottom: length(4.0),
                },
                display: Display::None,
                ..Default::default()
            },
            NodeKind::Text(Box::new(holm_ui::TextNodeData::new(
                "",
                TextStyle {
                    font_family: "mono".to_string(),
                    font_size: 11.0,
                    weight: 600,
                    color: look.ink,
                    ..TextStyle::default()
                },
            ))),
        );
        let big_winter_village = scene.add_node(
            clock_full_view,
            Style {
                align_self: Some(AlignSelf::CENTER),
                size: Size {
                    width: length(WinterVillage::WIDTH),
                    height: length(WinterVillage::HEIGHT),
                },
                margin: taffy::Rect {
                    left: length(0.0),
                    top: length(0.0),
                    right: length(0.0),
                    bottom: length(4.0),
                },
                flex_shrink: 0.0,
                display: Display::None,
                ..Default::default()
            },
            NodeKind::Custom(Box::new(WinterVillage::new(look))),
        );
        if let Some(n) = scene.nodes.get_mut(big_winter_village) {
            n.hit_test_visible = false;
        }

        let clock_cust_panel = scene.add_node(
            clock_full_view,
            Style {
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::CENTER,
                justify_content: JustifyContent::CENTER,
                flex_wrap: FlexWrap::Wrap,
                gap: Size {
                    width: length(6.0),
                    height: length(6.0),
                },
                margin: taffy::Rect {
                    left: length(0.0),
                    top: length(4.0),
                    right: length(0.0),
                    bottom: length(8.0),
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
        let clock_toggle_secs_btn = NotchButton::pill(look, "Seconds", None);
        let clock_toggle_date_btn = NotchButton::pill(look, "Date", None);
        let clock_toggle_media_btn = NotchButton::pill(look, "Media", None);
        let clock_style_btn = NotchButton::pill(
            look,
            BigClock::style_label(Some(&settings.clock_style)),
            None,
        );
        for b in [
            &clock_toggle_secs_btn,
            &clock_toggle_date_btn,
            &clock_toggle_media_btn,
            &clock_style_btn,
        ] {
            let nid = scene.add_node(
                clock_cust_panel,
                Style::default(),
                NodeKind::Custom(Box::new(b.clone())),
            );
            wire_notch_button(scene, nid, b);
        }
        let mut clock_color_nodes = Vec::new();
        for &ck in BigClock::COLOR_KEYS {
            let swatch_color = clock_color_value(ck, look, None, None);
            let sw = scene.add_node(
                clock_cust_panel,
                Style {
                    size: Size {
                        width: length(18.0),
                        height: length(18.0),
                    },
                    ..Default::default()
                },
                NodeKind::Container {
                    bg: Some(Brush::Solid(swatch_color)),
                    border: None,
                    radii: [9.0; 4],
                    shadow: None,
                },
            );
            clock_color_nodes.push((ck.to_string(), sw));
        }

        // Compact media bar inside BigClock
        let clock_media_bar = scene.add_node(
            clock_full_view,
            Style {
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::CENTER,
                size: Size {
                    width: percent(1.0),
                    height: auto(),
                },
                padding: taffy::Rect {
                    left: length(10.0),
                    top: length(6.0),
                    right: length(10.0),
                    bottom: length(6.0),
                },
                display: Display::None,
                ..Default::default()
            },
            NodeKind::Container {
                bg: Some(Brush::Solid(look.ink_a(0x14))),
                border: None,
                radii: [12.0; 4],
                shadow: None,
            },
        );
        let clock_media_art = scene.add_node(
            clock_media_bar,
            Style {
                size: Size {
                    width: length(38.0),
                    height: length(38.0),
                },
                margin: taffy::Rect {
                    left: length(0.0),
                    top: length(0.0),
                    right: length(10.0),
                    bottom: length(0.0),
                },
                flex_shrink: 0.0,
                ..Default::default()
            },
            NodeKind::Image(holm_ui::ImageNodeData {
                texture: TextureId(0),
                intrinsic_size: [38.0, 38.0],
                uv: Rect::new(0.0, 0.0, 1.0, 1.0),
                tint: Color32::WHITE,
                filter: TextureFilter::Linear,
                radii: [6.0; 4],
            }),
        );
        let cm_texts = scene.add_node(
            clock_media_bar,
            Style {
                flex_direction: FlexDirection::Column,
                flex_grow: 1.0,
                flex_shrink: 1.0,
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
        let clock_media_title = scene.add_node(
            cm_texts,
            Style::default(),
            NodeKind::Text(Box::new(holm_ui::TextNodeData::new(
                "",
                TextStyle {
                    font_family: look.font_key().to_string(),
                    font_size: 12.0,
                    weight: 600,
                    color: look.ink,
                    trimming: TextTrimming::CharacterEllipsis,
                    ..TextStyle::default()
                },
            ))),
        );
        let clock_media_artist = scene.add_node(
            cm_texts,
            Style::default(),
            NodeKind::Text(Box::new(holm_ui::TextNodeData::new(
                "",
                TextStyle {
                    font_family: look.font_key().to_string(),
                    font_size: 11.0,
                    color: look.dim_notch,
                    trimming: TextTrimming::CharacterEllipsis,
                    ..TextStyle::default()
                },
            ))),
        );
        let mut clock_media_btns = Vec::new();
        let mut clock_play_vec = None;
        for (svg, ev) in [
            (CLOCK_PREV_SVG, HomeEvent::BigClockMediaPrev),
            (CLOCK_PLAY_SVG, HomeEvent::BigClockMediaPlayPause),
            (CLOCK_NEXT_SVG, HomeEvent::BigClockMediaNext),
        ] {
            let b = NotchButton::default_round(look, NotchButtonContent::None);
            clock_media_btns.push(b.clone());
            let pe = Arc::clone(&pending_events);
            b.set_on_click(Some(Arc::new(move || {
                pe.lock().unwrap_or_else(|e| e.into_inner()).push(ev.clone());
            })));
            let nid = scene.add_node(
                clock_media_bar,
                Style {
                    size: Size {
                        width: length(28.0),
                        height: length(28.0),
                    },
                    justify_content: JustifyContent::CENTER,
                    align_items: AlignItems::CENTER,
                    flex_shrink: 0.0,
                    ..Default::default()
                },
                NodeKind::Custom(Box::new(b.clone())),
            );
            wire_notch_button(scene, nid, &b);
            let vec_id = scene.add_node(
                nid,
                Style {
                    size: Size {
                        width: length(13.0),
                        height: length(13.0),
                    },
                    ..Default::default()
                },
                NodeKind::Vector(Box::new(VectorNodeData {
                    path: svg_path_to_vector_path(svg),
                    fill: Some(Brush::Solid(look.ink)),
                    even_odd: false,
                    stroke: Some((
                        Brush::Solid(look.ink),
                        1.4,
                        LineCap::Round,
                        LineJoin::Round,
                    )),
                    glow: None,
                })),
            );
            if let Some(n) = scene.nodes.get_mut(vec_id) {
                n.handlers.transparent_to_hit = true;
            }
            if svg == CLOCK_PLAY_SVG {
                clock_play_vec = Some(vec_id);
            }
        }
        let clock_play_vec = clock_play_vec.expect("the play button");

        Self {
            home_layout: HomeLayout::read(settings),
            applied_layout: None,
            sky_fade: SkyFadeController::new(),
            sky_shown: None,
            idle_view,
            idle_left,
            idle_clock_ctrl,
            idle_clock_node,
            idle_weather,
            idle_weather_icon,
            idle_weather_temp,
            idle_right,
            idle_status_row,
            idle_status_icon,
            idle_status_text,
            idle_lock_icon,
            focumon_view,
            focumon_sprite_box,
            focumon_sprite_img,
            focumon_fallback,
            focumon_fallback_text,
            focumon_timer_text,
            focumon: None,
            focumon_closed_candle,
            focumon_chip,
            focumon_chip_img,
            focumon_chip_initial,
            focumon_chip_candle,
            focumon_chip_time,
            focumon_sprite: None,
            focumon_candle: false,
            expanded_view,
            expanded_panel,
            expanded_volume_view,
            exp_vol_icon,
            exp_vol_slider,
            exp_vol_slider_node,
            exp_vol_text,
            tool_row,
            tool_row_top,
            media_clock_header,
            media_clock_time,
            media_clock_date,
            tool_bar_host,
            tool_row_right,
            tool_row_instrument_slot,
            media_weather,
            media_weather_icon,
            media_weather_temp,
            main_section,
            tool_page_host,
            clock_panel,
            clock_header,
            clock_stack,
            greeting_node,
            clock_big_ctrl,
            clock_big_node,
            date_text,
            winter_countdown_node,
            winter_village_node,
            big_winter_countdown,
            big_winter_village,
            weather_box,
            weather_icon_node,
            weather_temp,
            weather_desc,
            weather_place,
            weather_add_btn,
            weather_add_ctrl,
            weather_status: WeatherStatus::default(),
            weather_setup,
            weather_input,
            weather_hint,
            weather_suggest,
            today_section,
            today_cards,
            today_reminder_btn,
            today_reminder_node,
            today_reminder_title,
            today_reminder_sub,
            today_note_btn,
            today_note_node,
            today_note_title,
            today_note_sub,
            live_section,
            shelf_section,
            shelf_row,
            shelf_header,
            shelf_title,
            status_section,
            status_line_above,
            status_row,
            devices_panel,
            sound_panel,
            vol_mute_btn_node,
            vol_mute_btn,
            vol_icon,
            vol_slider,
            vol_slider_node,
            output_buttons_panel,
            bluetooth_btn_node: None,
            output_btn_node: None,
            status_line_below,
            clock_full_view,
            clock_view_open: false,
            clock_pinned: false,
            clock_customizing: false,
            clock_back_btn,
            clock_back_node,
            clock_cust_btn,
            clock_cust_node,
            clock_pin_btn,
            clock_pin_node,
            clock_full_time_ctrl,
            clock_full_time_node,
            clock_full_seconds,
            clock_full_date,
            clock_cust_panel,
            clock_toggle_secs_btn,
            clock_toggle_date_btn,
            clock_toggle_media_btn,
            clock_style_btn,
            clock_color_nodes,
            clock_media_bar,
            clock_media_art,
            clock_media_title,
            clock_media_artist,
            clock_media_btns,
            clock_play_vec,
            power: PowerState::default(),
            bt_devices: Vec::new(),
            radio_on: None,
            outputs: Vec::new(),
            current_output: None,
            vpn_name: None,
            weather: None,
            weather_at: None,
            choosing_place: false,
            last_minute_text: String::new(),
            volume_level: 1.0,
            volume_muted: false,
            pending_events,
            last_devices_key: Mutex::new(None),
            last_outputs_key: Mutex::new(None),
            last_shelf_key: Mutex::new(None),
        }
    }

    pub fn set_big_clock_callbacks(
        &mut self,
        scene: &mut Scene,
        flags: &BigClockFlags,
    ) {
        self.clock_cust_btn.set_on_click({
            let f = Arc::clone(&flags.toggle_cust);
            Some(Arc::new(move || f.store(true, Ordering::Release)))
        });
        self.clock_pin_btn.set_on_click({
            let f = Arc::clone(&flags.toggle_pin);
            Some(Arc::new(move || f.store(true, Ordering::Release)))
        });
        self.clock_toggle_secs_btn.set_on_click({
            let f = Arc::clone(&flags.toggle_secs);
            Some(Arc::new(move || f.store(true, Ordering::Release)))
        });
        self.clock_toggle_date_btn.set_on_click({
            let f = Arc::clone(&flags.toggle_date);
            Some(Arc::new(move || f.store(true, Ordering::Release)))
        });
        self.clock_toggle_media_btn.set_on_click({
            let f = Arc::clone(&flags.toggle_media);
            Some(Arc::new(move || f.store(true, Ordering::Release)))
        });
        self.clock_style_btn.set_on_click({
            let f = Arc::clone(&flags.cycle_style);
            Some(Arc::new(move || f.store(true, Ordering::Release)))
        });
        for (ck, sw_node) in &self.clock_color_nodes {
            let key = ck.clone();
            let cp = Arc::clone(&flags.pick_color);
            if let Some(n) = scene.nodes.get_mut(*sw_node) {
                n.cursor = holm_ui::CursorKind::Pointer;
                n.handlers.on_click = Some(Arc::new(move |_, _| {
                    *cp.lock().unwrap_or_else(|e| e.into_inner()) = Some(key.clone());
                }));
            }
        }
    }

    pub fn drain_events(&self) -> Vec<HomeEvent> {
        let mut g = self
            .pending_events
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        std::mem::take(&mut *g)
    }

    pub fn pinned_clock_open(&self, hovered: bool) -> bool {
        hovered && self.clock_view_open && self.clock_pinned
    }

    pub fn unfold_parts(&self) -> Vec<NodeId> {
        vec![
            self.tool_row,
            self.main_section,
            self.today_section,
            self.live_section,
            self.shelf_section,
            self.status_section,
        ]
    }

    #[allow(clippy::too_many_arguments)]
    pub fn apply_home_layout(
        &mut self,
        scene: &mut Scene,
        settings: &AppSettings,
        active_tool: ActiveTool,
        look: &Look,
        media_panel_node: NodeId,
        player_texts_node: NodeId,
        big_art_node: NodeId,
    ) {
        let next_layout = HomeLayout::read(settings);
        let layout_changed = self.applied_layout.as_ref() != Some(&next_layout);
        self.home_layout = next_layout.clone();
        self.arrange_home(scene);
        self.swap_sides(scene, look, media_panel_node, player_texts_node, big_art_node);
        self.show_home_sections_internal(scene, active_tool, layout_changed);
        self.applied_layout = Some(next_layout);
        self.space_home(scene, look);
    }

    pub fn arrange_home(&self, scene: &mut Scene) {
        let mut order = Vec::with_capacity(7);
        for sec in &self.home_layout.sections {
            match sec.as_str() {
                HomeLayout::TOOLS => order.push(self.tool_row),
                HomeLayout::MAIN => {
                    order.push(self.tool_page_host);
                    order.push(self.main_section);
                }
                HomeLayout::TODAY => order.push(self.today_section),
                HomeLayout::LIVE => order.push(self.live_section),
                HomeLayout::SHELF => order.push(self.shelf_section),
                HomeLayout::STATUS => order.push(self.status_section),
                _ => {}
            }
        }
        set_children_order(scene, self.expanded_panel, &order);
    }

    pub fn show_home_sections(&self, scene: &mut Scene, active_tool: ActiveTool) {
        self.show_home_sections_internal(scene, active_tool, true);
    }

    fn show_home_sections_internal(
        &self,
        scene: &mut Scene,
        active_tool: ActiveTool,
        apply_status_vis: bool,
    ) {
        let home = active_tool == ActiveTool::None;
        let clock_visible = scene
            .nodes
            .get(self.clock_panel)
            .is_some_and(|n| n.visible);
        scene.set_visible(
            self.tool_row,
            if home {
                !self.home_layout.is_hidden(HomeLayout::TOOLS)
            } else {
                true
            },
        );
        scene.set_visible(self.main_section, home);
        scene.set_visible(
            self.today_section,
            home && clock_visible && !self.home_layout.is_hidden(HomeLayout::TODAY),
        );
        scene.set_visible(self.live_section, home);
        scene.set_visible(self.shelf_section, home);
        if apply_status_vis {
            scene.set_visible(
                self.status_section,
                !self.home_layout.is_hidden(HomeLayout::STATUS),
            );
        }
    }

    pub fn space_home(&self, scene: &mut Scene, _look: &Look) {
        let children = scene
            .nodes
            .get(self.expanded_panel)
            .map(|n| n.children.clone())
            .unwrap_or_default();

        let shows_part = |id: NodeId| -> bool {
            let Some(n) = scene.nodes.get(id) else {
                return false;
            };
            if !n.visible {
                return false;
            }
            if id == self.today_section
                || id == self.live_section
                || id == self.shelf_section
            {
                return n
                    .children
                    .iter()
                    .any(|&cid| scene.nodes.get(cid).is_some_and(|c| c.visible));
            }
            true
        };

        let shown: Vec<NodeId> = children.into_iter().filter(|&id| shows_part(id)).collect();
        let lead_of = |sc: &Scene, sec: NodeId| -> f32 {
            let Some(n) = sc.nodes.get(sec) else {
                return 0.0;
            };
            n.children
                .iter()
                .filter_map(|&cid| sc.nodes.get(cid))
                .find(|c| c.visible)
                .map(|c| match c.style.margin.top.expand() {
                    taffy::ExpandedLengthPercentageAuto::Length(v) => v,
                    _ => 0.0,
                })
                .unwrap_or(0.0)
        };

        for (idx, &part) in shown.iter().enumerate() {
            let above = if idx > 0 { Some(shown[idx - 1]) } else { None };
            let below = shown.get(idx + 1).copied();
            let fresh = above.is_none()
                || above == Some(self.tool_row)
                || above == Some(self.status_section);

            if part == self.tool_row {
                let top = if above.is_some() && above != Some(self.status_section) {
                    12.0
                } else {
                    0.0
                };
                let bottom = if below.is_some() && below != Some(self.status_section) {
                    12.0
                } else {
                    0.0
                };
                set_vertical_margins(scene, self.tool_row, top, bottom);
            } else if part == self.status_section {
                scene.set_visible(self.status_line_above, above.is_some());
                scene.set_visible(self.status_line_below, below.is_some());
            } else if part == self.main_section {
                let top = if fresh { 0.0 } else { 12.0 };
                set_vertical_margins(scene, self.main_section, top, 0.0);
            } else if part == self.today_section
                || part == self.live_section
                || part == self.shelf_section
            {
                let top = if fresh { -lead_of(scene, part) } else { 0.0 };
                set_vertical_margins(scene, part, top, 0.0);
            }
        }
    }

    pub fn swap_sides(
        &self,
        scene: &mut Scene,
        _look: &Look,
        media_panel_node: NodeId,
        player_texts_node: NodeId,
        big_art_node: NodeId,
    ) {
        // 1. MAIN: swap media_head (big_art <-> player_texts) and clock_header (clock_stack <-> weather)
        let swap_main = self.home_layout.is_swapped(HomeLayout::MAIN);
        if let Some(media_head) = scene.nodes.get(media_panel_node).and_then(|n| n.children.first().copied()) {
            let head_children = scene
                .nodes
                .get(media_head)
                .map(|n| n.children.clone())
                .unwrap_or_default();
            let seat = head_children
                .into_iter()
                .find(|&id| id != big_art_node && id != player_texts_node);
            let mut order = if swap_main {
                vec![player_texts_node, big_art_node]
            } else {
                vec![big_art_node, player_texts_node]
            };
            if let Some(s) = seat {
                order.push(s);
            }
            set_children_order(scene, media_head, &order);
            if let Some(n) = scene.nodes.get_mut(media_head) {
                let mut st = n.style.clone();
                st.grid_template_columns = if swap_main {
                    vec![fr(1.0), auto(), auto()]
                } else {
                    vec![auto(), fr(1.0), auto()]
                };
                scene.set_style(media_head, st);
            }
            if let Some(n) = scene.nodes.get_mut(player_texts_node) {
                let mut st = n.style.clone();
                st.margin.left = length(if swap_main { 0.0 } else { 14.0 });
                st.margin.right = length(if swap_main { 14.0 } else { 0.0 });
                scene.set_style(player_texts_node, st);
            }
        }

        // clock_header swap
        let clock_children = scene
            .nodes
            .get(self.clock_header)
            .map(|n| n.children.clone())
            .unwrap_or_default();
        if let Some(weather_col) = clock_children.into_iter().find(|&id| id != self.clock_stack) {
            let order = if swap_main {
                vec![weather_col, self.clock_stack]
            } else {
                vec![self.clock_stack, weather_col]
            };
            set_children_order(scene, self.clock_header, &order);
            if let Some(n) = scene.nodes.get_mut(self.clock_header) {
                let mut st = n.style.clone();
                st.grid_template_columns = if swap_main {
                    vec![auto(), fr(1.0)]
                } else {
                    vec![fr(1.0), auto()]
                };
                scene.set_style(self.clock_header, st);
            }
            if let Some(n) = scene.nodes.get_mut(self.clock_stack) {
                let mut st = n.style.clone();
                st.align_items = if swap_main {
                    AlignItems::FLEX_END
                } else {
                    AlignItems::FLEX_START
                };
                scene.set_style(self.clock_stack, st);
            }
            if let Some(n) = scene.nodes.get_mut(weather_col) {
                let mut st = n.style.clone();
                st.align_items = if swap_main {
                    AlignItems::FLEX_START
                } else {
                    AlignItems::FLEX_END
                };
                scene.set_style(weather_col, st);
            }
        }

        // 2. STATUS: swap devices_panel and sound_panel
        let swap_status = self.home_layout.is_swapped(HomeLayout::STATUS);
        let order = if swap_status {
            vec![self.sound_panel, self.devices_panel]
        } else {
            vec![self.devices_panel, self.sound_panel]
        };
        set_children_order(scene, self.status_row, &order);
        if let Some(n) = scene.nodes.get_mut(self.status_row) {
            let mut st = n.style.clone();
            st.grid_template_columns = if swap_status {
                vec![auto(), fr(1.0)]
            } else {
                vec![fr(1.0), auto()]
            };
            scene.set_style(self.status_row, st);
        }
        // Update device chip margins
        let dev_children = scene
            .nodes
            .get(self.devices_panel)
            .map(|n| n.children.clone())
            .unwrap_or_default();
        for cid in dev_children {
            if let Some(n) = scene.nodes.get_mut(cid) {
                let mut st = n.style.clone();
                st.margin.left = length(if swap_status { 16.0 } else { 0.0 });
                st.margin.right = length(if swap_status { 0.0 } else { 16.0 });
                scene.set_style(cid, st);
            }
        }
    }

    pub fn show_today(
        &self,
        scene: &mut Scene,
        settings: &AppSettings,
        reminders: &ReminderList,
        now_utc: Timestamp,
    ) {
        let show_rem = settings.reminders;
        let show_note = settings.notes;
        if !show_rem && !show_note {
            scene.set_visible(self.today_cards, false);
            return;
        }
        scene.set_visible(self.today_cards, true);

        let (rem_title, rem_sub) = Today::reminder_card(reminders.next(), now_utc);
        scene.set_text(self.today_reminder_title, rem_title);
        scene.set_text(self.today_reminder_sub, rem_sub);

        let (note_title, note_sub) = Today::note_card(Some(&settings.note_text));
        scene.set_text(self.today_note_title, note_title);
        scene.set_text(self.today_note_sub, note_sub);

        let gap_node = scene
            .nodes
            .get(self.today_cards)
            .and_then(|n| {
                n.children
                    .iter()
                    .copied()
                    .find(|&id| id != self.today_reminder_node && id != self.today_note_node)
            });

        scene.set_visible(self.today_reminder_node, show_rem);
        scene.set_visible(self.today_note_node, show_note);
        if let Some(gap) = gap_node {
            scene.set_visible(gap, show_rem && show_note);
        }

        let swap_today = self.home_layout.is_swapped(HomeLayout::TODAY);
        if show_rem && show_note {
            let mut order = Vec::with_capacity(3);
            if swap_today {
                order.push(self.today_note_node);
                if let Some(g) = gap_node {
                    order.push(g);
                }
                order.push(self.today_reminder_node);
            } else {
                order.push(self.today_reminder_node);
                if let Some(g) = gap_node {
                    order.push(g);
                }
                order.push(self.today_note_node);
            }
            set_children_order(scene, self.today_cards, &order);
            if let Some(n) = scene.nodes.get_mut(self.today_cards) {
                let mut st = n.style.clone();
                st.grid_template_columns = vec![fr(1.0), length(8.0), fr(1.0)];
                scene.set_style(self.today_cards, st);
            }
        } else {
            // Single enabled card spans full width
            if let Some(n) = scene.nodes.get_mut(self.today_cards) {
                let mut st = n.style.clone();
                st.grid_template_columns = vec![fr(1.0)];
                scene.set_style(self.today_cards, st);
            }
        }
    }

    pub fn show_idle_status(
        &self,
        scene: &mut Scene,
        look: &Look,
        settings: &AppSettings,
        reminders: &ReminderList,
        now_utc: Timestamp,
    ) {
        let next_rem = if settings.reminders {
            reminders.next()
        } else {
            None
        };
        let shelf_count = settings.shelf.len();
        match Today::pick(next_rem.map(|r| r.due), now_utc, shelf_count) {
            IdleStatus::Reminder => {
                if let Some(r) = next_rem {
                    let dt = r.due.to_zoned(jiff::tz::TimeZone::system()).datetime();
                    let label = format!("{:02}:{:02}", dt.hour(), dt.minute());
                    scene.set_text(self.idle_status_text, label);
                    set_text_color(scene, self.idle_status_text, TIMER_ORANGE);
                    set_icon(scene, self.idle_status_icon, '\u{EA8F}', TIMER_ORANGE);
                    scene.set_visible(self.idle_status_row, true);
                }
            }
            IdleStatus::Shelf => {
                scene.set_text(self.idle_status_text, shelf_count.to_string());
                set_text_color(scene, self.idle_status_text, look.dim_notch);
                set_icon(scene, self.idle_status_icon, '\u{E7B8}', look.dim_notch);
                scene.set_visible(self.idle_status_row, true);
            }
            IdleStatus::None => {
                scene.set_visible(self.idle_status_row, false);
            }
        }
        scene.set_visible(self.idle_lock_icon, self.vpn_name.is_some());
    }

    pub fn update_clock(
        &mut self,
        scene: &mut Scene,
        now_local: jiff::civil::DateTime,
        _state: NotchState,
        _shape_animating: bool,
    ) -> bool {
        let time = BigClock::format_time(now_local);
        let turned_over = !self.last_minute_text.is_empty() && self.last_minute_text != time;
        self.last_minute_text = time.clone();

        {
            let mut g = self.idle_clock_ctrl.lock().unwrap_or_else(|e| e.into_inner());
            if g.text != time {
                g.text = time.clone();
                scene.mark_dirty(self.idle_clock_node, DirtyFlags::LAYOUT | DirtyFlags::PAINT);
            }
        }
        {
            let mut g = self.clock_big_ctrl.lock().unwrap_or_else(|e| e.into_inner());
            if g.text != time {
                g.text = time.clone();
                scene.mark_dirty(self.clock_big_node, DirtyFlags::LAYOUT | DirtyFlags::PAINT);
            }
        }

        let date_str = BigClock::format_date(now_local);
        scene.set_text(self.date_text, date_str.clone());
        scene.set_text(self.media_clock_time, time);
        scene.set_text(
            self.media_clock_date,
            format!(
                "{}, {}",
                short_weekday(now_local.weekday()),
                short_month_day(now_local)
            ),
        );
        turned_over
    }

    pub fn set_clock_view(
        &mut self,
        scene: &mut Scene,
        settings: &AppSettings,
        look: &Look,
        open: bool,
        media: Option<&MediaInfo>,
    ) {
        self.clock_view_open = open;
        if !open {
            self.clock_pinned = false;
            self.clock_customizing = false;
        }
        scene.set_visible(self.expanded_panel, !open);
        scene.set_visible(self.clock_full_view, open);
        if open {
            self.refresh_big_clock_style(scene, settings, look, media);
            self.refresh_big_clock_media(scene, settings, media);
            let now_local = Timestamp::now()
                .to_zoned(jiff::tz::TimeZone::system())
                .datetime();
            self.update_big_clock(scene, settings, now_local);
        }
    }

    pub fn update_big_clock(
        &self,
        scene: &mut Scene,
        settings: &AppSettings,
        now_local: jiff::civil::DateTime,
    ) {
        if !self.clock_view_open {
            return;
        }
        let time = BigClock::format_time(now_local);
        {
            let mut g = self
                .clock_full_time_ctrl
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            if g.text != time {
                g.text = time;
                scene.mark_dirty(
                    self.clock_full_time_node,
                    DirtyFlags::LAYOUT | DirtyFlags::PAINT,
                );
            }
        }
        if settings.clock_show_seconds {
            scene.set_text(self.clock_full_seconds, BigClock::format_seconds(now_local));
        }
        scene.set_text(self.clock_full_date, BigClock::format_date(now_local));
    }

    pub fn refresh_big_clock_style(
        &self,
        scene: &mut Scene,
        settings: &AppSettings,
        look: &Look,
        media: Option<&MediaInfo>,
    ) {
        let style_key = BigClock::normalize_style(Some(&settings.clock_style));
        let (weight, family) = match style_key {
            BigClock::STYLE_BOLD => (700u16, look.font_key().to_string()),
            BigClock::STYLE_MONO => (600u16, "mono".to_string()),
            _ => (300u16, look.font_key().to_string()),
        };
        let color = clock_color_value(
            BigClock::normalize_color(Some(&settings.clock_color)),
            look,
            self.sky_shown.as_ref(),
            media,
        );
        {
            let mut g = self
                .clock_full_time_ctrl
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            g.style.weight = weight;
            g.style.font_family = family.clone();
            g.style.color = color;
            scene.mark_dirty(
                self.clock_full_time_node,
                DirtyFlags::LAYOUT | DirtyFlags::PAINT,
            );
        }
        if let Some(n) = scene.nodes.get_mut(self.clock_full_seconds)
            && let NodeKind::Text(ref mut data) = n.kind
        {
            data.style.weight = weight;
            data.style.font_family = family;
            data.style.color = color;
            data.cached_layout = None;
            scene.mark_dirty(self.clock_full_seconds, DirtyFlags::LAYOUT | DirtyFlags::PAINT);
        }
        scene.set_visible(self.clock_full_seconds, settings.clock_show_seconds);
        scene.set_visible(self.clock_full_date, settings.clock_show_date);
        scene.set_visible(self.clock_cust_panel, self.clock_customizing);
        self.clock_style_btn
            .set_label(BigClock::style_label(Some(style_key)));
        self.refresh_clock_controls(scene, settings, look);
    }

    /// Pin and customize light up while on, the pills fill while on, the chosen colour has a
    /// ring (`RefreshClockControls`).
    fn refresh_clock_controls(&self, scene: &mut Scene, settings: &AppSettings, look: &Look) {
        let lit = |btn: &NotchButton, on: bool| {
            btn.set_rest(if on {
                Brush::Solid(look.ink_a(0x29))
            } else {
                Brush::Solid(Color32::TRANSPARENT)
            });
            btn.set_ink(if on { look.ink } else { look.dim_notch });
        };
        lit(&self.clock_pin_btn, self.clock_pinned);
        lit(&self.clock_cust_btn, self.clock_customizing);
        scene.set_tooltip(
            self.clock_pin_node,
            Some(&crate::l10n::L10n::t(if self.clock_pinned {
                "Unpin clock"
            } else {
                "Pin clock open"
            })),
        );
        for (btn, on) in [
            (&self.clock_toggle_secs_btn, settings.clock_show_seconds),
            (&self.clock_toggle_date_btn, settings.clock_show_date),
            (&self.clock_toggle_media_btn, settings.clock_show_media),
        ] {
            btn.set_rest(Brush::Solid(if on { look.accent } else { look.ink_a(0x2E) }));
            btn.set_ink(if on { look.on_accent } else { look.ink });
        }
        let active = BigClock::normalize_color(Some(&settings.clock_color));
        for (key, node) in &self.clock_color_nodes {
            if let Some(n) = scene.nodes.get_mut(*node)
                && let NodeKind::Container { ref mut border, .. } = n.kind
            {
                *border = (key == active).then_some(holm_ui::BorderStyle {
                    brush: Brush::Solid(look.ink),
                    width: 2.0,
                });
                scene.mark_dirty(*node, DirtyFlags::PAINT);
            }
        }
        for node in [
            self.clock_pin_node,
            self.clock_cust_node,
        ] {
            scene.mark_dirty(node, DirtyFlags::PAINT);
        }
        scene.mark_dirty(self.clock_cust_panel, DirtyFlags::PAINT);
    }

    pub fn refresh_big_clock_media(
        &self,
        scene: &mut Scene,
        settings: &AppSettings,
        media: Option<&MediaInfo>,
    ) {
        let show = self.clock_view_open && settings.clock_show_media && settings.media_controls;
        scene.set_visible(self.clock_media_bar, show);
        if !show {
            return;
        }
        // Without music the bar stays, saying so, its buttons off (`RefreshBigClockMedia`).
        let (title, artist, texture, playing, can) = match media {
            Some(info) => {
                let title = if !info.title.is_empty() {
                    info.title.clone()
                } else if !info.app.is_empty() {
                    info.app.clone()
                } else {
                    crate::l10n::L10n::t("Playing")
                };
                let artist = if info.artist.is_empty() { info.app.clone() } else { info.artist.clone() };
                let texture = info.art.as_ref().map_or(TextureId(0), |a| a.texture_id);
                (
                    title,
                    artist,
                    texture,
                    info.is_playing,
                    [info.can_previous, info.can_play_pause, info.can_next],
                )
            }
            None => (
                crate::l10n::L10n::t("Not playing"),
                crate::l10n::L10n::t("No active media"),
                TextureId(0),
                false,
                [false; 3],
            ),
        };
        scene.set_text(self.clock_media_title, title);
        scene.set_visible(self.clock_media_artist, !artist.is_empty());
        scene.set_text(self.clock_media_artist, artist);
        if let Some(n) = scene.nodes.get_mut(self.clock_media_art)
            && let NodeKind::Image(ref mut img) = n.kind
            && img.texture != texture
        {
            img.texture = texture;
            scene.mark_dirty(self.clock_media_art, DirtyFlags::PAINT);
        }
        if let Some(n) = scene.nodes.get_mut(self.clock_play_vec)
            && let NodeKind::Vector(ref mut v) = n.kind
        {
            v.path = svg_path_to_vector_path(if playing { CLOCK_PAUSE_SVG } else { CLOCK_PLAY_SVG });
            scene.mark_dirty(self.clock_play_vec, DirtyFlags::PAINT);
        }
        for (btn, enabled) in self.clock_media_btns.iter().zip(can) {
            btn.set_enabled(enabled);
        }
        scene.mark_dirty(self.clock_media_bar, DirtyFlags::PAINT);
    }

    #[allow(clippy::too_many_arguments)]
    pub fn show_sky(
        &mut self,
        scene: &mut Scene,
        shape: &NotchShape,
        look: &Look,
        settings: &AppSettings,
        state: NotchState,
        media_shown: bool,
        now_local: jiff::civil::DateTime,
        now_s: f64,
    ) {
        let w_kind = self.weather.as_ref().map(|w| match w.kind() {
            WeatherKind::Clear => holm_core::layout::WeatherKind::Clear,
            WeatherKind::PartlyCloudy => holm_core::layout::WeatherKind::PartlyCloudy,
            WeatherKind::Cloudy => holm_core::layout::WeatherKind::Cloudy,
            WeatherKind::Fog => holm_core::layout::WeatherKind::Fog,
            WeatherKind::Drizzle => holm_core::layout::WeatherKind::Drizzle,
            WeatherKind::Rain => holm_core::layout::WeatherKind::Rain,
            WeatherKind::Snow => holm_core::layout::WeatherKind::Snow,
            WeatherKind::Thunder => holm_core::layout::WeatherKind::Thunder,
        });
        let w_day = self.weather.as_ref().map(|w| w.is_day);
        let sky = Sky::sky_for_datetime(now_local, w_kind, w_day);
        self.sky_shown = Some(sky.clone());
        {
            let mut l = shape.sky_layer.lock().unwrap_or_else(|e| e.into_inner());
            l.look = Some(sky.clone());
        }

        let greeting = Sky::greeting_datetime(now_local, settings.profile_name.as_deref());
        scene.set_text(self.greeting_node, greeting);
        let greeting_color = if settings.sky_colors {
            mix_rgb(
                Color32::from_argb(255, sky.left.r, sky.left.g, sky.left.b),
                Color32::WHITE,
                0.55,
            )
        } else {
            look.dim_notch
        };
        set_text_color(scene, self.greeting_node, greeting_color);
        scene.set_visible(self.greeting_node, !look.instrument);

        self.sky_fade.update(
            settings.sky_colors,
            look,
            state == NotchState::Expanded,
            media_shown,
            settings.animations,
            now_s,
        );
        if let Some(n) = scene.nodes.get_mut(shape.nodes.sky_node) {
            n.transform.opacity = self.sky_fade.opacity as f32;
            scene.mark_dirty(shape.nodes.sky_node, DirtyFlags::TRANSFORM | DirtyFlags::PAINT);
        }
    }

    pub fn step_sky(&mut self, scene: &mut Scene, shape: &NotchShape, now_s: f64) -> bool {
        if !self.sky_fade.is_animating() {
            return false;
        }
        let active = self.sky_fade.step(now_s);
        if let Some(n) = scene.nodes.get_mut(shape.nodes.sky_node) {
            n.transform.opacity = self.sky_fade.opacity as f32;
            scene.mark_dirty(shape.nodes.sky_node, DirtyFlags::TRANSFORM);
        }
        active
    }

    pub fn choose_place(&mut self, scene: &mut Scene, settings: &AppSettings, look: &Look) {
        self.choosing_place = true;
        if let Some(n) = scene.nodes.get_mut(self.weather_input)
            && let NodeKind::TextInput(ref mut ti) = n.kind
        {
            ti.text = settings.weather_place.clone().unwrap_or_default();
            ti.selection_anchor = if ti.text.is_empty() { None } else { Some(0) };
            ti.caret_index = ti.text.len();
            ti.cached_layout = None;
            scene.mark_dirty(self.weather_input, DirtyFlags::LAYOUT | DirtyFlags::PAINT);
        }
        scene.set_text(self.weather_hint, "Type a city and press Enter");
        self.update_weather_ui(scene, settings, look);
    }

    pub fn end_choosing_place(&mut self, scene: &mut Scene, settings: &AppSettings, look: &Look) {
        self.choosing_place = false;
        self.update_weather_ui(scene, settings, look);
    }

    pub fn apply_winter(&self, scene: &mut Scene, winter: &WinterController) {
        for (countdown, village) in [
            (self.winter_countdown_node, self.winter_village_node),
            (self.big_winter_countdown, self.big_winter_village),
        ] {
            scene.set_visible(countdown, winter.countdown_visible);
            if winter.countdown_visible {
                scene.set_text(countdown, winter.countdown_text.clone());
            }
            scene.set_visible(village, winter.village_visible);
        }
    }

    /// The temperature beside the moon while music plays: the clock's weather is hidden then
    /// (`RefreshMediaWeather`). Click to change the place.
    pub fn show_media_weather(
        &self,
        scene: &mut Scene,
        settings: &AppSettings,
        look: &Look,
        media_shows: bool,
    ) {
        let weather = self.weather.as_ref().filter(|_| settings.weather);
        let show = weather.is_some() && media_shows && !self.choosing_place;
        scene.set_visible(self.media_weather, show);
        let Some(w) = weather.filter(|_| show) else {
            return;
        };
        if let Some(n) = scene.nodes.get_mut(self.media_weather_icon) {
            n.kind = NodeKind::Custom(Box::new(WeatherIconControl::new(w.kind(), w.is_day, 16.0, look.ink)));
            scene.mark_dirty(self.media_weather_icon, DirtyFlags::PAINT);
        }
        scene.set_text(self.media_weather_temp, w.degrees());
        let mut tip = format!("{} · {}", w.summary(), settings.weather_place.as_deref().unwrap_or(""));
        if let Some(rain) = w.rain_note() {
            tip.push('\n');
            tip.push_str(&rain);
        }
        tip.push_str("\nClick to change location");
        scene.set_tooltip(self.media_weather, Some(&tip));
    }

    pub fn update_weather_ui(&self, scene: &mut Scene, settings: &AppSettings, look: &Look) {
        if !settings.weather {
            scene.set_visible(self.idle_weather, false);
            scene.set_visible(self.idle_clock_node, true);
            scene.set_visible(self.weather_box, false);
            scene.set_visible(self.weather_add_btn, false);
            scene.set_visible(self.weather_setup, false);
            return;
        }

        if let Some(ref w) = self.weather {
            let deg = w.degrees();
            scene.set_visible(self.idle_clock_node, false);
            scene.set_visible(self.idle_weather, true);
            scene.set_text(self.idle_weather_temp, deg.clone());
            let rain = w.rain_note();
            if let Some(n) = scene.nodes.get_mut(self.idle_weather_icon) {
                n.kind = NodeKind::Custom(Box::new(WeatherIconControl::new(
                    // Rain within the hour shows in the idle notch before it falls.
                    if rain.is_some() { WeatherKind::Rain } else { w.kind() },
                    w.is_day,
                    12.0,
                    look.dim_notch,
                )));
                scene.mark_dirty(self.idle_weather_icon, DirtyFlags::PAINT);
            }
            if let Some(n) = scene.nodes.get_mut(self.weather_icon_node) {
                n.kind = NodeKind::Custom(Box::new(WeatherIconControl::new(
                    w.kind(),
                    w.is_day,
                    22.0,
                    look.ink,
                )));
                scene.mark_dirty(self.weather_icon_node, DirtyFlags::PAINT);
            }
            scene.set_text(self.weather_temp, deg);
            scene.set_text(
                self.weather_desc,
                match rain {
                    Some(note) => format!("{} · {note}", w.summary()),
                    None => w.summary().to_string(),
                },
            );
            scene.set_text(
                self.weather_place,
                settings.weather_place.as_deref().unwrap_or(""),
            );
        } else {
            scene.set_visible(self.idle_weather, false);
            scene.set_visible(self.idle_clock_node, true);
        }

        if self.choosing_place {
            scene.set_visible(self.weather_box, false);
            scene.set_visible(self.weather_add_btn, false);
            scene.set_visible(self.weather_setup, true);
            return;
        }

        scene.set_visible(self.weather_setup, false);
        let has_weather = self.weather.is_some();
        scene.set_visible(self.weather_box, has_weather);
        scene.set_visible(self.weather_add_btn, !has_weather);
        if !has_weather {
            let label = weather_status_label(self.weather_status, settings.weather_latitude.is_some());
            self.weather_add_ctrl.set_label(label);
            scene.mark_dirty(self.weather_add_btn, DirtyFlags::LAYOUT | DirtyFlags::PAINT);
        }
    }

    pub fn refresh_devices(&self, scene: &mut Scene, look: &Look) {
        let swap_status = self.home_layout.is_swapped(HomeLayout::STATUS);
        let key = DevicesSnapshotKey {
            power: self.power,
            bt_devices: self.bt_devices.clone(),
            vpn_name: self.vpn_name.clone(),
            swap_status,
            ink: look.ink.0,
            dim_notch: look.dim_notch.0,
            instrument: look.instrument,
            font_key: look.font_key().to_string(),
        };
        let expects_children =
            self.power.has_battery || !self.bt_devices.is_empty() || self.vpn_name.is_some();
        let panel_empty = scene
            .nodes
            .get(self.devices_panel)
            .is_some_and(|n| n.children.is_empty());
        {
            let mut prev = self.last_devices_key.lock().unwrap_or_else(|e| e.into_inner());
            if prev.as_ref() == Some(&key) && (!expects_children || !panel_empty) {
                return;
            }
            *prev = Some(key);
        }
        clear_children(scene, self.devices_panel);
        let chip_margin = taffy::Rect {
            left: length(if swap_status { 16.0 } else { 0.0 }),
            top: length(6.0),
            right: length(if swap_status { 0.0 } else { 16.0 }),
            bottom: length(6.0),
        };

        // Power / Battery
        if self.power.has_battery {
            let chip = scene.add_node(
                self.devices_panel,
                Style {
                    flex_direction: FlexDirection::Row,
                    align_items: AlignItems::CENTER,
                    margin: chip_margin,
                    ..Default::default()
                },
                NodeKind::Container {
                    bg: None,
                    border: None,
                    radii: [0.0; 4],
                    shadow: None,
                },
            );
            scene.add_node(
                chip,
                Style {
                    size: Size {
                        width: length(25.0),
                        height: length(12.0),
                    },
                    margin: taffy::Rect {
                        left: length(0.0),
                        top: length(0.0),
                        right: length(6.0),
                        bottom: length(0.0),
                    },
                    ..Default::default()
                },
                NodeKind::Custom(Box::new(holm_ui::BatteryGlyph::from_look(
                    self.power.percent as f64,
                    self.power.charging,
                    look,
                ))),
            );
            scene.add_node(
                chip,
                Style::default(),
                NodeKind::Text(Box::new(holm_ui::TextNodeData::new(
                    format!("{}%", self.power.percent),
                    TextStyle {
                        font_family: look.font_key().to_string(),
                        font_size: 12.0,
                        weight: 600,
                        color: look.ink,
                        ..TextStyle::default()
                    },
                ))),
            );
        }

        // Bluetooth batteries
        for dev in &self.bt_devices {
            let chip = scene.add_node(
                self.devices_panel,
                Style {
                    flex_direction: FlexDirection::Row,
                    align_items: AlignItems::CENTER,
                    margin: chip_margin,
                    ..Default::default()
                },
                NodeKind::Container {
                    bg: None,
                    border: None,
                    radii: [0.0; 4],
                    shadow: None,
                },
            );
            if !dev.address.is_empty()
                && let Some(n) = scene.nodes.get_mut(chip)
            {
                let pe = Arc::clone(&self.pending_events);
                let addr = dev.address.clone();
                n.cursor = holm_ui::CursorKind::Pointer;
                n.handlers.on_click = Some(Arc::new(move |_, _| {
                    pe.lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .push(HomeEvent::ToggleBluetooth(addr.clone()));
                }));
            }
            let glyph = dev.glyph.chars().next().unwrap_or('\u{E702}');
            scene.add_node(
                chip,
                Style {
                    margin: taffy::Rect {
                        left: length(0.0),
                        top: length(0.0),
                        right: length(5.0),
                        bottom: length(0.0),
                    },
                    ..Default::default()
                },
                NodeKind::Icon {
                    codepoint: glyph,
                    size: 13.0,
                    color: look.dim_notch,
                },
            );
            let label = if dev.battery >= 0 {
                format!("{} {}%", dev.name, dev.battery)
            } else {
                dev.name.clone()
            };
            scene.add_node(
                chip,
                Style::default(),
                NodeKind::Text(Box::new(holm_ui::TextNodeData::new(
                    label,
                    TextStyle {
                        font_family: look.font_key().to_string(),
                        font_size: 11.5,
                        color: look.ink,
                        trimming: TextTrimming::CharacterEllipsis,
                        ..TextStyle::default()
                    },
                ))),
            );
        }

        // VPN lock chip
        if let Some(ref vpn) = self.vpn_name {
            let chip = scene.add_node(
                self.devices_panel,
                Style {
                    flex_direction: FlexDirection::Row,
                    align_items: AlignItems::CENTER,
                    margin: chip_margin,
                    ..Default::default()
                },
                NodeKind::Container {
                    bg: None,
                    border: None,
                    radii: [0.0; 4],
                    shadow: None,
                },
            );
            scene.add_node(
                chip,
                Style {
                    margin: taffy::Rect {
                        left: length(0.0),
                        top: length(0.0),
                        right: length(5.0),
                        bottom: length(0.0),
                    },
                    ..Default::default()
                },
                NodeKind::Icon {
                    codepoint: '\u{E72E}',
                    size: 12.0,
                    color: GREEN,
                },
            );
            scene.add_node(
                chip,
                Style::default(),
                NodeKind::Text(Box::new(holm_ui::TextNodeData::new(
                    vpn.clone(),
                    TextStyle {
                        font_family: look.font_key().to_string(),
                        font_size: 11.5,
                        color: GREEN,
                        ..TextStyle::default()
                    },
                ))),
            );
        }

        let _ = DeviceGlyphs::OTHER;
    }

    /// The Bluetooth button (while the radio is known) and the output button (with two or more
    /// outputs), each opening its menu (`RefreshOutputButtons`, `ShowBluetoothState`, `RefreshOutput`).
    pub fn refresh_output_buttons(&mut self, scene: &mut Scene, look: &Look) {
        let current = self
            .outputs
            .iter()
            .find(|o| self.current_output.as_deref() == Some(o.id.as_str()));
        let key = OutputsSnapshotKey {
            outputs: self
                .outputs
                .iter()
                .map(|o| (o.id.clone(), o.glyph.clone()))
                .collect(),
            current_id: self.current_output.clone(),
            current_name: current.map(|o| o.name.clone()),
            radio_on: self.radio_on,
            ink: look.ink.0,
        };
        {
            let mut prev = self.last_outputs_key.lock().unwrap_or_else(|e| e.into_inner());
            if prev.as_ref() == Some(&key) {
                return;
            }
            *prev = Some(key);
        }
        clear_children(scene, self.output_buttons_panel);
        self.bluetooth_btn_node = None;
        self.output_btn_node = None;
        let show_output = self.outputs.len() > 1;
        scene.set_visible(self.output_buttons_panel, show_output || self.radio_on.is_some());
        if let Some(on) = self.radio_on {
            let tip = if on {
                "Bluetooth".to_string()
            } else {
                crate::l10n::L10n::t("Bluetooth is off")
            };
            let node = self.add_menu_button(
                scene,
                look,
                BLUETOOTH_GLYPH,
                (!on).then_some(look.faint_notch),
                &tip,
                HomeEvent::OpenBluetoothMenu,
            );
            self.bluetooth_btn_node = Some(node);
        }
        if show_output {
            let glyph = current
                .and_then(|o| o.glyph.chars().next())
                .unwrap_or('\u{E7F5}');
            let tip = current.map(|o| o.name.clone()).unwrap_or_default();
            let node = self.add_menu_button(scene, look, glyph, None, &tip, HomeEvent::OpenOutputMenu);
            self.output_btn_node = Some(node);
        }
    }

    fn add_menu_button(
        &self,
        scene: &mut Scene,
        look: &Look,
        glyph: char,
        ink: Option<Color32>,
        tip: &str,
        event: HomeEvent,
    ) -> NodeId {
        let btn = NotchButton::default_round(look, NotchButtonContent::Icon(glyph, 13.0));
        if let Some(ink) = ink {
            btn.set_ink(ink);
        }
        let pe = Arc::clone(&self.pending_events);
        btn.set_on_click(Some(Arc::new(move || {
            pe.lock()
                .unwrap_or_else(|e| e.into_inner())
                .push(event.clone());
        })));
        let nid = scene.add_node(
            self.output_buttons_panel,
            Style {
                size: Size {
                    width: length(26.0),
                    height: length(26.0),
                },
                margin: taffy::Rect {
                    left: length(2.0),
                    top: length(0.0),
                    right: length(0.0),
                    bottom: length(0.0),
                },
                ..Default::default()
            },
            NodeKind::Custom(Box::new(btn.clone())),
        );
        wire_notch_button(scene, nid, &btn);
        scene.set_tooltip(nid, Some(tip));
        nid
    }

    pub fn on_volume_changed(
        &mut self,
        scene: &mut Scene,
        look: &Look,
        level: f32,
        muted: bool,
        accent: Color32,
    ) {
        self.volume_level = level.clamp(0.0, 1.0);
        self.volume_muted = muted;
        let fill = Brush::Solid(accent);
        let glyph = volume_glyph(self.volume_level, muted);
        set_icon(scene, self.vol_icon, glyph, look.dim_notch);
        if !self.vol_slider.is_dragging() {
            self.vol_slider
                .set_value(if muted { 0.0 } else { self.volume_level as f64 });
        }
        self.vol_slider.set_fill(fill.clone());
        scene.mark_dirty(self.vol_slider_node, DirtyFlags::PAINT);

        set_icon(scene, self.exp_vol_icon, glyph, look.ink);
        self.exp_vol_slider
            .set_value(if muted { 0.0 } else { self.volume_level as f64 });
        self.exp_vol_slider.set_fill(fill);
        scene.mark_dirty(self.exp_vol_slider_node, DirtyFlags::PAINT);
        let txt = if muted {
            "Muted".to_string()
        } else {
            format!("{}%", (self.volume_level * 100.0).round() as i32)
        };
        scene.set_text(self.exp_vol_text, txt);
    }

    pub fn show_shelf(&self, scene: &mut Scene, settings: &AppSettings, look: &Look) {
        let key = ShelfSnapshotKey {
            shelf: settings.shelf.clone(),
            ink: look.ink.0,
            instrument: look.instrument,
            font_key: look.font_key().to_string(),
        };
        let expects_children = !settings.shelf.is_empty();
        let row_empty = scene
            .nodes
            .get(self.shelf_row)
            .is_some_and(|n| n.children.is_empty());
        {
            let mut prev = self.last_shelf_key.lock().unwrap_or_else(|e| e.into_inner());
            if prev.as_ref() == Some(&key) && (!expects_children || !row_empty) {
                scene.set_visible(self.shelf_row, expects_children);
                scene.set_visible(self.shelf_header, expects_children);
                return;
            }
            *prev = Some(key);
        }
        clear_children(scene, self.shelf_row);
        scene.set_visible(self.shelf_header, !settings.shelf.is_empty());
        if settings.shelf.is_empty() {
            scene.set_visible(self.shelf_row, false);
            return;
        }
        scene.set_visible(self.shelf_row, true);
        scene.set_text(self.shelf_title, shelf_title(settings.shelf.len()));
        // Dragging the title takes every file (`NotchWindow.Shelf.cs`); rewired with the list.
        if let Some(n) = scene.nodes.get_mut(self.shelf_title) {
            n.handlers.on_pointer_down = None;
            n.handlers.on_pointer_up = None;
            n.handlers.on_pointer_move = None;
        }
        wire_shelf_drag(scene, self.shelf_title, None, settings.shelf.clone(), &self.pending_events);
        let (shown, more) = shelf_shown(&settings.shelf);
        for path in shown {
            let name = Shelf::display_name(path);
            let is_dir = std::path::Path::new(path).is_dir();
            let chip = scene.add_node(
                self.shelf_row,
                Style {
                    flex_direction: FlexDirection::Row,
                    align_items: AlignItems::CENTER,
                    padding: taffy::Rect {
                        left: length(8.0),
                        top: length(4.0),
                        right: length(6.0),
                        bottom: length(4.0),
                    },
                    ..Default::default()
                },
                NodeKind::Container {
                    bg: Some(Brush::Solid(look.ink_a(0x1A))),
                    border: None,
                    radii: [look.pick(3.0, 10.0); 4],
                    shadow: None,
                },
            );
            scene.add_node(
                chip,
                Style {
                    margin: taffy::Rect {
                        left: length(0.0),
                        top: length(0.0),
                        right: length(5.0),
                        bottom: length(0.0),
                    },
                    ..Default::default()
                },
                NodeKind::Icon {
                    codepoint: if is_dir { '\u{E8B7}' } else { '\u{E8A5}' },
                    size: 12.0,
                    color: SHELF_GRAY,
                },
            );
            let open_btn = NotchButton::row(look, NotchButtonContent::Label(name));
            {
                let pe = Arc::clone(&self.pending_events);
                let p = path.clone();
                open_btn.set_on_click(Some(Arc::new(move || {
                    pe.lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .push(HomeEvent::ShelfOpenPath(p.clone()));
                })));
            }
            let ob = scene.add_node(
                chip,
                Style {
                    max_size: Size {
                        width: length(130.0),
                        height: auto(),
                    },
                    ..Default::default()
                },
                NodeKind::Custom(Box::new(open_btn.clone())),
            );
            wire_notch_button(scene, ob, &open_btn);
            wire_shelf_drag(scene, ob, Some(open_btn.clone()), vec![path.clone()], &self.pending_events);

            let rm_btn = NotchButton::default_round(look, NotchButtonContent::Icon('\u{E711}', 10.0));
            {
                let pe = Arc::clone(&self.pending_events);
                let p = path.clone();
                rm_btn.set_on_click(Some(Arc::new(move || {
                    pe.lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .push(HomeEvent::ShelfRemovePath(p.clone()));
                })));
            }
            let rb = scene.add_node(
                chip,
                Style {
                    size: Size {
                        width: length(18.0),
                        height: length(18.0),
                    },
                    margin: taffy::Rect {
                        left: length(3.0),
                        top: length(0.0),
                        right: length(0.0),
                        bottom: length(0.0),
                    },
                    ..Default::default()
                },
                NodeKind::Custom(Box::new(rm_btn.clone())),
            );
            wire_notch_button(scene, rb, &rm_btn);
        }
        if more > 0 {
            scene.add_node(
                self.shelf_row,
                Style {
                    align_self: Some(AlignSelf::CENTER),
                    margin: taffy::Rect {
                        left: length(2.0),
                        top: length(0.0),
                        right: length(0.0),
                        bottom: length(0.0),
                    },
                    ..Default::default()
                },
                NodeKind::Text(Box::new(holm_ui::TextNodeData::new(
                    format!("+{more}"),
                    TextStyle {
                        font_family: look.font_key().to_string(),
                        font_size: 12.0,
                        color: look.dim_notch,
                        ..TextStyle::default()
                    },
                ))),
            );
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn update_focumon_ui(
        &self,
        scene: &mut Scene,
        look: &Look,
        compact_focumon_node: NodeId,
        compact_focumon_time_node: NodeId,
        compact_focumon_fallback_text: NodeId,
        compact_focumon_img: NodeId,
        compact_focumon_candle: NodeId,
        now_utc: Timestamp,
    ) {
        // The chip shows while Focumon reports, idle too; the time while there is one
        // (`RefreshFocumon`).
        let Some(f) = self.focumon.as_ref().filter(|f| !f.is_stale(now_utc)) else {
            scene.set_visible(self.focumon_chip, false);
            scene.set_visible(compact_focumon_node, false);
            return;
        };
        let time = f.clock(now_utc).map(holm_core::system::focumon::Focumon::format);
        let color = if f.phase == FocumonPhase::Break {
            TIMER_ORANGE
        } else {
            look.ink
        };
        let sprite = self
            .focumon_sprite
            .as_ref()
            .filter(|(url, _)| f.image_url.as_deref() == Some(url.as_str()))
            .map(|(_, id)| *id);
        let initial = if sprite.is_some() {
            String::new()
        } else {
            f.monster.chars().next().map(|c| c.to_uppercase().to_string()).unwrap_or_default()
        };
        let name = if f.monster.is_empty() { "Focumon" } else { f.monster.as_str() };
        let candle = self.focumon_candle && f.phase == FocumonPhase::Focus;

        let parts = [
            (self.focumon_chip_time, self.focumon_chip_initial, self.focumon_chip_img, self.focumon_chip_candle),
            (self.focumon_timer_text, self.focumon_fallback_text, self.focumon_sprite_img, self.focumon_closed_candle),
            (compact_focumon_time_node, compact_focumon_fallback_text, compact_focumon_img, compact_focumon_candle),
        ];
        for (time_node, initial_node, img_node, candle_node) in parts {
            scene.set_visible(time_node, time.is_some());
            if let Some(ref t) = time {
                scene.set_text(time_node, t.clone());
            }
            set_text_color(scene, time_node, color);
            scene.set_text(initial_node, initial.clone());
            scene.set_visible(img_node, sprite.is_some());
            if let Some(id) = sprite
                && let Some(n) = scene.nodes.get_mut(img_node)
                && let NodeKind::Image(ref mut img) = n.kind
                && img.texture != id
            {
                img.texture = id;
                scene.mark_dirty(img_node, DirtyFlags::PAINT);
            }
            scene.set_visible(candle_node, candle);
        }

        scene.set_visible(self.focumon_chip, true);
        let tip = match time {
            None => crate::l10n::L10n::format_str("{0} – click to open Focumon", &[name]),
            Some(_) => {
                let doing = if f.phase == FocumonPhase::Break {
                    "break"
                } else if f.counts_down {
                    "focusing"
                } else {
                    "focused for"
                };
                format!("{name}: {doing} – click to open Focumon")
            }
        };
        scene.set_tooltip(self.focumon_chip, Some(&tip));

        // Beside the music only during a live focus or break.
        scene.set_visible(compact_focumon_node, f.phase != FocumonPhase::Idle);
    }
}

pub struct BigClockFlags {
    pub toggle_cust: Arc<AtomicBool>,
    pub toggle_pin: Arc<AtomicBool>,
    pub toggle_secs: Arc<AtomicBool>,
    pub toggle_date: Arc<AtomicBool>,
    pub toggle_media: Arc<AtomicBool>,
    pub cycle_style: Arc<AtomicBool>,
    pub pick_color: Arc<Mutex<Option<String>>>,
}

impl Default for BigClockFlags {
    fn default() -> Self {
        Self {
            toggle_cust: Arc::new(AtomicBool::new(false)),
            toggle_pin: Arc::new(AtomicBool::new(false)),
            toggle_secs: Arc::new(AtomicBool::new(false)),
            toggle_date: Arc::new(AtomicBool::new(false)),
            toggle_media: Arc::new(AtomicBool::new(false)),
            cycle_style: Arc::new(AtomicBool::new(false)),
            pick_color: Arc::new(Mutex::new(None)),
        }
    }
}

pub fn clock_color_value(
    key: &str,
    look: &Look,
    sky: Option<&SkyLook>,
    media: Option<&MediaInfo>,
) -> Color32 {
    match key {
        BigClock::COLOR_SKY => {
            if let Some(m) = media
                && m.art.is_some()
            {
                return m.accent;
            }
            if let Some(s) = sky {
                return Color32::from_argb(255, s.left.r, s.left.g, s.left.b);
            }
            look.ink
        }
        BigClock::COLOR_AMBER => TIMER_ORANGE,
        BigClock::COLOR_CYAN => Color32(0xFF64_D2FF),
        BigClock::COLOR_GREEN => GREEN,
        BigClock::COLOR_ROSE => Color32(0xFFFF_375F),
        _ => look.ink,
    }
}

pub fn volume_glyph(level: f32, muted: bool) -> char {
    if muted || level <= 0.001 {
        '\u{E74F}'
    } else if level < 0.33 {
        '\u{E993}'
    } else if level < 0.66 {
        '\u{E994}'
    } else {
        '\u{E995}'
    }
}

/// A hidden winter candle (`Candle()` in `NotchWindow.Timer.cs`): 14 × 16, shown on timers and
/// a Focumon focus while the Timer candle is on.
pub fn add_candle(scene: &mut Scene, parent: NodeId, look: &Look, margin_right: f32) -> NodeId {
    let node = scene.add_node(
        parent,
        Style {
            size: Size {
                width: length(holm_ui::WinterCandle::WIDTH),
                height: length(holm_ui::WinterCandle::HEIGHT),
            },
            margin: taffy::Rect {
                left: length(0.0),
                top: length(0.0),
                right: length(margin_right),
                bottom: length(0.0),
            },
            flex_shrink: 0.0,
            display: Display::None,
            ..Default::default()
        },
        NodeKind::Custom(Box::new(holm_ui::WinterCandle::new(look))),
    );
    if let Some(n) = scene.nodes.get_mut(node) {
        n.hit_test_visible = false;
        n.handlers.transparent_to_hit = true;
    }
    node
}

pub fn set_children_order(scene: &mut Scene, parent: NodeId, new_order: &[NodeId]) {
    let Some(p_node) = scene.nodes.get_mut(parent) else {
        return;
    };
    if p_node.children == new_order {
        return;
    }
    p_node.children = new_order.to_vec();
    let p_taffy = p_node.taffy_node;
    let taffy_children: Vec<taffy::NodeId> = new_order
        .iter()
        .filter_map(|&cid| scene.nodes.get(cid).map(|n| n.taffy_node))
        .collect();
    let _ = scene.taffy.set_children(p_taffy, &taffy_children);
    scene.mark_dirty(parent, DirtyFlags::LAYOUT | DirtyFlags::PAINT);
}

pub fn clear_children(scene: &mut Scene, parent: NodeId) {
    let children = scene
        .nodes
        .get(parent)
        .map(|n| n.children.clone())
        .unwrap_or_default();
    for c in children {
        scene.remove_node(c);
    }
}

pub fn set_vertical_margins(scene: &mut Scene, node: NodeId, top: f32, bottom: f32) {
    if let Some(n) = scene.nodes.get_mut(node) {
        let cur_t = match n.style.margin.top.expand() {
            taffy::ExpandedLengthPercentageAuto::Length(v) => v,
            _ => f32::NAN,
        };
        let cur_b = match n.style.margin.bottom.expand() {
            taffy::ExpandedLengthPercentageAuto::Length(v) => v,
            _ => f32::NAN,
        };
        if (cur_t - top).abs() > 1e-3 || (cur_b - bottom).abs() > 1e-3 {
            let mut st = n.style.clone();
            st.margin.top = length(top);
            st.margin.bottom = length(bottom);
            scene.set_style(node, st);
        }
    }
}

pub fn set_icon(scene: &mut Scene, node_id: NodeId, codepoint: char, color: Color32) {
    if let Some(n) = scene.nodes.get_mut(node_id)
        && let NodeKind::Icon {
            codepoint: ref mut cp,
            color: ref mut c,
            ..
        } = n.kind
        && (*cp != codepoint || *c != color)
    {
        *cp = codepoint;
        *c = color;
        scene.mark_dirty(node_id, DirtyFlags::PAINT);
    }
}

fn mix_rgb(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let mix = |ca: u8, cb: u8| -> u8 {
        ((ca as f32) + ((cb as f32) - (ca as f32)) * t)
            .round()
            .clamp(0.0, 255.0) as u8
    };
    Color32::from_argb(255, mix(a.r(), b.r()), mix(a.g(), b.g()), mix(a.b(), b.b()))
}

fn short_weekday(w: jiff::civil::Weekday) -> &'static str {
    match w {
        jiff::civil::Weekday::Monday => "Mon",
        jiff::civil::Weekday::Tuesday => "Tue",
        jiff::civil::Weekday::Wednesday => "Wed",
        jiff::civil::Weekday::Thursday => "Thu",
        jiff::civil::Weekday::Friday => "Fri",
        jiff::civil::Weekday::Saturday => "Sat",
        jiff::civil::Weekday::Sunday => "Sun",
    }
}

fn short_month_day(dt: jiff::civil::DateTime) -> String {
    let m = match dt.month() {
        1 => "Jan",
        2 => "Feb",
        3 => "Mar",
        4 => "Apr",
        5 => "May",
        6 => "Jun",
        7 => "Jul",
        8 => "Aug",
        9 => "Sep",
        10 => "Oct",
        11 => "Nov",
        _ => "Dec",
    };
    format!("{m} {}", dt.day())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_weather_line_says_what_the_lookup_is_doing() {
        let _guard = crate::l10n::TEST_L10N_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let idle = WeatherStatus::default();
        assert_eq!(weather_status_label(idle, false), "+ Weather");
        let tried = WeatherStatus { location_attempted: true, ..idle };
        assert_eq!(weather_status_label(tried, false), "Choose weather city");
        let locating = WeatherStatus { locating: true, ..tried };
        assert_eq!(weather_status_label(locating, true), "Finding approximate location…");
        let fetching = WeatherStatus { fetching: true, ..idle };
        assert_eq!(weather_status_label(fetching, true), "Loading weather…");
        assert_eq!(weather_status_label(idle, true), "Weather unavailable · will retry");
    }

    #[test]
    fn the_shelf_shows_the_newest_eight_and_counts_the_rest() {
        let _guard = crate::l10n::TEST_L10N_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let shelf: Vec<String> = (1..=10).map(|i| i.to_string()).collect();
        let (shown, more) = shelf_shown(&shelf);
        let shown: Vec<&str> = shown.map(String::as_str).collect();
        assert_eq!(shown, ["10", "9", "8", "7", "6", "5", "4", "3"]);
        assert_eq!(more, 2);
        assert_eq!(shelf_title(1), "Shelf · 1 item");
        assert_eq!(shelf_title(10), "Shelf · 10 items");
    }
}

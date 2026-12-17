//! 9-entry toolbar (`HomeLayout::tool_order`, Classic vs Instrument), 7 inline pages
//! (`Notes`, `Reminders`, `Calculator`, `Clipboard`, `Mixer`, `Ai`, `Beam`),
//! `ColorPicker`/`Chats` triggers, and on-demand keyboard focus (`BeginTyping`/`EndTyping`).

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use holm_core::diag::Diag;
use holm_core::layout::HomeLayout;
use holm_core::settings::AppSettings;
use holm_core::system::app_volume_list::{AppVolume, AppVolumeList};
use holm_core::tools::calculator::Calculator;
use holm_core::tools::clipboard::{ClipEntry, ClipboardHistory};
use holm_core::tools::notepad::Notepad;
use holm_core::tools::reminders::{ReminderList, ReminderParser};
use holm_platform::{AppVolumePlatform, ClipPrivacy, IdentityPlatform, PlatformServices, Subscription};
use holm_ui::display_list::{Brush, Color32, DisplayCommand, LineCap, Rect};
use holm_ui::text::{TextStyle, TextTrimming};
use holm_ui::{
    AiMarks, BorderStyle, CustomControl, DirtyFlags, HubTheme, Look, MiniSlider, MotionScheduler,
    NodeId, NodeKind, NotchButton, NotchButtonContent, PrismGlass, Scene, ScrollData, SurfaceRole,
    TextInputState, TextureId, TextureStore, UiEngine,
};
use jiff::Timestamp;
use jiff::tz::TimeZone;
use taffy::prelude::*;

use crate::host::{HostClipboard, HostSession};
use crate::l10n::L10n;
use crate::state::{ActiveTool, AppState, SharingHooks, timers};
use crate::windows::notch::ai_wings::{AiWingsController, wire_notch_button};
use crate::windows::notch::calculator::CalculatorKeypadController;
use crate::windows::notch::home::{clear_children, set_icon};
use crate::windows::notch::motion::NotchMotion;
use crate::windows::notch::search::SearchController;
use crate::windows::notch::totp::{TOTP_GLYPH, TotpController};
use crate::windows::notch::verity::reparent_node;

#[derive(Debug, Clone)]
pub enum ToolAction {
    ToggleTool(ActiveTool),
    OpenChat,
    OpenSettings,
    OpenColorPicker,
    FocusTyping(NodeId),
    NotesChanged(String),
    ReminderInputChanged(String),
    ReminderSubmit(String),
    ReminderDelete(String),
    CalcInputChanged(String),
    CalcCopyResult,
    ClipRestore(String),
    ClipRemove(String),
    ClipClearAll,
    MixerToggleMute(String),
    MixerSetVolume(String, f32),
    BeamPickFiles,
    BeamReceivePhone,
    BeamReceiveCode,
}

#[derive(Clone)]
struct DashedDropZone {
    stroke: Color32,
    width: f32,
    radius: f32,
}

impl DashedDropZone {
    const DASH: f32 = 4.0;
    const STEP: f32 = 7.0;

    fn draw_dashed_h(
        &self,
        list: &mut holm_ui::DisplayList,
        y: f32,
        sx: f32,
        ex: f32,
    ) {
        let brush = Brush::Solid(self.stroke);
        let mut x = sx;
        while x < ex {
            let seg_end = (x + Self::DASH).min(ex);
            list.push(DisplayCommand::DrawLine {
                p0: [x, y],
                p1: [seg_end, y],
                brush: brush.clone(),
                width: self.width,
                cap: LineCap::Butt,
            });
            x += Self::STEP;
        }
    }

    fn draw_dashed_v(
        &self,
        list: &mut holm_ui::DisplayList,
        x: f32,
        sy: f32,
        ey: f32,
    ) {
        let brush = Brush::Solid(self.stroke);
        let mut y = sy;
        while y < ey {
            let seg_end = (y + Self::DASH).min(ey);
            list.push(DisplayCommand::DrawLine {
                p0: [x, y],
                p1: [x, seg_end],
                brush: brush.clone(),
                width: self.width,
                cap: LineCap::Butt,
            });
            y += Self::STEP;
        }
    }
}

impl CustomControl for DashedDropZone {
    fn measure(
        &self,
        known: taffy::Size<Option<f32>>,
        _available: taffy::Size<AvailableSpace>,
        _text: &mut holm_ui::TextEngine,
    ) -> taffy::Size<f32> {
        taffy::Size {
            width: known.width.unwrap_or(0.0),
            height: known.height.unwrap_or(80.0),
        }
    }

    fn paint(
        &self,
        bounds: Rect,
        list: &mut holm_ui::DisplayList,
        _text: &mut holm_ui::TextEngine,
    ) {
        if bounds.width <= 2.0 || bounds.height <= 2.0 {
            return;
        }
        let brush = Brush::Solid(self.stroke);
        let inset = self.width * 0.5;
        let x0 = bounds.x + inset;
        let y0 = bounds.y + inset;
        let x1 = bounds.right() - inset;
        let y1 = bounds.bottom() - inset;
        let r = self
            .radius
            .min((x1 - x0) * 0.5)
            .min((y1 - y0) * 0.5)
            .max(0.0);

        self.draw_dashed_h(list, y0, x0 + r, x1 - r);
        self.draw_dashed_h(list, y1, x0 + r, x1 - r);
        self.draw_dashed_v(list, x0, y0 + r, y1 - r);
        self.draw_dashed_v(list, x1, y0 + r, y1 - r);

        if r > 0.5 {
            // Corner arcs rendered with short dashed segments
            for (cx, cy, start_deg) in [
                (x0 + r, y0 + r, 180.0f32),
                (x1 - r, y0 + r, 270.0f32),
                (x1 - r, y1 - r, 0.0f32),
                (x0 + r, y1 - r, 90.0f32),
            ] {
                let a0 = start_deg.to_radians();
                let a1 = (start_deg + 45.0).to_radians();
                let a2 = (start_deg + 90.0).to_radians();
                list.push(DisplayCommand::DrawLine {
                    p0: [cx + r * a0.cos(), cy + r * a0.sin()],
                    p1: [cx + r * a1.cos(), cy + r * a1.sin()],
                    brush: brush.clone(),
                    width: self.width,
                    cap: LineCap::Round,
                });
                let _ = a2;
            }
        }
    }
}

#[derive(Clone)]
struct BeamDropZoneControl {
    button: NotchButton,
    dashed: DashedDropZone,
}

impl CustomControl for BeamDropZoneControl {
    fn measure(
        &self,
        known: taffy::Size<Option<f32>>,
        available: taffy::Size<AvailableSpace>,
        text: &mut holm_ui::TextEngine,
    ) -> taffy::Size<f32> {
        self.button.measure(known, available, text)
    }

    fn paint(
        &self,
        bounds: Rect,
        list: &mut holm_ui::DisplayList,
        text: &mut holm_ui::TextEngine,
    ) {
        self.button.paint(bounds, list, text);
        self.dashed.paint(bounds, list, text);
    }

    fn needs_frames(&self) -> bool {
        self.button.needs_frames()
    }
}

#[derive(Clone)]
struct AiDialIcon {
    color: Color32,
}

impl CustomControl for AiDialIcon {
    fn measure(
        &self,
        known: taffy::Size<Option<f32>>,
        _available: taffy::Size<AvailableSpace>,
        _text: &mut holm_ui::TextEngine,
    ) -> taffy::Size<f32> {
        taffy::Size {
            width: known.width.unwrap_or(14.0),
            height: known.height.unwrap_or(14.0),
        }
    }

    fn paint(
        &self,
        bounds: Rect,
        list: &mut holm_ui::DisplayList,
        _text: &mut holm_ui::TextEngine,
    ) {
        AiMarks::paint(
            holm_core::system::ai_usage::AiTool::ClaudeCode,
            bounds,
            Some(self.color),
            list,
        );
    }
}

pub struct ToolsController {
    pub active_tool: ActiveTool,
    pub tool_bar_host: NodeId,
    pub tool_row_instrument_slot: NodeId,
    pub tool_bar: NodeId,
    pub tool_page_host: NodeId,
    pub tool_buttons: Vec<(String, NodeId, NotchButton)>,
    pub own_row_placed: Option<bool>,

    // 7 page roots
    pub notes_page: NodeId,
    pub notes_input: NodeId,
    pub reminders_page: NodeId,
    pub reminders_input: NodeId,
    pub reminders_hint: NodeId,
    pub reminders_scroll: NodeId,
    pub reminders: ReminderList,
    pub last_reminder_remove_s: f64,
    /// The text of the reminder whose card shows, for its "+10 min".
    pub due_reminder: Option<String>,

    pub calc_page: NodeId,
    pub calc_typed_box: NodeId,
    pub calc_input: NodeId,
    pub calc_result_btn: NotchButton,
    pub calc_result_node: NodeId,
    pub calc_result_text: NodeId,
    pub calc_hint: NodeId,
    pub calc_result: Option<String>,
    pub calc_extra: CalculatorKeypadController,

    pub search: SearchController,
    pub totp: TotpController,

    pub clip_page: NodeId,
    pub clip_clear_btn: NotchButton,
    pub clip_empty: NodeId,
    pub clip_scroll: NodeId,
    pub clip_hint: NodeId,
    pub clips: ClipboardHistory,
    pub restoring_key: Option<String>,
    pub clip_thumbs: HashMap<String, TextureId>,
    pub clip_temp_dir: Option<PathBuf>,

    pub mixer_page: NodeId,
    pub mixer_empty: NodeId,
    pub mixer_list: NodeId,
    pub mixer_open: bool,
    /// A slider is held: the list isn't rebuilt under it (`_mixerDragging`).
    pub mixer_dragging: Arc<AtomicBool>,
    /// Each app's icon, looked up once (`_mixerIcons`).
    mixer_icons: HashMap<String, Option<TextureId>>,
    pub mixer_rows: Vec<AppVolume>,
    pub mixer_sub: Option<Subscription>,
    pub mixer_dirty: Arc<AtomicBool>,

    pub ai_page: NodeId,
    pub beam_page: NodeId,
    pub beam_custom_host: NodeId,

    pub picking_color: bool,
    pending_actions: Arc<Mutex<Vec<ToolAction>>>,
}

impl ToolsController {
    #[allow(clippy::too_many_arguments)]
    pub fn build(
        scene: &mut Scene,
        tool_bar_host: NodeId,
        tool_row_instrument_slot: NodeId,
        tool_page_host: NodeId,
        look: &Look,
        settings: &AppSettings,
    ) -> Self {
        let pending_actions = Arc::new(Mutex::new(Vec::new()));

        let tool_bar = scene.add_node(
            tool_bar_host,
            Style {
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::CENTER,
                justify_content: JustifyContent::CENTER,
                ..Default::default()
            },
            NodeKind::Container {
                bg: if look.prism && !look.instrument {
                    Some(PrismGlass::floating_surface(
                        look.current.card_color(),
                        look.current.ink,
                    ))
                } else {
                    None
                },
                border: if look.aero && !look.instrument {
                    Some(BorderStyle {
                        brush: Brush::Solid(Color32(look.current.window_edge_color())),
                        width: 1.0,
                    })
                } else {
                    None
                },
                radii: if look.prism && !look.instrument {
                    [17.0; 4]
                } else {
                    [0.0; 4]
                },
                shadow: None,
            },
        );

        let make_page = |scene: &mut Scene| -> NodeId {
            scene.add_node(
                tool_page_host,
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
            )
        };

        // 1. Notes page
        let notes_page = make_page(scene);
        add_page_title(scene, notes_page, look, "Notes");
        let notes_input = scene.add_node(
            notes_page,
            Style {
                size: Size {
                    width: percent(1.0),
                    height: auto(),
                },
                min_size: Size {
                    width: auto(),
                    height: length(96.0),
                },
                max_size: Size {
                    width: auto(),
                    height: length(170.0),
                },
                padding: taffy::Rect {
                    left: length(10.0),
                    top: length(8.0),
                    right: length(10.0),
                    bottom: length(8.0),
                },
                ..Default::default()
            },
            NodeKind::TextInput(TextInputState {
                text: Notepad::clamp(&settings.note_text).to_string(),
                placeholder: "Jot something down…".to_string(),
                multiline: true,
                max_length: Some(Notepad::MAX_LENGTH),
                style: TextStyle {
                    font_family: look.font_key().to_string(),
                    font_size: 13.0,
                    color: look.ink,
                    ..TextStyle::default()
                },
                caret_color: Some(look.accent),
                ..Default::default()
            }),
        );
        {
            let pa = Arc::clone(&pending_actions);
            let pa_focus = Arc::clone(&pending_actions);
            if let Some(n) = scene.nodes.get_mut(notes_input) {
                n.handlers.on_pointer_down = Some(Arc::new(move |_, _| {
                    pa_focus
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .push(ToolAction::FocusTyping(notes_input));
                }));
                n.handlers.on_change = Some(Arc::new(move |_, txt| {
                    pa.lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .push(ToolAction::NotesChanged(txt.to_string()));
                }));
            }
        }

        // 2. Reminders page
        let reminders_page = make_page(scene);
        add_page_title(scene, reminders_page, look, "Reminders");
        let reminders_input = scene.add_node(
            reminders_page,
            Style {
                size: Size {
                    width: percent(1.0),
                    height: length(32.0),
                },
                padding: taffy::Rect {
                    left: length(10.0),
                    top: length(6.0),
                    right: length(10.0),
                    bottom: length(6.0),
                },
                margin: taffy::Rect {
                    left: length(0.0),
                    top: length(0.0),
                    right: length(0.0),
                    bottom: length(4.0),
                },
                ..Default::default()
            },
            NodeKind::TextInput(TextInputState {
                placeholder: "20 min laundry, 14:30 dentist…".to_string(),
                multiline: false,
                submit_on_enter: true,
                max_length: Some(ReminderParser::MAX_INPUT_LEN),
                style: TextStyle {
                    font_family: look.font_key().to_string(),
                    font_size: 13.0,
                    color: look.ink,
                    ..TextStyle::default()
                },
                caret_color: Some(look.accent),
                ..Default::default()
            }),
        );
        {
            let pa_ch = Arc::clone(&pending_actions);
            let pa_sub = Arc::clone(&pending_actions);
            let pa_focus = Arc::clone(&pending_actions);
            if let Some(n) = scene.nodes.get_mut(reminders_input) {
                n.handlers.on_pointer_down = Some(Arc::new(move |_, _| {
                    pa_focus
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .push(ToolAction::FocusTyping(reminders_input));
                }));
                n.handlers.on_change = Some(Arc::new(move |_, txt| {
                    pa_ch
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .push(ToolAction::ReminderInputChanged(txt.to_string()));
                }));
                n.handlers.on_submit = Some(Arc::new(move |_, txt| {
                    pa_sub
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .push(ToolAction::ReminderSubmit(txt.to_string()));
                }));
            }
        }
        let reminders_hint = scene.add_node(
            reminders_page,
            Style {
                margin: taffy::Rect {
                    left: length(2.0),
                    top: length(0.0),
                    right: length(0.0),
                    bottom: length(6.0),
                },
                ..Default::default()
            },
            NodeKind::Text(Box::new(holm_ui::TextNodeData::new(
                "Type a time and what to remember",
                TextStyle {
                    font_family: look.font_key().to_string(),
                    font_size: 11.0,
                    color: look.dim_notch,
                    ..TextStyle::default()
                },
            ))),
        );
        let reminders_scroll = scene.add_node(
            reminders_page,
            Style {
                flex_direction: FlexDirection::Column,
                size: Size {
                    width: percent(1.0),
                    height: auto(),
                },
                max_size: Size {
                    width: auto(),
                    height: length(168.0),
                },
                ..Default::default()
            },
            NodeKind::ScrollView(ScrollData::default()),
        );

        // 3. Calculator page
        let calc_page = make_page(scene);
        add_page_title(scene, calc_page, look, "Calculator");
        let calc_typed_box = scene.add_node(
            calc_page,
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
        let calc_input = scene.add_node(
            calc_typed_box,
            Style {
                size: Size {
                    width: percent(1.0),
                    height: length(32.0),
                },
                padding: taffy::Rect {
                    left: length(10.0),
                    top: length(6.0),
                    right: length(10.0),
                    bottom: length(6.0),
                },
                margin: taffy::Rect {
                    left: length(0.0),
                    top: length(0.0),
                    right: length(0.0),
                    bottom: length(8.0),
                },
                ..Default::default()
            },
            NodeKind::TextInput(TextInputState {
                placeholder: "12,5 * 4 + sqrt(16)".to_string(),
                multiline: false,
                submit_on_enter: true,
                max_length: Some(Calculator::MAX_INPUT_LEN),
                style: TextStyle {
                    font_family: look.font_key().to_string(),
                    font_size: 13.0,
                    color: look.ink,
                    ..TextStyle::default()
                },
                caret_color: Some(look.accent),
                ..Default::default()
            }),
        );
        {
            let pa_ch = Arc::clone(&pending_actions);
            let pa_sub = Arc::clone(&pending_actions);
            let pa_focus = Arc::clone(&pending_actions);
            if let Some(n) = scene.nodes.get_mut(calc_input) {
                n.handlers.on_pointer_down = Some(Arc::new(move |_, _| {
                    pa_focus
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .push(ToolAction::FocusTyping(calc_input));
                }));
                n.handlers.on_change = Some(Arc::new(move |_, txt| {
                    pa_ch
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .push(ToolAction::CalcInputChanged(txt.to_string()));
                }));
                n.handlers.on_submit = Some(Arc::new(move |_, _| {
                    pa_sub
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .push(ToolAction::CalcCopyResult);
                }));
            }
        }
        let calc_result_btn = NotchButton::row(look, NotchButtonContent::None);
        {
            let pa = Arc::clone(&pending_actions);
            calc_result_btn.set_on_click(Some(Arc::new(move || {
                pa.lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push(ToolAction::CalcCopyResult);
            })));
        }
        let calc_result_node = scene.add_node(
            calc_typed_box,
            Style {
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
                ..Default::default()
            },
            NodeKind::Custom(Box::new(calc_result_btn.clone())),
        );
        wire_notch_button(scene, calc_result_node, &calc_result_btn);
        let calc_result_text = scene.add_node(
            calc_result_node,
            Style::default(),
            NodeKind::Text(Box::new(holm_ui::TextNodeData::new(
                "…",
                TextStyle {
                    font_family: look.font_key().to_string(),
                    font_size: 26.0,
                    weight: 600,
                    color: look.ink,
                    ..TextStyle::default()
                },
            ))),
        );
        if let Some(n) = scene.nodes.get_mut(calc_result_text) {
            n.handlers.transparent_to_hit = true;
        }
        let calc_extra =
            CalculatorKeypadController::build(scene, calc_page, calc_typed_box, look);
        let calc_hint = scene.add_node(
            calc_page,
            Style {
                margin: taffy::Rect {
                    left: length(2.0),
                    top: length(6.0),
                    right: length(0.0),
                    bottom: length(0.0),
                },
                ..Default::default()
            },
            NodeKind::Text(Box::new(holm_ui::TextNodeData::new(
                "Click result or press Enter to copy",
                TextStyle {
                    font_family: look.font_key().to_string(),
                    font_size: 11.0,
                    color: look.dim_notch,
                    ..TextStyle::default()
                },
            ))),
        );

        // 4. Clipboard page
        let clip_page = make_page(scene);
        let clip_head = scene.add_node(
            clip_page,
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
        scene.add_node(
            clip_head,
            Style::default(),
            NodeKind::Text(Box::new(holm_ui::TextNodeData::new(
                look.heading("Clipboard"),
                TextStyle {
                    font_family: look.font_key().to_string(),
                    font_size: 11.0,
                    color: look.dim_notch,
                    ..TextStyle::default()
                },
            ))),
        );
        let clip_clear_btn =
            NotchButton::default_round(look, NotchButtonContent::Icon('\u{E74D}', 12.0));
        {
            let pa = Arc::clone(&pending_actions);
            clip_clear_btn.set_on_click(Some(Arc::new(move || {
                pa.lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push(ToolAction::ClipClearAll);
            })));
        }
        let clip_clear_node = scene.add_node(
            clip_head,
            Style {
                size: Size {
                    width: length(24.0),
                    height: length(24.0),
                },
                ..Default::default()
            },
            NodeKind::Custom(Box::new(clip_clear_btn.clone())),
        );
        wire_notch_button(scene, clip_clear_node, &clip_clear_btn);
        let clip_empty = scene.add_node(
            clip_page,
            Style::default(),
            NodeKind::Text(Box::new(holm_ui::TextNodeData::new(
                "Nothing copied yet",
                TextStyle {
                    font_family: look.font_key().to_string(),
                    font_size: 12.0,
                    color: look.dim_notch,
                    ..TextStyle::default()
                },
            ))),
        );
        let clip_scroll = scene.add_node(
            clip_page,
            Style {
                flex_direction: FlexDirection::Column,
                size: Size {
                    width: percent(1.0),
                    height: auto(),
                },
                max_size: Size {
                    width: auto(),
                    height: length(236.0),
                },
                display: Display::None,
                ..Default::default()
            },
            NodeKind::ScrollView(ScrollData::default()),
        );
        let clip_hint = scene.add_node(
            clip_page,
            Style {
                margin: taffy::Rect {
                    left: length(0.0),
                    top: length(6.0),
                    right: length(0.0),
                    bottom: length(0.0),
                },
                ..Default::default()
            },
            NodeKind::Text(Box::new(holm_ui::TextNodeData::new(
                "Kept in memory only · passwords skipped",
                TextStyle {
                    font_family: look.font_key().to_string(),
                    font_size: 11.0,
                    color: look.faint_notch,
                    ..TextStyle::default()
                },
            ))),
        );

        // 5. Mixer page
        let mixer_page = make_page(scene);
        add_page_title(scene, mixer_page, look, "Volume per app");
        let mixer_empty = scene.add_node(
            mixer_page,
            Style::default(),
            NodeKind::Text(Box::new(holm_ui::TextNodeData::new(
                "No apps playing audio",
                TextStyle {
                    font_family: look.font_key().to_string(),
                    font_size: 12.0,
                    color: look.dim_notch,
                    ..TextStyle::default()
                },
            ))),
        );
        let mixer_list = scene.add_node(
            mixer_page,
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

        // 6. AI page
        let ai_page = make_page(scene);

        // 7. Beam page (`NotchWindow.BeamPage.cs`: 2 columns, no outer "Beam" title)
        let beam_page = make_page(scene);
        let beam_cols = scene.add_node(
            beam_page,
            Style {
                display: Display::Grid,
                grid_template_columns: vec![fr(1.0), length(10.0), fr(1.0)],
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

        // Send column (`Grid("Auto,*")`)
        let send_col = scene.add_node(
            beam_cols,
            Style {
                display: Display::Grid,
                grid_template_rows: vec![auto(), fr(1.0)],
                size: Size {
                    width: percent(1.0),
                    height: percent(1.0),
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
        add_page_title(scene, send_col, look, "Send");

        let send_btn = NotchButton::row(look, NotchButtonContent::None);
        {
            let pa = Arc::clone(&pending_actions);
            send_btn.set_on_click(Some(Arc::new(move || {
                pa.lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push(ToolAction::BeamPickFiles);
            })));
        }
        let drop_radius = look.pick(3.0, 14.0);
        let send_zone = scene.add_node(
            send_col,
            Style {
                flex_direction: FlexDirection::Column,
                justify_content: JustifyContent::CENTER,
                align_items: AlignItems::CENTER,
                min_size: Size {
                    width: length(0.0),
                    height: length(80.0),
                },
                size: Size {
                    width: percent(1.0),
                    height: percent(1.0),
                },
                padding: taffy::Rect {
                    left: length(12.0),
                    top: length(12.0),
                    right: length(12.0),
                    bottom: length(12.0),
                },
                ..Default::default()
            },
            NodeKind::Custom(Box::new(BeamDropZoneControl {
                button: send_btn.clone(),
                dashed: DashedDropZone {
                    stroke: look.ink_a(0x40),
                    width: 1.2,
                    radius: drop_radius,
                },
            })),
        );
        wire_notch_button(scene, send_zone, &send_btn);
        if let Some(n) = scene.nodes.get_mut(send_zone) {
            n.clip_to_bounds = true;
        }

        let send_text_row = scene.add_node(
            send_zone,
            Style {
                flex_direction: FlexDirection::Row,
                flex_wrap: FlexWrap::Wrap,
                justify_content: JustifyContent::CENTER,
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
        if let Some(n) = scene.nodes.get_mut(send_text_row) {
            n.handlers.transparent_to_hit = true;
        }
        let send_prefix = scene.add_node(
            send_text_row,
            Style::default(),
            NodeKind::Text(Box::new(holm_ui::TextNodeData::new(
                "Drag files here, or ",
                TextStyle {
                    font_family: look.font_key().to_string(),
                    font_size: 13.0,
                    color: look.dim_notch,
                    ..TextStyle::default()
                },
            ))),
        );
        let send_link = scene.add_node(
            send_text_row,
            Style::default(),
            NodeKind::Text(Box::new(holm_ui::TextNodeData::new(
                "click to upload.",
                TextStyle {
                    font_family: look.font_key().to_string(),
                    font_size: 13.0,
                    color: look.accent,
                    ..TextStyle::default()
                },
            ))),
        );
        for nid in [send_prefix, send_link] {
            if let Some(n) = scene.nodes.get_mut(nid) {
                n.handlers.transparent_to_hit = true;
            }
        }

        let _beam_gap = scene.add_node(
            beam_cols,
            Style::default(),
            NodeKind::Container {
                bg: None,
                border: None,
                radii: [0.0; 4],
                shadow: None,
            },
        );

        let receive_col = scene.add_node(
            beam_cols,
            Style {
                flex_direction: FlexDirection::Column,
                gap: Size {
                    width: length(0.0),
                    height: length(6.0),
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
        add_page_title(scene, receive_col, look, "Receive");

        let hub_theme = if look.aero {
            Some(HubTheme::from_look(look.clone()))
        } else {
            None
        };
        for (icon, icon_color, title, subtitle, act) in [
            (
                '\u{E8EA}',
                if look.aero {
                    look.accent
                } else {
                    Color32(0xFF5E_5CE6)
                },
                "From your phone",
                "iPhone or Android, with a QR code",
                ToolAction::BeamReceivePhone,
            ),
            (
                '\u{E8D7}',
                if look.aero {
                    look.accent
                } else {
                    look.dim_notch
                },
                "With a copied code",
                "Copy a friend's code, then click",
                ToolAction::BeamReceiveCode,
            ),
        ] {
            let b = NotchButton::row(look, NotchButtonContent::None);
            if let Some(ref th) = hub_theme {
                b.set_rest(th.action_surface.clone());
            }
            let pa = Arc::clone(&pending_actions);
            b.set_on_click(Some(Arc::new(move || {
                pa.lock().unwrap_or_else(|e| e.into_inner()).push(act.clone());
            })));
            let row = scene.add_node(
                receive_col,
                Style {
                    flex_direction: FlexDirection::Row,
                    align_items: AlignItems::CENTER,
                    padding: taffy::Rect {
                        left: length(10.0),
                        top: length(8.0),
                        right: length(10.0),
                        bottom: length(8.0),
                    },
                    ..Default::default()
                },
                NodeKind::Custom(Box::new(b.clone())),
            );
            wire_notch_button(scene, row, &b);
            if let Some(ref th) = hub_theme {
                let edge_wrap = scene.add_node(
                    row,
                    Style {
                        position: Position::Absolute,
                        inset: taffy::Rect {
                            left: length(0.0),
                            right: length(0.0),
                            top: length(0.0),
                            bottom: length(0.0),
                        },
                        ..Default::default()
                    },
                    NodeKind::Container {
                        bg: None,
                        border: Some(BorderStyle {
                            brush: Brush::Solid(th.edge),
                            width: 1.0,
                        }),
                        radii: [look.pick(3.0, 14.0); 4],
                        shadow: None,
                    },
                );
                if let Some(en) = scene.nodes.get_mut(edge_wrap) {
                    en.handlers.transparent_to_hit = true;
                }
            }
            let ic = scene.add_node(
                row,
                Style {
                    margin: taffy::Rect {
                        left: length(0.0),
                        top: length(0.0),
                        right: length(10.0),
                        bottom: length(0.0),
                    },
                    ..Default::default()
                },
                NodeKind::Icon {
                    codepoint: icon,
                    size: 14.0,
                    color: icon_color,
                },
            );
            if let Some(n) = scene.nodes.get_mut(ic) {
                n.handlers.transparent_to_hit = true;
            }
            let words = scene.add_node(
                row,
                Style {
                    flex_direction: FlexDirection::Column,
                    flex_grow: 1.0,
                    flex_shrink: 1.0,
                    min_size: Size {
                        width: length(0.0),
                        height: length(0.0),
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
            if let Some(n) = scene.nodes.get_mut(words) {
                n.handlers.transparent_to_hit = true;
            }
            let t_node = scene.add_node(
                words,
                Style::default(),
                NodeKind::Text(Box::new(holm_ui::TextNodeData::new(
                    title,
                    TextStyle {
                        font_family: look.font_key().to_string(),
                        font_size: 12.0,
                        weight: 600,
                        color: look.ink,
                        trimming: TextTrimming::CharacterEllipsis,
                        max_lines: Some(1),
                        ..TextStyle::default()
                    },
                ))),
            );
            let s_node = scene.add_node(
                words,
                Style::default(),
                NodeKind::Text(Box::new(holm_ui::TextNodeData::new(
                    subtitle,
                    TextStyle {
                        font_family: look.font_key().to_string(),
                        font_size: 11.0,
                        color: look.dim_notch,
                        trimming: TextTrimming::None,
                        ..TextStyle::default()
                    },
                ))),
            );
            for nid in [t_node, s_node] {
                if let Some(n) = scene.nodes.get_mut(nid) {
                    n.handlers.transparent_to_hit = true;
                }
            }
        }
        let beam_custom_host = scene.add_node(
            beam_page,
            Style {
                flex_direction: FlexDirection::Column,
                size: Size {
                    width: percent(1.0),
                    height: auto(),
                },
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

        let search = SearchController::build(scene, tool_page_host, look);
        let totp = TotpController::build(
            scene,
            tool_page_host,
            look,
            Diag::folder(),
            Arc::clone(&PlatformServices::none().identity),
        );
        ReminderParser::set_language(&L10n::current_code());
        let reminders = ReminderList::from_settings(&settings.reminder_list);

        let mut ctrl = Self {
            active_tool: ActiveTool::None,
            tool_bar_host,
            tool_row_instrument_slot,
            tool_bar,
            tool_page_host,
            tool_buttons: Vec::new(),
            own_row_placed: None,
            notes_page,
            notes_input,
            reminders_page,
            reminders_input,
            reminders_hint,
            reminders_scroll,
            reminders,
            last_reminder_remove_s: -10.0,
            due_reminder: None,
            calc_page,
            calc_typed_box,
            calc_input,
            calc_result_btn,
            calc_result_node,
            calc_result_text,
            calc_hint,
            calc_result: None,
            calc_extra,
            search,
            totp,
            clip_page,
            clip_clear_btn,
            clip_empty,
            clip_scroll,
            clip_hint,
            clips: ClipboardHistory::new(),
            restoring_key: None,
            clip_thumbs: HashMap::new(),
            clip_temp_dir: None,
            mixer_page,
            mixer_empty,
            mixer_list,
            mixer_open: false,
            mixer_dragging: Arc::new(AtomicBool::new(false)),
            mixer_icons: HashMap::new(),
            mixer_rows: Vec::new(),
            mixer_sub: None,
            mixer_dirty: Arc::new(AtomicBool::new(false)),
            ai_page,
            beam_page,
            beam_custom_host,
            picking_color: false,
            pending_actions,
        };
        ctrl.rebuild_toolbar(scene, look, settings, &HomeLayout::read(settings), false);
        ctrl
    }

    /// Replaces the default fallback TOTP seal with the active OS `IdentityPlatform`.
    pub fn init_totp(
        &mut self,
        scene: &mut Scene,
        look: &Look,
        storage_dir: PathBuf,
        identity: Arc<dyn IdentityPlatform>,
    ) {
        scene.remove_node(self.totp.page_node);
        self.totp = TotpController::build(scene, self.tool_page_host, look, storage_dir, identity);
    }

    pub fn drain_actions(&self) -> Vec<ToolAction> {
        let mut g = self
            .pending_actions
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        std::mem::take(&mut *g)
    }

    pub fn rebuild_toolbar(
        &mut self,
        scene: &mut Scene,
        look: &Look,
        settings: &AppSettings,
        layout: &HomeLayout,
        _has_ai_usage: bool,
    ) {
        clear_children(scene, self.tool_bar);
        self.tool_buttons.clear();

        let visible_tools: Vec<&String> = layout
            .tool_order
            .iter()
            .filter(|tool_id| match tool_id.as_str() {
                HomeLayout::NOTES => settings.notes && !layout.is_tool_hidden(tool_id),
                HomeLayout::REMINDERS => settings.reminders && !layout.is_tool_hidden(tool_id),
                HomeLayout::CALCULATOR => settings.calculator && !layout.is_tool_hidden(tool_id),
                HomeLayout::SEARCH => settings.web_search && !layout.is_tool_hidden(tool_id),
                HomeLayout::CHATS => !layout.is_tool_hidden(tool_id),
                HomeLayout::TOTP => settings.totp && !layout.is_tool_hidden(tool_id),
                HomeLayout::CLIPBOARD => {
                    settings.clipboard_history && !layout.is_tool_hidden(tool_id)
                }
                HomeLayout::MIXER => settings.app_volume && !layout.is_tool_hidden(tool_id),
                HomeLayout::AI => settings.ai_usage && !layout.is_tool_hidden(tool_id),
                HomeLayout::COLOR_PICKER => {
                    settings.color_picker && !layout.is_tool_hidden(tool_id)
                }
                HomeLayout::BEAM => settings.beam && !layout.is_tool_hidden(tool_id),
                HomeLayout::SETTINGS => !layout.is_tool_hidden(tool_id),
                _ => false,
            })
            .collect();
        let crowded = visible_tools.len() > 9;
        let very_crowded = visible_tools.len() > 10;

        for tool_id in visible_tools {
            let (glyph, word, action) = match tool_id.as_str() {
                HomeLayout::NOTES => ('\u{E70B}', "Notes", ToolAction::ToggleTool(ActiveTool::Notes)),
                HomeLayout::REMINDERS => (
                    '\u{EA8F}',
                    "Reminders",
                    ToolAction::ToggleTool(ActiveTool::Reminders),
                ),
                HomeLayout::CALCULATOR => (
                    '\u{E8EF}',
                    "Calc",
                    ToolAction::ToggleTool(ActiveTool::Calculator),
                ),
                HomeLayout::SEARCH => ('\u{E721}', "Search", ToolAction::ToggleTool(ActiveTool::Search)),
                HomeLayout::CHATS => ('\u{E8BD}', "Chats", ToolAction::OpenChat),
                HomeLayout::TOTP => (TOTP_GLYPH, "2FA", ToolAction::ToggleTool(ActiveTool::Totp)),
                HomeLayout::CLIPBOARD => (
                    '\u{E77F}',
                    "Clipboard",
                    ToolAction::ToggleTool(ActiveTool::Clipboard),
                ),
                HomeLayout::MIXER => ('\u{E8D6}', "Mixer", ToolAction::ToggleTool(ActiveTool::Mixer)),
                HomeLayout::AI => ('\u{E9D9}', "AI", ToolAction::ToggleTool(ActiveTool::Ai)),
                HomeLayout::COLOR_PICKER => ('\u{EF3C}', "Color", ToolAction::OpenColorPicker),
                HomeLayout::BEAM => ('\u{E724}', "Beam", ToolAction::ToggleTool(ActiveTool::Beam)),
                HomeLayout::SETTINGS => ('\u{E713}', "Settings", ToolAction::OpenSettings),
                _ => continue,
            };

            let btn = if look.instrument || tool_id == HomeLayout::AI {
                NotchButton::default_round(look, NotchButtonContent::None)
            } else {
                NotchButton::default_round(look, NotchButtonContent::Icon(glyph, 14.0))
            };
            let pa = Arc::clone(&self.pending_actions);
            btn.set_on_click(Some(Arc::new(move || {
                pa.lock().unwrap_or_else(|e| e.into_inner()).push(action.clone());
            })));

            let style = if look.instrument {
                let pad_h = if very_crowded {
                    1.0
                } else if crowded {
                    1.5
                } else {
                    2.5
                };
                let margin_h = if very_crowded {
                    0.25
                } else if crowded {
                    0.5
                } else {
                    1.0
                };
                Style {
                    size: Size {
                        width: auto(),
                        height: length(28.0),
                    },
                    padding: taffy::Rect {
                        left: length(pad_h),
                        top: length(0.0),
                        right: length(pad_h),
                        bottom: length(0.0),
                    },
                    margin: taffy::Rect {
                        left: length(margin_h),
                        top: length(0.0),
                        right: length(margin_h),
                        bottom: length(0.0),
                    },
                    justify_content: JustifyContent::CENTER,
                    align_items: AlignItems::CENTER,
                    flex_shrink: 0.0,
                    ..Default::default()
                }
            } else {
                let btn_size = if crowded { 28.0 } else { 32.0 };
                let margin_h = if crowded { 0.5 } else { 2.0 };
                Style {
                    size: Size {
                        width: length(btn_size),
                        height: length(btn_size),
                    },
                    margin: taffy::Rect {
                        left: length(margin_h),
                        top: length(0.0),
                        right: length(margin_h),
                        bottom: length(0.0),
                    },
                    justify_content: JustifyContent::CENTER,
                    align_items: AlignItems::CENTER,
                    flex_shrink: 0.0,
                    ..Default::default()
                }
            };

            let nid = scene.add_node(self.tool_bar, style, NodeKind::Custom(Box::new(btn.clone())));
            wire_notch_button(scene, nid, &btn);
            scene.set_tooltip(nid, Some(tool_tip(tool_id)));
            if look.instrument {
                let font_size = if very_crowded {
                    if look.current.caps { 8.5 } else { 9.2 }
                } else if crowded {
                    if look.current.caps { 9.2 } else { 10.0 }
                } else if look.current.caps {
                    10.0
                } else {
                    11.0
                };
                let text_node = scene.add_node(
                    nid,
                    Style::default(),
                    NodeKind::Text(Box::new(holm_ui::TextNodeData::new(
                        look.heading(word),
                        TextStyle {
                            font_family: look.font_key().to_string(),
                            font_size,
                            color: look.dim_notch,
                            ..TextStyle::default()
                        },
                    ))),
                );
                if let Some(n) = scene.nodes.get_mut(text_node) {
                    n.handlers.transparent_to_hit = true;
                }
            } else if tool_id == HomeLayout::AI {
                let dial = scene.add_node(
                    nid,
                    Style {
                        size: Size {
                            width: length(14.0),
                            height: length(14.0),
                        },
                        ..Default::default()
                    },
                    NodeKind::Custom(Box::new(AiDialIcon { color: look.ink })),
                );
                if let Some(n) = scene.nodes.get_mut(dial) {
                    n.handlers.transparent_to_hit = true;
                }
            }
            self.tool_buttons.push((tool_id.clone(), nid, btn));
        }
        self.own_row_placed = None;
        self.update_tool_button_highlights(look);
    }

    pub fn place_toolbar(&mut self, scene: &mut Scene, look: &Look, media_clock_visible: bool) {
        let own_row = look.instrument && media_clock_visible;
        if self.own_row_placed == Some(own_row) {
            return;
        }
        self.own_row_placed = Some(own_row);
        let target = if own_row {
            self.tool_row_instrument_slot
        } else {
            self.tool_bar_host
        };
        reparent_node(scene, self.tool_bar, target);
        scene.set_visible(self.tool_row_instrument_slot, own_row);
        if let Some(n) = scene.nodes.get(self.tool_bar_host) {
            let mut host_st = n.style.clone();
            host_st.justify_self = Some(if !own_row && look.instrument {
                AlignSelf::END
            } else {
                AlignSelf::CENTER
            });
            scene.set_style(self.tool_bar_host, host_st);
        }
        if let Some(n) = scene.nodes.get_mut(self.tool_bar) {
            let mut st = n.style.clone();
            if own_row {
                st.justify_content = JustifyContent::FLEX_START;
                st.margin = taffy::Rect {
                    left: length(-4.0),
                    top: length(10.0),
                    right: length(0.0),
                    bottom: length(0.0),
                };
            } else if look.instrument {
                st.justify_content = JustifyContent::FLEX_END;
                st.margin = taffy::Rect {
                    left: length(0.0),
                    top: length(0.0),
                    right: length(4.0),
                    bottom: length(0.0),
                };
            } else {
                st.justify_content = JustifyContent::CENTER;
                st.margin = taffy::Rect::zero();
            }
            scene.set_style(self.tool_bar, st);
        }
    }

    pub fn update_tool_button_highlights(&self, look: &Look) {
        let lit = Brush::Solid(look.ink_a(0x29));
        let off = Brush::Solid(Color32::TRANSPARENT);
        for (id, _, btn) in &self.tool_buttons {
            let is_active = self.active_tool.home_id() == Some(id.as_str());
            btn.set_rest(if is_active { lit.clone() } else { off.clone() });
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn show_tool(
        &mut self,
        engine: &mut UiEngine,
        state: &mut AppState,
        motion: &mut NotchMotion,
        platform: &PlatformServices,
        sharing: &mut dyn SharingHooks,
        ai_wings: &AiWingsController,
        session: &mut Option<&mut dyn HostSession>,
        tool: ActiveTool,
        now_utc: Timestamp,
        now_s: f64,
    ) {
        let next = if tool == self.active_tool {
            ActiveTool::None
        } else {
            tool
        };
        if next == self.active_tool && next == ActiveTool::None {
            return;
        }

        // Leaving mixer stops app volume subscription
        if self.active_tool == ActiveTool::Mixer && next != ActiveTool::Mixer {
            self.hide_mixer(platform);
        }
        if self.active_tool == ActiveTool::Totp && next != ActiveTool::Totp {
            engine
                .motion
                .set_timer_enabled(timers::TIMER_TOTP_1S, false, now_s);
        }
        // End typing when leaving current typing tool
        if self.active_tool != next {
            self.end_typing(engine, state);
        }

        self.active_tool = next;
        state.active_tool = next;
        self.update_tool_button_highlights(&state.look);

        let show_host = next.inline_page();
        if let Some(scene) = engine.scene_mut(SurfaceRole::OverlayNotch) {
            scene.set_visible(self.tool_page_host, show_host);
            scene.set_visible(self.notes_page, next == ActiveTool::Notes);
            scene.set_visible(self.reminders_page, next == ActiveTool::Reminders);
            scene.set_visible(self.calc_page, next == ActiveTool::Calculator);
            scene.set_visible(self.search.page_node, next == ActiveTool::Search);
            scene.set_visible(self.totp.page_node, next == ActiveTool::Totp);
            scene.set_visible(self.clip_page, next == ActiveTool::Clipboard);
            scene.set_visible(self.mixer_page, next == ActiveTool::Mixer);
            scene.set_visible(self.ai_page, next == ActiveTool::Ai);
            scene.set_visible(self.beam_page, next == ActiveTool::Beam);
        }

        match next {
            ActiveTool::Notes => {
                if let Some(scene) = engine.scene_mut(SurfaceRole::OverlayNotch)
                    && let Some(n) = scene.nodes.get_mut(self.notes_input)
                    && let NodeKind::TextInput(ref mut inp) = n.kind
                {
                    let clamped = Notepad::clamp(&state.settings.note_text).to_string();
                    if inp.text != clamped {
                        inp.text = clamped;
                        inp.caret_index = inp.text.len();
                        inp.cached_layout = None;
                        scene.mark_dirty(self.notes_input, DirtyFlags::LAYOUT | DirtyFlags::PAINT);
                    }
                }
                self.begin_typing(engine, state, session, self.notes_input, true);
            }
            ActiveTool::Reminders => {
                if let Some(scene) = engine.scene_mut(SurfaceRole::OverlayNotch) {
                    self.rebuild_reminder_rows(scene, &state.look, now_utc);
                }
                self.begin_typing(engine, state, session, self.reminders_input, true);
            }
            ActiveTool::Calculator => {
                let is_keypad = if let Some(scene) = engine.scene_mut(SurfaceRole::OverlayNotch) {
                    let (kp, kp_res) = self.calc_extra.sync_layout(
                        scene,
                        &state.look,
                        &state.settings,
                        self.calc_hint,
                    );
                    if kp {
                        self.calc_result = kp_res;
                    } else {
                        let typed = scene
                            .nodes
                            .get(self.calc_input)
                            .and_then(|n| match &n.kind {
                                NodeKind::TextInput(ti) => Some(ti.text.clone()),
                                _ => None,
                            })
                            .unwrap_or_default();
                        self.on_calc_input_changed(scene, &state.look, &typed);
                    }
                    kp
                } else {
                    state.settings.calculator_keypad
                };
                if is_keypad {
                    self.end_typing(engine, state);
                } else {
                    self.begin_typing(engine, state, session, self.calc_input, true);
                }
            }
            ActiveTool::Search => {
                if let Some(scene) = engine.scene_mut(SurfaceRole::OverlayNotch) {
                    self.search.show(scene, &state.look, &state.settings);
                }
                self.begin_typing(engine, state, session, self.search.input_node, true);
            }
            ActiveTool::Totp => {
                let now_ms = (now_s.max(0.0) * 1000.0).round() as i64;
                let unix_s = now_utc.as_second();
                if let Some(surf) = engine.surfaces.get_mut(&SurfaceRole::OverlayNotch) {
                    self.totp.show(
                        &mut surf.scene,
                        &state.look,
                        &mut engine.motion,
                        true,
                        now_s,
                        unix_s,
                        now_ms,
                    );
                }
            }
            ActiveTool::Clipboard => {
                if let Some(scene) = engine.scene_mut(SurfaceRole::OverlayNotch) {
                    self.rebuild_clipboard_rows(scene, &state.look, now_utc);
                }
            }
            ActiveTool::Mixer => {
                self.open_mixer(engine, platform, &state.look);
            }
            ActiveTool::Ai => {
                if let Some(scene) = engine.scene_mut(SurfaceRole::OverlayNotch) {
                    ai_wings.build_ai_page(scene, &state.look);
                }
            }
            ActiveTool::Beam => {
                if let Some(scene) = engine.scene_mut(SurfaceRole::OverlayNotch) {
                    clear_children(scene, self.beam_custom_host);
                    sharing.build_beam_page(scene, self.beam_custom_host);
                }
            }
            ActiveTool::None | ActiveTool::ColorPicker => {}
        }

        if let Some(active_page) = self.active_page_node() {
            motion.animate_tool_switch(engine, active_page, state.settings.animations, now_s);
        }
    }

    pub fn active_page_node(&self) -> Option<NodeId> {
        match self.active_tool {
            ActiveTool::Notes => Some(self.notes_page),
            ActiveTool::Reminders => Some(self.reminders_page),
            ActiveTool::Calculator => Some(self.calc_page),
            ActiveTool::Search => Some(self.search.page_node),
            ActiveTool::Totp => Some(self.totp.page_node),
            ActiveTool::Clipboard => Some(self.clip_page),
            ActiveTool::Mixer => Some(self.mixer_page),
            ActiveTool::Ai => Some(self.ai_page),
            ActiveTool::Beam => Some(self.beam_page),
            ActiveTool::None | ActiveTool::ColorPicker => None,
        }
    }

    pub fn begin_typing(
        &self,
        engine: &mut UiEngine,
        state: &mut AppState,
        session: &mut Option<&mut dyn HostSession>,
        box_node: NodeId,
        untouched: bool,
    ) {
        state.typing = true;
        state.typing_untouched = untouched;
        engine.set_keyboard(SurfaceRole::OverlayNotch, true);
        if let Some(win) = session
            .as_deref_mut()
            .and_then(|s| s.window_mut(SurfaceRole::OverlayNotch))
        {
            win.activate();
        }
        engine.set_focus(SurfaceRole::OverlayNotch, Some(box_node));
    }

    pub fn end_typing(&self, engine: &mut UiEngine, state: &mut AppState) {
        if !state.typing {
            return;
        }
        state.typing = false;
        state.typing_untouched = false;
        engine.set_focus(SurfaceRole::OverlayNotch, None);
        engine.set_keyboard(SurfaceRole::OverlayNotch, false);
    }

    pub fn keep_open_for_typing(state: &AppState) -> bool {
        state.typing && !state.typing_untouched
    }

    // ─── Notes ───────────────────────────────────────────────────────────────

    pub fn on_notes_changed(
        &self,
        motion: &mut MotionScheduler,
        settings: &mut AppSettings,
        text: &str,
        now_s: f64,
    ) {
        let clamped = Notepad::clamp(text);
        if settings.note_text != clamped {
            settings.note_text = clamped.to_string();
        }
        motion.set_timer(timers::TIMER_NOTES_SAVE_800MS, 0.800, true, now_s);
    }

    pub fn save_notes(
        &self,
        motion: &mut MotionScheduler,
        settings: &mut AppSettings,
        now_s: f64,
    ) -> bool {
        motion.set_timer_enabled(timers::TIMER_NOTES_SAVE_800MS, false, now_s);
        let clamped = Notepad::clamp(&settings.note_text).to_string();
        if settings.note_text != clamped {
            settings.note_text = clamped;
        }
        settings.save();
        !settings.note_text.trim().is_empty()
    }

    // ─── Reminders ───────────────────────────────────────────────────────────

    pub fn on_reminder_input_changed(
        &self,
        scene: &mut Scene,
        look: &Look,
        text: &str,
        now_utc: Timestamp,
    ) {
        if text.trim().is_empty() {
            scene.set_text(self.reminders_hint, "Type a time and what for \u{2013} Enter to add");
            set_hint_color(scene, self.reminders_hint, look.dim_notch);
            return;
        }
        let tz = TimeZone::system();
        if let Some(parsed) = ReminderParser::try_parse(Some(text), now_utc, &tz) {
            let desc = ReminderParser::describe(parsed.due, now_utc, &tz);
            scene.set_text(
                self.reminders_hint,
                L10n::format_str("{0} \u{b7} {1} \u{b7} Enter to add", &[&parsed.text, &desc]),
            );
            set_hint_color(scene, self.reminders_hint, look.accent);
        } else {
            scene.set_text(
                self.reminders_hint,
                "Add a time: 20 min, 1 h, 14:30, 9 Uhr, tomorrow 8:15",
            );
            set_hint_color(scene, self.reminders_hint, look.dim_notch);
        }
    }

    pub fn add_reminder(
        &mut self,
        scene: &mut Scene,
        settings: &mut AppSettings,
        look: &Look,
        text: &str,
        now_utc: Timestamp,
    ) -> bool {
        let tz = TimeZone::system();
        let Some(parsed) = ReminderParser::try_parse(Some(text), now_utc, &tz) else {
            if !text.trim().is_empty() {
                scene.set_text(
                    self.reminders_hint,
                    "Couldn\u{2019}t find a time \u{2013} try \u{201c}20 min laundry\u{201d} or \u{201c}14:30 dentist\u{201d}",
                );
            }
            return false;
        };
        self.reminders.add(parsed.text, parsed.due);
        settings.reminder_list = self.reminders.to_settings();
        settings.save();

        if let Some(n) = scene.nodes.get_mut(self.reminders_input)
            && let NodeKind::TextInput(ref mut inp) = n.kind
        {
            inp.text.clear();
            inp.caret_index = 0;
            inp.cached_layout = None;
            scene.mark_dirty(self.reminders_input, DirtyFlags::LAYOUT | DirtyFlags::PAINT);
        }
        self.on_reminder_input_changed(scene, look, "", now_utc);
        self.rebuild_reminder_rows(scene, look, now_utc);
        true
    }

    pub fn remove_reminder(
        &mut self,
        scene: &mut Scene,
        settings: &mut AppSettings,
        look: &Look,
        id: &str,
        now_utc: Timestamp,
        now_s: f64,
    ) -> bool {
        if now_s - self.last_reminder_remove_s < 0.400 {
            return false;
        }
        self.last_reminder_remove_s = now_s;
        if !self.reminders.remove(id) {
            return false;
        }
        settings.reminder_list = self.reminders.to_settings();
        settings.save();
        self.rebuild_reminder_rows(scene, look, now_utc);
        true
    }

    pub fn rebuild_reminder_rows(&self, scene: &mut Scene, look: &Look, now_utc: Timestamp) {
        clear_children(scene, self.reminders_scroll);
        let tz = TimeZone::system();
        for item in self.reminders.items() {
            let row = scene.add_node(
                self.reminders_scroll,
                Style {
                    flex_direction: FlexDirection::Row,
                    align_items: AlignItems::CENTER,
                    size: Size {
                        width: percent(1.0),
                        height: auto(),
                    },
                    padding: taffy::Rect {
                        left: length(8.0),
                        top: length(6.0),
                        right: length(6.0),
                        bottom: length(6.0),
                    },
                    margin: taffy::Rect {
                        left: length(0.0),
                        top: length(0.0),
                        right: length(0.0),
                        bottom: length(4.0),
                    },
                    ..Default::default()
                },
                NodeKind::Container {
                    bg: Some(Brush::Solid(look.ink_a(0x14))),
                    border: None,
                    radii: [look.pick(3.0, 10.0); 4],
                    shadow: None,
                },
            );
            scene.add_node(
                row,
                Style {
                    margin: taffy::Rect {
                        left: length(0.0),
                        top: length(0.0),
                        right: length(8.0),
                        bottom: length(0.0),
                    },
                    ..Default::default()
                },
                NodeKind::Icon {
                    codepoint: '\u{EA8F}',
                    size: 12.0,
                    color: Color32(0xFFFF_9F0A),
                },
            );
            scene.add_node(
                row,
                Style {
                    flex_grow: 1.0,
                    flex_shrink: 1.0,
                    ..Default::default()
                },
                NodeKind::Text(Box::new(holm_ui::TextNodeData::new(
                    item.text.clone(),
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
            scene.add_node(
                row,
                Style {
                    margin: taffy::Rect {
                        left: length(8.0),
                        top: length(0.0),
                        right: length(6.0),
                        bottom: length(0.0),
                    },
                    ..Default::default()
                },
                NodeKind::Text(Box::new(holm_ui::TextNodeData::new(
                    ReminderParser::describe(item.due, now_utc, &tz),
                    TextStyle {
                        font_family: look.font_key().to_string(),
                        font_size: 11.0,
                        color: look.dim_notch,
                        ..TextStyle::default()
                    },
                ))),
            );
            let del_btn =
                NotchButton::default_round(look, NotchButtonContent::Icon('\u{E711}', 10.0));
            let pa = Arc::clone(&self.pending_actions);
            let rid = item.id.clone();
            del_btn.set_on_click(Some(Arc::new(move || {
                pa.lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push(ToolAction::ReminderDelete(rid.clone()));
            })));
            let dn = scene.add_node(
                row,
                Style {
                    size: Size {
                        width: length(20.0),
                        height: length(20.0),
                    },
                    flex_shrink: 0.0,
                    ..Default::default()
                },
                NodeKind::Custom(Box::new(del_btn.clone())),
            );
            wire_notch_button(scene, dn, &del_btn);
        }
    }

    // ─── Calculator ──────────────────────────────────────────────────────────

    pub fn on_calc_input_changed(&mut self, scene: &mut Scene, look: &Look, text: &str) {
        self.calc_result = Calculator::evaluate(Some(text)).map(Calculator::format);
        let display = match &self.calc_result {
            Some(v) => format!("= {v}"),
            None if text.trim().is_empty() => String::new(),
            None => "…".to_string(),
        };
        scene.set_text(self.calc_result_text, display);
        // No result yet: what it understands (`OnCalcChanged`).
        let hint = if self.calc_result.is_some() {
            "Click or Enter to copy"
        } else {
            "+ \u{2212} \u{d7} \u{f7} ^ % ( ) \u{b7} sqrt, sin, ln, pi"
        };
        scene.set_text(self.calc_hint, hint);
        set_hint_color(scene, self.calc_hint, look.dim_notch);
    }

    pub fn copy_calc_result(
        &self,
        scene: &mut Scene,
        look: &Look,
        clipboard: &dyn HostClipboard,
    ) -> bool {
        let Some(ref res) = self.calc_result else {
            return false;
        };
        if clipboard.set_text(res) {
            scene.set_text(self.calc_hint, L10n::format_str("{0} copied", &[res]));
            set_hint_color(scene, self.calc_hint, look.accent);
            true
        } else {
            scene.set_text(self.calc_hint, "Clipboard busy, try again");
            false
        }
    }

    // ─── Clipboard History ───────────────────────────────────────────────────

    pub fn record_clipboard_text(
        &mut self,
        scene: &mut Scene,
        look: &Look,
        text: &str,
        privacy: ClipPrivacy,
        now_utc: Timestamp,
    ) -> bool {
        if privacy != ClipPrivacy::Keep || !ClipboardHistory::worth(Some(text)) {
            return false;
        }
        let key = ClipboardHistory::text_key(text);
        if self.restoring_key.as_deref() == Some(key.as_str()) {
            self.restoring_key = None;
            self.clips.bump(&key, now_utc);
        } else {
            self.clips.add(ClipEntry::text(text, now_utc));
        }
        if self.active_tool == ActiveTool::Clipboard {
            self.rebuild_clipboard_rows(scene, look, now_utc);
        }
        true
    }

    /// Keeps a copied picture: hashed, written as a private PNG (`KeepImageAsync`).
    pub fn record_clipboard_image(
        &mut self,
        scene: &mut Scene,
        textures: &mut TextureStore,
        look: &Look,
        img: &holm_platform::ScreenImage,
        now_utc: Timestamp,
    ) -> bool {
        let (w, h) = (img.width, img.height);
        if w <= 0 || h <= 0 || i64::from(w) * i64::from(h) > MAX_CLIP_PIXELS {
            return false;
        }
        let key = ClipboardHistory::image_key(&img.bgra, w, h);
        // Our own restore, or the same picture again: it moves up, it isn't stored twice.
        if self.restoring_key.as_deref() == Some(key.as_str()) {
            self.restoring_key = None;
        }
        if !self.clips.bump(&key, now_utc) {
            // shortcut: the PNG is written on the UI thread; move to a worker if big pictures stutter.
            let Some(path) = write_clip_png(img) else {
                return false;
            };
            // The row's picture, 72 px at most (`KeepImageAsync`); for pictures copied this session.
            if let Some(id) = upload_clip_thumb(textures, &key, img) {
                self.clip_thumbs.insert(key.clone(), id);
            }
            let gone = self.clips.add(ClipEntry::image(key, path, w, h, now_utc));
            for entry in &gone {
                if let Some(id) = self.clip_thumbs.remove(&entry.key) {
                    textures.remove(id);
                }
            }
            self.forget_clips(gone);
        }
        if self.active_tool == ActiveTool::Clipboard {
            self.rebuild_clipboard_rows(scene, look, now_utc);
        }
        true
    }

    /// Deletes the picture files of entries that left the list (`ForgetClips`).
    fn forget_clips(&self, gone: Vec<ClipEntry>) {
        for entry in gone {
            if let Some(path) = entry.image_path
                && !self.clips.items().iter().any(|e| e.image_path.as_ref() == Some(&path))
                && !holm_core::security::SecurityGuards::is_link(&path)
            {
                let _ = std::fs::remove_file(&path);
            }
        }
    }

    /// Puts an entry back on the clipboard, ready to paste (`RestoreClip`).
    pub fn restore_clipboard_entry(
        &mut self,
        scene: &mut Scene,
        look: &Look,
        key: &str,
        clipboard: &dyn HostClipboard,
        now_utc: Timestamp,
    ) -> bool {
        let Some(entry) = self.clips.items().iter().find(|e| e.key == key).cloned() else {
            return false;
        };
        self.restoring_key = Some(entry.key.clone());
        let ok = if let Some(ref txt) = entry.text {
            clipboard.set_text(txt)
        } else if let Some(img) = entry.image_path.as_deref().and_then(read_clip_png) {
            clipboard.set_image_bgra(&img)
        } else {
            false
        };
        if ok {
            self.clips.bump(&entry.key, now_utc);
            self.rebuild_clipboard_rows(scene, look, now_utc);
            scene.set_text(
                self.clip_hint,
                L10n::format_str("Copied \u{2013} paste it with {0}", &[PASTE_KEYS]),
            );
        } else {
            self.restoring_key = None;
            scene.set_text(self.clip_hint, "Clipboard busy, try again");
        }
        ok
    }

    pub fn remove_clipboard_entry(
        &mut self,
        scene: &mut Scene,
        look: &Look,
        key: &str,
        now_utc: Timestamp,
    ) {
        if let Some(gone) = self.clips.remove(key) {
            self.forget_clips(vec![gone]);
        }
        self.rebuild_clipboard_rows(scene, look, now_utc);
    }

    /// Forgets everything (also when the history is switched off: C# `ClearClips`).
    pub fn clear_clipboard_history(&mut self, scene: &mut Scene, look: &Look, now_utc: Timestamp) {
        let gone = self.clips.clear();
        self.forget_clips(gone);
        self.restoring_key = None;
        self.rebuild_clipboard_rows(scene, look, now_utc);
    }

    pub fn rebuild_clipboard_rows(&self, scene: &mut Scene, look: &Look, now_utc: Timestamp) {
        clear_children(scene, self.clip_scroll);
        let items = self.clips.items();
        let empty = items.is_empty();
        scene.set_visible(self.clip_empty, empty);
        scene.set_visible(self.clip_scroll, !empty);
        if empty {
            return;
        }

        for entry in items {
            let row = scene.add_node(
                self.clip_scroll,
                Style {
                    flex_direction: FlexDirection::Row,
                    align_items: AlignItems::CENTER,
                    size: Size {
                        width: percent(1.0),
                        height: auto(),
                    },
                    margin: taffy::Rect {
                        left: length(0.0),
                        top: length(0.0),
                        right: length(0.0),
                        bottom: length(4.0),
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

            let thumb = self.clip_thumbs.get(&entry.key).copied();
            if let Some(id) = thumb.filter(|_| entry.text.is_none()) {
                // 28 px high, at most 64 wide (`ShowClipRows`).
                let aspect = entry.width.max(1) as f32 / entry.height.max(1) as f32;
                let pic = scene.add_node(
                    row,
                    Style {
                        size: Size {
                            width: length((28.0 * aspect).clamp(8.0, 64.0)),
                            height: length(28.0),
                        },
                        flex_shrink: 0.0,
                        margin: taffy::Rect {
                            left: length(0.0),
                            top: length(0.0),
                            right: length(6.0),
                            bottom: length(0.0),
                        },
                        ..Default::default()
                    },
                    NodeKind::Image(holm_ui::ImageNodeData {
                        texture: id,
                        intrinsic_size: [28.0 * aspect, 28.0],
                        uv: Rect::new(0.0, 0.0, 1.0, 1.0),
                        tint: Color32::WHITE,
                        filter: holm_ui::TextureFilter::Linear,
                        radii: [4.0; 4],
                    }),
                );
                if let Some(n) = scene.nodes.get_mut(pic) {
                    let pa = Arc::clone(&self.pending_actions);
                    let k = entry.key.clone();
                    n.cursor = holm_ui::CursorKind::Pointer;
                    n.handlers.on_click = Some(Arc::new(move |_, _| {
                        pa.lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .push(ToolAction::ClipRestore(k.clone()));
                    }));
                }
                scene.set_tooltip(pic, Some("Copy again"));
            }
            let label = match &entry.text {
                Some(t) => ClipboardHistory::preview_default(t),
                None if thumb.is_some() => {
                    L10n::format_str("Picture · {0} × {1}", &[&entry.width.to_string(), &entry.height.to_string()])
                }
                None => format!("Image {}×{}", entry.width, entry.height),
            };
            let restore_btn = NotchButton::row(look, NotchButtonContent::Label(label));
            let pa = Arc::clone(&self.pending_actions);
            let k1 = entry.key.clone();
            restore_btn.set_on_click(Some(Arc::new(move || {
                pa.lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push(ToolAction::ClipRestore(k1.clone()));
            })));
            let rn = scene.add_node(
                row,
                Style {
                    flex_grow: 1.0,
                    flex_shrink: 1.0,
                    min_size: Size {
                        width: length(0.0),
                        height: length(28.0),
                    },
                    ..Default::default()
                },
                NodeKind::Custom(Box::new(restore_btn.clone())),
            );
            wire_notch_button(scene, rn, &restore_btn);
            scene.set_tooltip(rn, Some("Copy again"));

            scene.add_node(
                row,
                Style {
                    margin: taffy::Rect {
                        left: length(6.0),
                        top: length(0.0),
                        right: length(4.0),
                        bottom: length(0.0),
                    },
                    flex_shrink: 0.0,
                    ..Default::default()
                },
                NodeKind::Text(Box::new(holm_ui::TextNodeData::new(
                    ClipboardHistory::ago(entry.copied_at, now_utc),
                    TextStyle {
                        font_family: look.font_key().to_string(),
                        font_size: 10.5,
                        color: look.faint_notch,
                        ..TextStyle::default()
                    },
                ))),
            );

            let del_btn =
                NotchButton::default_round(look, NotchButtonContent::Icon('\u{E711}', 10.0));
            let pa2 = Arc::clone(&self.pending_actions);
            let k2 = entry.key.clone();
            del_btn.set_on_click(Some(Arc::new(move || {
                pa2.lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push(ToolAction::ClipRemove(k2.clone()));
            })));
            let dn = scene.add_node(
                row,
                Style {
                    size: Size {
                        width: length(20.0),
                        height: length(20.0),
                    },
                    flex_shrink: 0.0,
                    ..Default::default()
                },
                NodeKind::Custom(Box::new(del_btn.clone())),
            );
            wire_notch_button(scene, dn, &del_btn);
            scene.set_tooltip(dn, Some("Remove"));
        }
    }

    // ─── Mixer ───────────────────────────────────────────────────────────────

    pub fn open_mixer(
        &mut self,
        engine: &mut UiEngine,
        platform: &PlatformServices,
        look: &Look,
    ) {
        self.mixer_open = true;
        if !platform.app_volumes.supported() {
            if let Some(scene) = engine.scene_mut(SurfaceRole::OverlayNotch) {
                scene.set_text(
                    self.mixer_empty,
                    "This system doesn't let other apps change an app's volume.",
                );
                scene.set_visible(self.mixer_empty, true);
                scene.set_visible(self.mixer_list, false);
            }
            return;
        }
        let dirty = Arc::clone(&self.mixer_dirty);
        let disp = Arc::clone(&engine.dispatcher);
        self.mixer_sub = Some(platform.app_volumes.subscribe_changed(Arc::new(move || {
            dirty.store(true, Ordering::Release);
            disp.post(Box::new(|| {}));
        })));
        platform.app_volumes.start();
        self.refresh_mixer(engine, &*platform.app_volumes, look);
    }

    pub fn hide_mixer(&mut self, platform: &PlatformServices) {
        if !self.mixer_open {
            return;
        }
        self.mixer_open = false;
        self.mixer_dragging.store(false, Ordering::Release);
        self.mixer_sub = None;
        platform.app_volumes.stop();
    }

    pub fn refresh_mixer(
        &mut self,
        engine: &mut UiEngine,
        app_volumes: &dyn AppVolumePlatform,
        look: &Look,
    ) {
        if !self.mixer_open
            || self.mixer_dragging.load(Ordering::Acquire)
            || !app_volumes.supported()
        {
            return;
        }

        let entries = app_volumes.read();
        // Icons of apps no longer playing go: the list otherwise grew with every app ever heard.
        self.mixer_icons.retain(|key, tex| {
            let keep = entries.iter().any(|e| &e.key == key);
            if !keep && let Some(id) = tex.take() {
                engine.textures.remove(id);
            }
            keep
        });
        for e in &entries {
            if !self.mixer_icons.contains_key(&e.key) {
                let tex = app_volumes
                    .icon_of(&e.key)
                    .and_then(|icon| upload_app_icon(&mut engine.textures, &e.key, icon));
                self.mixer_icons.insert(e.key.clone(), tex);
            }
        }
        let mut rows: Vec<AppVolume> = entries
            .into_iter()
            .map(|e| AppVolume {
                key: e.key,
                name: e.name,
                exe_path: String::new(),
                volume: e.volume,
                muted: e.muted,
                playing: e.playing,
                sessions: Vec::new(),
            })
            .collect();
        rows.sort_by(|a, b| {
            b.playing
                .cmp(&a.playing)
                .then_with(|| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()))
        });
        rows.truncate(AppVolumeList::MAX_ROWS);
        self.mixer_rows = rows;

        let Some(scene) = engine.scene_mut(SurfaceRole::OverlayNotch) else {
            return;
        };
        clear_children(scene, self.mixer_list);
        if self.mixer_rows.is_empty() {
            scene.set_text(self.mixer_empty, "No apps playing audio");
            scene.set_visible(self.mixer_empty, true);
            scene.set_visible(self.mixer_list, false);
            return;
        }
        scene.set_visible(self.mixer_empty, false);
        scene.set_visible(self.mixer_list, true);

        for app in &self.mixer_rows {
            let row = scene.add_node(
                self.mixer_list,
                Style {
                    display: Display::Grid,
                    grid_template_columns: vec![length(120.0), fr(1.0), length(30.0)],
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
            scene.add_node(
                row,
                Style::default(),
                NodeKind::Text(Box::new(holm_ui::TextNodeData::new(
                    app.name.clone(),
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
            let slider = MiniSlider::new(look).with_value(if app.muted {
                0.0
            } else {
                app.volume as f64
            });
            let pa = Arc::clone(&self.pending_actions);
            let key_vol = app.key.clone();
            let held = Arc::clone(&self.mixer_dragging);
            slider.set_on_changing(Some(Arc::new(move |v| {
                held.store(true, Ordering::Release);
                pa.lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push(ToolAction::MixerSetVolume(key_vol.clone(), v as f32));
            })));
            let held = Arc::clone(&self.mixer_dragging);
            slider.set_on_committed(Some(Arc::new(move |_| {
                held.store(false, Ordering::Release);
            })));
            slider.attach_to_scene(
                scene,
                row,
                Style {
                    size: Size {
                        width: auto(),
                        height: length(16.0),
                    },
                    margin: taffy::Rect {
                        left: length(8.0),
                        top: length(0.0),
                        right: length(8.0),
                        bottom: length(0.0),
                    },
                    ..Default::default()
                },
            );
            let mute_glyph = if app.muted { '\u{E74F}' } else { '\u{E995}' };
            let icon = self.mixer_icons.get(&app.key).copied().flatten();
            let content = if icon.is_some() {
                NotchButtonContent::None
            } else {
                NotchButtonContent::Icon(mute_glyph, 13.0)
            };
            let mute_btn = NotchButton::default_round(look, content);
            let pa_m = Arc::clone(&self.pending_actions);
            let key_m = app.key.clone();
            mute_btn.set_on_click(Some(Arc::new(move || {
                pa_m.lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push(ToolAction::MixerToggleMute(key_m.clone()));
            })));
            let mn = scene.add_node(
                row,
                Style {
                    size: Size {
                        width: length(26.0),
                        height: length(26.0),
                    },
                    justify_self: Some(AlignSelf::END),
                    ..Default::default()
                },
                NodeKind::Custom(Box::new(mute_btn.clone())),
            );
            wire_notch_button(scene, mn, &mute_btn);
            scene.set_tooltip(mn, Some(if app.muted { "Unmute" } else { "Mute" }));
            if let Some(texture) = icon {
                // The app's own icon mutes it, faint while muted (C# `Opacity = 0.35`).
                let alpha = if app.muted { 0x59 } else { 0xFF };
                let img = scene.add_node(
                    mn,
                    Style {
                        size: Size {
                            width: length(18.0),
                            height: length(18.0),
                        },
                        margin: taffy::Rect {
                            left: length(4.0),
                            top: length(4.0),
                            right: length(4.0),
                            bottom: length(4.0),
                        },
                        ..Default::default()
                    },
                    NodeKind::Image(holm_ui::ImageNodeData {
                        texture,
                        intrinsic_size: [18.0, 18.0],
                        uv: Rect::new(0.0, 0.0, 1.0, 1.0),
                        tint: Color32((alpha << 24) | 0x00FF_FFFF),
                        filter: holm_ui::TextureFilter::Linear,
                        radii: [0.0; 4],
                    }),
                );
                if let Some(n) = scene.nodes.get_mut(img) {
                    n.handlers.transparent_to_hit = true;
                }
            }
        }
    }

    /// The system said the apps changed: read once a burst has settled (`_mixerSoon`, 150 ms).
    pub fn poll_mixer_changed(&self, motion: &mut MotionScheduler, now_s: f64) {
        if self.mixer_dirty.swap(false, Ordering::AcqRel) && self.mixer_open {
            motion.set_timer(TIMER_MIXER_SETTLE, 0.150, true, now_s);
        }
    }
}

fn add_page_title(scene: &mut Scene, parent: NodeId, look: &Look, title: &str) -> NodeId {
    scene.add_node(
        parent,
        Style {
            margin: taffy::Rect {
                left: length(0.0),
                top: length(0.0),
                right: length(0.0),
                bottom: length(6.0),
            },
            ..Default::default()
        },
        NodeKind::Text(Box::new(holm_ui::TextNodeData::new(
            look.heading(title),
            TextStyle {
                font_family: look.font_key().to_string(),
                font_size: 11.0,
                color: look.dim_notch,
                ..TextStyle::default()
            },
        ))),
    )
}

/// Each tool button's tooltip (`BuildToolRow`).
fn tool_tip(tool_id: &str) -> &'static str {
    match tool_id {
        HomeLayout::NOTES => "Notes",
        HomeLayout::REMINDERS => "Reminders",
        HomeLayout::CALCULATOR => "Calculator",
        HomeLayout::SEARCH => "Search the web",
        HomeLayout::CHATS => "Chats",
        HomeLayout::TOTP => "Authenticator",
        HomeLayout::BEAM => "Beam: send and receive files",
        HomeLayout::CLIPBOARD => "Clipboard history",
        HomeLayout::MIXER => "Volume per app",
        HomeLayout::AI => "AI usage",
        HomeLayout::COLOR_PICKER => "Pick a color from the screen (Esc cancels)",
        _ => "Settings",
    }
}

/// The notch tools' own timer range (201+, see `media_eq::TIMER_SLEEP`).
pub const TIMER_MIXER_SETTLE: u64 = 203;

/// Uploads an app's icon (a PNG/JPEG file, or BGRA pixels) as a premultiplied texture.
fn upload_app_icon(
    textures: &mut TextureStore,
    key: &str,
    icon: holm_platform::AppIcon,
) -> Option<TextureId> {
    let rgba = match icon {
        holm_platform::AppIcon::File(path) => {
            image::ImageReader::open(&path).ok()?.with_guessed_format().ok()?.decode().ok()?.into_rgba8()
        }
        holm_platform::AppIcon::Pixels(img) => {
            let mut px = img.bgra;
            for p in px.as_chunks_mut::<4>().0 {
                p.swap(0, 2);
            }
            image::RgbaImage::from_raw(img.width.max(0) as u32, img.height.max(0) as u32, px)?
        }
    };
    // Drawn 18 px wide: twice that covers 200 % scaling, not a 256 px icon kept whole.
    const ICON_SIDE: u32 = 36;
    let rgba = if rgba.width() > ICON_SIDE || rgba.height() > ICON_SIDE {
        image::DynamicImage::ImageRgba8(rgba).thumbnail(ICON_SIDE, ICON_SIDE).into_rgba8()
    } else {
        rgba
    };
    let (w, h) = rgba.dimensions();
    let mut premul = rgba.into_raw();
    for px in premul.as_chunks_mut::<4>().0 {
        let a = u16::from(px[3]);
        for c in &mut px[..3] {
            *c = ((u16::from(*c) * a + 127) / 255) as u8;
        }
    }
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    key.hash(&mut hasher);
    let id = TextureId(0x5300_0000_0000_0000 | (hasher.finish() & 0x00FF_FFFF_FFFF_FFFF));
    textures.insert_rgba_premul(id, w, h, premul);
    Some(id)
}

/// A copied picture's row thumbnail, at most 72 px on its longer side.
fn upload_clip_thumb(
    textures: &mut TextureStore,
    key: &str,
    img: &holm_platform::ScreenImage,
) -> Option<TextureId> {
    let mut rgba = img.bgra.clone();
    for px in rgba.as_chunks_mut::<4>().0 {
        px.swap(0, 2);
    }
    let full = image::RgbaImage::from_raw(img.width.max(0) as u32, img.height.max(0) as u32, rgba)?;
    let small = image::DynamicImage::ImageRgba8(full).thumbnail(72, 72).into_rgba8();
    let (w, h) = small.dimensions();
    let mut premul = small.into_raw();
    for px in premul.as_chunks_mut::<4>().0 {
        let a = u16::from(px[3]);
        for c in &mut px[..3] {
            *c = ((u16::from(*c) * a + 127) / 255) as u8;
        }
    }
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    key.hash(&mut hasher);
    let id = TextureId(0x4350_0000_0000_0000 | (hasher.finish() & 0x00FF_FFFF_FFFF_FFFF));
    textures.insert_rgba_premul(id, w, h, premul);
    Some(id)
}

/// Bigger pictures are left out (`MaxClipPixels`).
const MAX_CLIP_PIXELS: i64 = 40_000_000;
const PASTE_KEYS: &str = "Ctrl+V";

/// Writes a copied picture as a PNG only this user can read, in Holm's private temp folder.
fn write_clip_png(img: &holm_platform::ScreenImage) -> Option<PathBuf> {
    let folder = holm_core::security::SecurityGuards::get_private_temp_directory("Clipboard").ok()?;
    write_private_png(img, &folder, "")
}

/// Writes `img` as a PNG only this user can read, named `<prefix><random>.png` in `folder`.
pub(super) fn write_private_png(
    img: &holm_platform::ScreenImage,
    folder: &std::path::Path,
    prefix: &str,
) -> Option<PathBuf> {
    use image::ImageEncoder;
    let (path, file) =
        holm_core::security::SecurityGuards::create_private_temp_file(folder, ".png", Some(prefix))
            .ok()?;
    let mut rgba = img.bgra.clone();
    for px in rgba.as_chunks_mut::<4>().0 {
        px.swap(0, 2);
    }
    let written = image::codecs::png::PngEncoder::new(std::io::BufWriter::new(file)).write_image(
        &rgba,
        img.width as u32,
        img.height as u32,
        image::ExtendedColorType::Rgba8,
    );
    if written.is_err() {
        Diag::log("Clipboard picture: not written");
        let _ = std::fs::remove_file(&path);
        return None;
    }
    Some(path)
}

fn read_clip_png(path: &std::path::Path) -> Option<holm_platform::ScreenImage> {
    if holm_core::security::SecurityGuards::is_link(path) {
        return None;
    }
    let img = image::ImageReader::open(path).ok()?.decode().ok()?.into_rgba8();
    let (width, height) = (img.width() as i32, img.height() as i32);
    let mut bgra = img.into_raw();
    for px in bgra.as_chunks_mut::<4>().0 {
        px.swap(0, 2);
    }
    Some(holm_platform::ScreenImage { width, height, bgra })
}

fn set_hint_color(scene: &mut Scene, node_id: NodeId, color: Color32) {
    if let Some(n) = scene.nodes.get_mut(node_id)
        && let NodeKind::Text(ref mut data) = n.kind
    {
        data.style.color = color;
        data.cached_layout = None;
        scene.mark_dirty(node_id, DirtyFlags::PAINT);
    }
}

// Keep unused imports clean if needed
#[allow(dead_code)]
fn _keep_imports_used() {
    let _ = (set_icon, TextureStore::new);
}

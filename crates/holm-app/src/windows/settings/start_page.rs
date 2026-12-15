//! `Settings › Start page`: reorderable/hideable/swappable `HomeLayout` sections,
//! 9-tool toolbar editor, 3 immediate `StartPageSwitches`, and 236px live notch preview
//! (`Holm.App/StartPage.cs` + `NotchWindow.Home.cs`).

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use holm_core::design::Designs;
use holm_core::layout::HomeLayout;
use holm_core::settings::AppSettings;
use holm_core::system::ai_usage::AiTool;
use holm_platform::PlatformServices;
use holm_ui::display_list::{
    Brush, Color32, LineCap, LineJoin, Rect, VectorPathBuilder,
};
use holm_ui::text::{TextStyle, TextTrimming};
use holm_ui::{
    AiMarks, BorderStyle, CursorKind, CustomControl, HubTheme, Look, NodeId, NodeKind,
    NodeTransform, Scene, TextNodeData, VectorNodeData,
};
use taffy::prelude::*;

use crate::windows::notch::home::clear_children;
use crate::windows::settings::switches::{SettingKey, build_start_page_switches};

const PREVIEW_WIDTH: f32 = 236.0;

#[derive(Debug, Clone)]
pub enum StartPageEvent {
    MoveSection(String, isize),
    HideSection(String, bool),
    SwapSection(String, bool),
    HoverSection(String, bool),
    DragStart(String, NodeId, f32),
    DragMove(f32),
    DragEnd(f32),
    SelectTool(String),
    ToolDragStart(String, NodeId, f32),
    ToolDragMove(f32),
    ToolDragEnd(f32),
    MoveTool(i32),
    ToggleShowSelectedTool,
    ToggleStartSwitch(SettingKey),
    ResetLayout,
}

#[derive(Clone)]
struct BarToolSpec {
    name: &'static str,
    title: &'static str,
    glyph: Option<char>,
    is_ai: bool,
    disabled_hint: Option<&'static str>,
}

impl BarToolSpec {
    fn is_on(&self, settings: &AppSettings) -> bool {
        match self.name {
            HomeLayout::NOTES => settings.notes,
            HomeLayout::REMINDERS => settings.reminders,
            HomeLayout::CALCULATOR => settings.calculator,
            HomeLayout::SEARCH => settings.web_search,
            HomeLayout::CHATS => true,
            HomeLayout::TOTP => settings.totp,
            HomeLayout::CLIPBOARD => settings.clipboard_history,
            HomeLayout::MIXER => settings.app_volume,
            HomeLayout::AI => settings.ai_usage,
            HomeLayout::COLOR_PICKER => settings.color_picker,
            HomeLayout::BEAM => settings.beam,
            HomeLayout::SETTINGS => true,
            _ => true,
        }
    }

    fn can_enable(&self) -> bool {
        matches!(
            self.name,
            HomeLayout::NOTES
                | HomeLayout::REMINDERS
                | HomeLayout::CALCULATOR
                | HomeLayout::SEARCH
                | HomeLayout::TOTP
                | HomeLayout::CLIPBOARD
                | HomeLayout::MIXER
                | HomeLayout::AI
                | HomeLayout::COLOR_PICKER
                | HomeLayout::BEAM
        )
    }

    fn enable(&self, settings: &mut AppSettings) {
        match self.name {
            HomeLayout::NOTES => settings.notes = true,
            HomeLayout::REMINDERS => settings.reminders = true,
            HomeLayout::CALCULATOR => settings.calculator = true,
            HomeLayout::SEARCH => settings.web_search = true,
            HomeLayout::TOTP => settings.totp = true,
            HomeLayout::CLIPBOARD => settings.clipboard_history = true,
            HomeLayout::MIXER => settings.app_volume = true,
            HomeLayout::AI => settings.ai_usage = true,
            HomeLayout::COLOR_PICKER => settings.color_picker = true,
            HomeLayout::BEAM => settings.beam = true,
            _ => {}
        }
    }
}

fn bar_tools() -> &'static [BarToolSpec] {
    &[
        BarToolSpec {
            name: HomeLayout::NOTES,
            title: "Notes",
            glyph: Some('\u{E70B}'),
            is_ai: false,
            disabled_hint: Some("Notes is switched off under Settings › Start page."),
        },
        BarToolSpec {
            name: HomeLayout::REMINDERS,
            title: "Reminders",
            glyph: Some('\u{EA8F}'),
            is_ai: false,
            disabled_hint: Some("Reminders is switched off."),
        },
        BarToolSpec {
            name: HomeLayout::CALCULATOR,
            title: "Calculator",
            glyph: Some('\u{E8EF}'),
            is_ai: false,
            disabled_hint: Some("Calculator is switched off."),
        },
        BarToolSpec {
            name: HomeLayout::SEARCH,
            title: "Web search",
            glyph: Some('\u{E721}'),
            is_ai: false,
            disabled_hint: Some("Web search is off. Checking \"Show Web search in tool bar\" turns it on."),
        },
        BarToolSpec {
            name: HomeLayout::CHATS,
            title: "Chats",
            glyph: Some('\u{E8BD}'),
            is_ai: false,
            disabled_hint: None,
        },
        BarToolSpec {
            name: HomeLayout::TOTP,
            title: "Authenticator",
            glyph: Some('\u{E8D7}'),
            is_ai: false,
            disabled_hint: Some("Authenticator (2FA) is off. Checking \"Show Authenticator in tool bar\" turns it on."),
        },
        BarToolSpec {
            name: HomeLayout::CLIPBOARD,
            title: "Clipboard",
            glyph: Some('\u{E77F}'),
            is_ai: false,
            disabled_hint: Some("Record clipboard history is off under Calls and privacy."),
        },
        BarToolSpec {
            name: HomeLayout::MIXER,
            title: "Mixer",
            glyph: Some('\u{E995}'),
            is_ai: false,
            disabled_hint: Some("App volume mixer is switched off."),
        },
        BarToolSpec {
            name: HomeLayout::AI,
            title: "AI usage",
            glyph: None,
            is_ai: true,
            disabled_hint: Some("AI usage is off below."),
        },
        BarToolSpec {
            name: HomeLayout::COLOR_PICKER,
            title: "Color picker",
            glyph: Some('\u{EF3C}'),
            is_ai: false,
            disabled_hint: Some("Color picker is switched off."),
        },
        BarToolSpec {
            name: HomeLayout::BEAM,
            title: "Beam",
            glyph: Some('\u{E724}'),
            is_ai: false,
            disabled_hint: Some("Beam is off under Settings › Beam."),
        },
        BarToolSpec {
            name: HomeLayout::SETTINGS,
            title: "Settings",
            glyph: Some('\u{E713}'),
            is_ai: false,
            disabled_hint: None,
        },
    ]
}

fn describe_section(section: &str) -> (&'static str, &'static str, char, Color32) {
    match section {
        HomeLayout::TOOLS => (
            "Tool bar",
            "Notes, reminders, calculator and more, with the sleep timer",
            '\u{E71D}',
            Color32(0xFF5E_5CE6),
        ),
        HomeLayout::MAIN => (
            "Player and clock",
            "The music while it plays, otherwise the time, date and weather",
            '\u{E8D6}',
            Color32(0xFFFF_375F),
        ),
        HomeLayout::TODAY => (
            "Reminder and note",
            "Two cards, while no music plays",
            '\u{E787}',
            Color32(0xFFFF_9F0A),
        ),
        HomeLayout::LIVE => (
            "Activity",
            "Messages, downloads, drives, calls and the timer, when there are any",
            '\u{E7E7}',
            Color32(0xFF34_C759),
        ),
        HomeLayout::SHELF => (
            "Shelf",
            "Files parked on the notch, when there are any",
            '\u{E7B8}',
            Color32(0xFF8E_8E93),
        ),
        _ => (
            "Battery and volume",
            "Batteries, Bluetooth, sound output and the volume",
            '\u{E995}',
            Color32(0xFF0A_84FF),
        ),
    }
}

#[derive(Clone)]
struct AiTinyIcon {
    color: Color32,
    size: f32,
}

impl CustomControl for AiTinyIcon {
    fn measure(
        &self,
        known: taffy::Size<Option<f32>>,
        _available: taffy::Size<AvailableSpace>,
        _text: &mut holm_ui::TextEngine,
    ) -> taffy::Size<f32> {
        taffy::Size {
            width: known.width.unwrap_or(self.size),
            height: known.height.unwrap_or(self.size),
        }
    }

    fn paint(
        &self,
        bounds: Rect,
        list: &mut holm_ui::DisplayList,
        _text: &mut holm_ui::TextEngine,
    ) {
        AiMarks::paint(AiTool::ClaudeCode, bounds, Some(self.color), list);
    }
}

pub struct StartPageController {
    pub root: NodeId,
    pub selected_tool: String,
    list_node: NodeId,
    drop_line_node: NodeId,
    tool_strip_node: NodeId,
    show_tool_check: NodeId,
    show_tool_label: NodeId,
    tool_hint_node: NodeId,
    tool_left_btn: NodeId,
    tool_right_btn: NodeId,
    preview_host: NodeId,
    reset_btn: NodeId,
    switch_checks: HashMap<SettingKey, NodeId>,
    section_rows: Vec<(String, NodeId)>,
    preview_parts: HashMap<String, NodeId>,
    press_drag: Option<(String, NodeId, f32)>,
    dragging: bool,
    drop_index: isize,
    tool_chips: Vec<(String, NodeId)>,
    tool_press: Option<(String, NodeId, f32)>,
    tool_dragging: bool,
    events: Arc<Mutex<Vec<StartPageEvent>>>,
}

impl StartPageController {
    pub fn build(
        scene: &mut Scene,
        parent: NodeId,
        theme: &HubTheme,
        settings: &AppSettings,
    ) -> Self {
        let events = Arc::new(Mutex::new(Vec::new()));
        let look = &theme.look;
        let selected_tool = HomeLayout::NOTES.to_string();

        let root = scene.add_node(
            parent,
            Style {
                flex_direction: FlexDirection::Row,
                size: Size {
                    width: percent(1.0),
                    height: auto(),
                },
                gap: Size {
                    width: length(24.0),
                    height: length(0.0),
                },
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

        let left = scene.add_node(
            root,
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

        add_caption(scene, left, theme, "Sections, top to bottom");
        let list_card = make_card(scene, left, theme);
        let list_area = scene.add_node(
            list_card,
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
        let list_node = scene.add_node(
            list_area,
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
        let ev_mv = Arc::clone(&events);
        let ev_up = Arc::clone(&events);
        if let Some(n) = scene.nodes.get_mut(list_node) {
            n.handlers.on_pointer_move = Some(Arc::new(move |_, ev| {
                ev_mv
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push(StartPageEvent::DragMove(ev.y));
            }));
            n.handlers.on_pointer_up = Some(Arc::new(move |_, ev| {
                ev.capture = Some(false);
                ev_up
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push(StartPageEvent::DragEnd(ev.y));
            }));
        }
        let drop_line_node = scene.add_node(
            list_area,
            Style {
                position: Position::Absolute,
                inset: taffy::Rect {
                    left: length(8.0),
                    top: length(0.0),
                    right: length(8.0),
                    bottom: auto(),
                },
                size: Size {
                    width: auto(),
                    height: length(2.0),
                },
                display: Display::None,
                ..Default::default()
            },
            NodeKind::Container {
                bg: Some(Brush::Solid(theme.accent)),
                border: None,
                radii: [1.0; 4],
                shadow: None,
            },
        );
        if let Some(n) = scene.nodes.get_mut(drop_line_node) {
            n.handlers.transparent_to_hit = true;
        }
        add_note(
            scene,
            left,
            theme,
            "Drag a section to move it, or use its arrows. The eye hides a section, and the double arrow swaps its left and right side.",
        );

        // Tools card
        scene.add_node(
            left,
            Style {
                size: Size {
                    width: length(1.0),
                    height: length(18.0),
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
        add_caption(scene, left, theme, "Tool bar, left to right");
        let tool_card_outer = make_card(scene, left, theme);
        let tool_card = scene.add_node(
            tool_card_outer,
            Style {
                flex_direction: FlexDirection::Column,
                size: Size {
                    width: percent(1.0),
                    height: auto(),
                },
                padding: taffy::Rect {
                    left: length(look.pick(2.0, 12.0)),
                    top: length(look.pick(10.0, 12.0)),
                    right: length(look.pick(2.0, 12.0)),
                    bottom: length(10.0),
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
        let tool_row = scene.add_node(
            tool_card,
            Style {
                flex_direction: FlexDirection::Row,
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
        let tool_strip_node = scene.add_node(
            tool_row,
            Style {
                flex_direction: FlexDirection::Row,
                flex_wrap: FlexWrap::Wrap,
                flex_grow: 1.0,
                gap: Size {
                    width: length(2.0),
                    height: length(2.0),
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
        {
            let ev_tm = Arc::clone(&events);
            let ev_tu = Arc::clone(&events);
            if let Some(n) = scene.nodes.get_mut(tool_strip_node) {
                n.handlers.on_pointer_move = Some(Arc::new(move |_, ev| {
                    ev_tm
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .push(StartPageEvent::ToolDragMove(ev.x));
                }));
                n.handlers.on_pointer_up = Some(Arc::new(move |_, ev| {
                    ev_tu
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .push(StartPageEvent::ToolDragEnd(ev.x));
                }));
            }
        }
        let moves = scene.add_node(
            tool_row,
            Style {
                flex_direction: FlexDirection::Row,
                gap: Size {
                    width: length(2.0),
                    height: length(0.0),
                },
                margin: taffy::Rect {
                    left: length(10.0),
                    top: length(0.0),
                    right: length(0.0),
                    bottom: length(0.0),
                },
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
        let ev_l = Arc::clone(&events);
        let tool_left_btn = make_icon_button(
            scene,
            moves,
            theme,
            side_chevron_vector(true, look.ink),
            Arc::new(move || {
                ev_l.lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push(StartPageEvent::MoveTool(-1));
            }),
        );
        scene.set_tooltip(tool_left_btn, Some("Move left"));
        let ev_r = Arc::clone(&events);
        let tool_right_btn = make_icon_button(
            scene,
            moves,
            theme,
            side_chevron_vector(false, look.ink),
            Arc::new(move || {
                ev_r.lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push(StartPageEvent::MoveTool(1));
            }),
        );
        scene.set_tooltip(tool_right_btn, Some("Move right"));

        let ev_show = Arc::clone(&events);
        let (show_row, show_tool_check, show_tool_label) = make_checkbox_row(
            scene,
            tool_card,
            theme,
            "Show Notes in tool bar",
            true,
            12.0,
            taffy::Rect {
                left: length(2.0),
                top: length(8.0),
                right: length(0.0),
                bottom: length(0.0),
            },
            Arc::new(move || {
                ev_show
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push(StartPageEvent::ToggleShowSelectedTool);
            }),
        );
        let _ = show_row;

        let tool_hint_node = scene.add_node(
            tool_card,
            Style {
                margin: taffy::Rect {
                    left: length(2.0),
                    top: length(8.0),
                    right: length(0.0),
                    bottom: length(0.0),
                },
                display: Display::None,
                ..Default::default()
            },
            NodeKind::Text(Box::new(TextNodeData::new(
                "",
                TextStyle {
                    font_family: look.font_key().to_string(),
                    font_size: 12.0,
                    color: theme.dim,
                    ..TextStyle::default()
                },
            ))),
        );

        let mut switch_checks = HashMap::new();
        for sw in build_start_page_switches() {
            let key = sw.key;
            let on = key.get(settings, false);
            let ev_sw = Arc::clone(&events);
            let (_, check_box, _) = make_checkbox_row(
                scene,
                left,
                theme,
                sw.header,
                on,
                13.0,
                taffy::Rect {
                    left: length(4.0),
                    top: length(10.0),
                    right: length(0.0),
                    bottom: length(0.0),
                },
                Arc::new(move || {
                    ev_sw
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .push(StartPageEvent::ToggleStartSwitch(key));
                }),
            );
            switch_checks.insert(key, check_box);
            if let Some(help) = sw.help {
                add_note(scene, left, theme, help);
            }
        }

        // Right column: live 236px preview
        let right = scene.add_node(
            root,
            Style {
                flex_direction: FlexDirection::Column,
                size: Size {
                    width: length(PREVIEW_WIDTH),
                    height: auto(),
                },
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
        add_caption(scene, right, theme, "Preview");
        let preview_host = scene.add_node(
            right,
            Style {
                flex_direction: FlexDirection::Column,
                size: Size {
                    width: length(PREVIEW_WIDTH),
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
        add_note(
            scene,
            right,
            theme,
            "Without music. The activity and the shelf show only while there is something in them.",
        );
        let ev_reset = Arc::clone(&events);
        let reset_btn = make_action_button(
            scene,
            right,
            theme,
            "Reset to default",
            false,
            taffy::Rect {
                left: length(0.0),
                top: length(14.0),
                right: length(0.0),
                bottom: length(0.0),
            },
            Arc::new(move || {
                ev_reset
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push(StartPageEvent::ResetLayout);
            }),
        );

        let mut ctrl = Self {
            root,
            selected_tool,
            list_node,
            drop_line_node,
            tool_strip_node,
            show_tool_check,
            show_tool_label,
            tool_hint_node,
            tool_left_btn,
            tool_right_btn,
            preview_host,
            reset_btn,
            switch_checks,
            section_rows: Vec::new(),
            preview_parts: HashMap::new(),
            press_drag: None,
            dragging: false,
            drop_index: -1,
            tool_chips: Vec::new(),
            tool_press: None,
            tool_dragging: false,
            events,
        };
        ctrl.refresh(scene, theme, settings);
        ctrl
    }

    pub fn refresh(&mut self, scene: &mut Scene, theme: &HubTheme, settings: &AppSettings) {
        let layout = HomeLayout::read(settings);
        self.fill_sections(scene, theme, &layout);
        self.fill_tools(scene, theme, settings, &layout);
        self.rebuild_preview(scene, theme, settings, &layout);
        for (&key, &check_id) in &self.switch_checks {
            set_checkbox_visual(scene, check_id, theme, key.get(settings, false));
        }
        set_button_enabled(scene, self.reset_btn, !layout.is_usual());
    }

    /// Processes queued UI interactions; returns `true` when `AppSettings` was mutated and saved.
    pub fn drain_and_apply(
        &mut self,
        scene: &mut Scene,
        theme: &HubTheme,
        settings: &mut AppSettings,
        platform: &PlatformServices,
    ) -> bool {
        let evs: Vec<StartPageEvent> = {
            let mut g = self.events.lock().unwrap_or_else(|e| e.into_inner());
            std::mem::take(&mut *g)
        };
        if evs.is_empty() {
            return false;
        }
        let mut settings_changed = false;
        let mut ui_dirty = false;

        for ev in evs {
            match ev {
                StartPageEvent::MoveSection(sec, idx) => {
                    let layout = HomeLayout::read(settings).move_section(&sec, idx);
                    layout.write(settings);
                    settings_changed = true;
                }
                StartPageEvent::HideSection(sec, hide) => {
                    let layout = HomeLayout::read(settings).hide(&sec, hide);
                    layout.write(settings);
                    settings_changed = true;
                }
                StartPageEvent::SwapSection(sec, swap) => {
                    let layout = HomeLayout::read(settings).swap(&sec, swap);
                    layout.write(settings);
                    settings_changed = true;
                }
                StartPageEvent::HoverSection(sec, on) => {
                    if let Some(&frame) = self.preview_parts.get(&sec) {
                        let color = if on {
                            theme.accent
                        } else {
                            Color32::TRANSPARENT
                        };
                        if let Some(n) = scene.nodes.get_mut(frame)
                            && let NodeKind::Container { ref mut border, .. } = n.kind
                        {
                            *border = Some(BorderStyle {
                                brush: Brush::Solid(color),
                                width: 1.0,
                            });
                            scene.mark_dirty(frame, holm_ui::DirtyFlags::PAINT);
                        }
                    }
                }
                StartPageEvent::DragStart(sec, row_id, y) => {
                    self.press_drag = Some((sec, row_id, y));
                    self.dragging = false;
                    self.drop_index = -1;
                    scene.set_pointer_capture(Some(self.list_node));
                }
                StartPageEvent::DragMove(y) => {
                    if let Some((ref sec, row_id, start_y)) = self.press_drag {
                        if !self.dragging {
                            if (y - start_y).abs() < 4.0 {
                                continue;
                            }
                            self.dragging = true;
                        }
                        scene.set_transform(
                            row_id,
                            NodeTransform {
                                translate: [0.0, y - start_y],
                                opacity: 0.7,
                                ..Default::default()
                            },
                        );
                        let list_top = scene
                            .nodes
                            .get(self.list_node)
                            .map(|n| n.window_rect.y)
                            .unwrap_or(0.0);
                        let mut others = Vec::new();
                        let mut from_idx = 0usize;
                        for (i, (s, nid)) in self.section_rows.iter().enumerate() {
                            if s == sec {
                                from_idx = i;
                            } else {
                                others.push(*nid);
                            }
                        }
                        let mut drop_idx = 0usize;
                        for &nid in &others {
                            if let Some(n) = scene.nodes.get(nid) {
                                let mid = n.window_rect.y + n.window_rect.height * 0.5;
                                if mid < y {
                                    drop_idx += 1;
                                }
                            }
                        }
                        self.drop_index = drop_idx as isize;
                        let show_line = drop_idx != from_idx && !others.is_empty();
                        scene.set_visible(self.drop_line_node, show_line);
                        if show_line {
                            let line_y = if drop_idx < others.len() {
                                scene
                                    .nodes
                                    .get(others[drop_idx])
                                    .map(|n| n.window_rect.y - list_top)
                                    .unwrap_or(0.0)
                            } else {
                                others
                                    .last()
                                    .and_then(|&id| scene.nodes.get(id))
                                    .map(|n| n.window_rect.bottom() - list_top)
                                    .unwrap_or(0.0)
                            };
                            if let Some(n) = scene.nodes.get_mut(self.drop_line_node) {
                                let mut st = n.style.clone();
                                st.inset.top = length((line_y - 1.0).max(0.0));
                                scene.set_style(self.drop_line_node, st);
                            }
                        }
                    }
                }
                StartPageEvent::DragEnd(_y) => {
                    scene.set_pointer_capture(None);
                    scene.set_visible(self.drop_line_node, false);
                    if let Some((sec, row_id, _)) = self.press_drag.take() {
                        scene.set_transform(row_id, NodeTransform::default());
                        let from_idx = self
                            .section_rows
                            .iter()
                            .position(|(s, _)| s == &sec)
                            .map(|i| i as isize)
                            .unwrap_or(-1);
                        if self.dragging && self.drop_index >= 0 && self.drop_index != from_idx {
                            let layout =
                                HomeLayout::read(settings).move_section(&sec, self.drop_index);
                            layout.write(settings);
                            settings_changed = true;
                        }
                    }
                    self.dragging = false;
                    self.drop_index = -1;
                }
                StartPageEvent::SelectTool(name) => {
                    self.selected_tool = name;
                    ui_dirty = true;
                }
                StartPageEvent::ToolDragStart(name, chip_id, x) => {
                    self.tool_press = Some((name, chip_id, x));
                    self.tool_dragging = false;
                    scene.set_pointer_capture(Some(self.tool_strip_node));
                }
                StartPageEvent::ToolDragMove(x) => {
                    if let Some((_, chip_id, start_x)) = self.tool_press {
                        if !self.tool_dragging {
                            if (x - start_x).abs() < 4.0 {
                                continue;
                            }
                            self.tool_dragging = true;
                        }
                        scene.set_transform(
                            chip_id,
                            NodeTransform {
                                translate: [x - start_x, 0.0],
                                opacity: 0.7,
                                ..Default::default()
                            },
                        );
                    }
                }
                StartPageEvent::ToolDragEnd(x) => {
                    scene.set_pointer_capture(None);
                    let dragged = self.tool_dragging;
                    self.tool_dragging = false;
                    if let Some((name, chip_id, _)) = self.tool_press.take() {
                        scene.set_transform(chip_id, NodeTransform::default());
                        self.selected_tool = name.clone();
                        if dragged {
                            let idx = self
                                .tool_chips
                                .iter()
                                .filter(|(_, id)| *id != chip_id)
                                .filter(|(_, id)| {
                                    scene.nodes.get(*id).is_some_and(|n| {
                                        n.window_rect.x + n.window_rect.width * 0.5 < x
                                    })
                                })
                                .count();
                            let layout = HomeLayout::read(settings).move_tool(&name, idx as isize);
                            layout.write(settings);
                            settings_changed = true;
                        } else {
                            ui_dirty = true;
                        }
                    }
                }
                StartPageEvent::MoveTool(step) => {
                    let layout = HomeLayout::read(settings);
                    if let Some(idx) = layout
                        .tool_order
                        .iter()
                        .position(|t| t == &self.selected_tool)
                    {
                        let next = layout.move_tool(&self.selected_tool, idx as isize + step as isize);
                        next.write(settings);
                        settings_changed = true;
                    }
                }
                StartPageEvent::ToggleShowSelectedTool => {
                    let layout = HomeLayout::read(settings);
                    let currently_shown = bar_tools()
                        .iter()
                        .find(|t| t.name == self.selected_tool)
                        .is_some_and(|t| t.is_on(settings))
                        && !layout.is_tool_hidden(&self.selected_tool);
                    let next_show = !currently_shown;
                    if next_show
                        && let Some(spec) = bar_tools().iter().find(|t| t.name == self.selected_tool)
                        && !spec.is_on(settings)
                    {
                        spec.enable(settings);
                    }
                    let next = layout.hide_tool(&self.selected_tool, !next_show);
                    next.write(settings);
                    settings_changed = true;
                }
                StartPageEvent::ToggleStartSwitch(key) => {
                    let cur = key.get(settings, false);
                    key.set(settings, !cur, platform);
                    settings_changed = true;
                }
                StartPageEvent::ResetLayout => {
                    HomeLayout::usual().write(settings);
                    settings_changed = true;
                }
            }
        }

        if settings_changed {
            settings.save();
            self.refresh(scene, theme, settings);
        } else if ui_dirty {
            self.refresh(scene, theme, settings);
        }
        settings_changed
    }

    fn fill_sections(&mut self, scene: &mut Scene, theme: &HubTheme, layout: &HomeLayout) {
        self.press_drag = None;
        self.dragging = false;
        self.drop_index = -1;
        scene.set_visible(self.drop_line_node, false);
        self.section_rows.clear();
        clear_children(scene, self.list_node);

        let look = &theme.look;
        let order = &layout.sections;
        let count = order.len();
        for (i, sec) in order.iter().enumerate() {
            if look.instrument || i > 0 {
                scene.add_node(
                    self.list_node,
                    Style {
                        size: Size {
                            width: percent(1.0),
                            height: length(1.0),
                        },
                        margin: taffy::Rect {
                            left: length(look.pick(0.0, 69.0)),
                            top: length(0.0),
                            right: length(0.0),
                            bottom: length(0.0),
                        },
                        ..Default::default()
                    },
                    NodeKind::Container {
                        bg: Some(Brush::Solid(theme.line)),
                        border: None,
                        radii: [0.0; 4],
                        shadow: None,
                    },
                );
            }

            let (title, help, glyph, color) = describe_section(sec);
            let hidden = layout.is_hidden(sec);
            let row = scene.add_node(
                self.list_node,
                Style {
                    flex_direction: FlexDirection::Row,
                    align_items: AlignItems::CENTER,
                    size: Size {
                        width: percent(1.0),
                        height: auto(),
                    },
                    min_size: Size {
                        width: auto(),
                        height: length(40.0),
                    },
                    padding: taffy::Rect {
                        left: length(look.pick(2.0, 10.0)),
                        top: length(9.0),
                        right: length(look.pick(2.0, 10.0)),
                        bottom: length(9.0),
                    },
                    ..Default::default()
                },
                NodeKind::Container {
                    bg: None,
                    border: None,
                    radii: [if look.instrument {
                        0.0
                    } else {
                        theme.round(12.0) as f32
                    }; 4],
                    shadow: None,
                },
            );

            // 6-dot drag handle
            scene.add_node(
                row,
                Style {
                    size: Size {
                        width: length(7.0),
                        height: length(11.6),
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
                NodeKind::Vector(Box::new(drag_handle_vector(theme.faint))),
            );

            if !look.instrument {
                let tok = theme.icon_tile_tokens(color, 30.0);
                let tile = scene.add_node(
                    row,
                    Style {
                        size: Size {
                            width: length(tok.size),
                            height: length(tok.size),
                        },
                        justify_content: JustifyContent::CENTER,
                        align_items: AlignItems::CENTER,
                        margin: taffy::Rect {
                            left: length(0.0),
                            top: length(0.0),
                            right: length(12.0),
                            bottom: length(0.0),
                        },
                        flex_shrink: 0.0,
                        ..Default::default()
                    },
                    NodeKind::Container {
                        bg: tok.bg,
                        border: tok.border.map(|b| BorderStyle {
                            brush: Brush::Solid(b),
                            width: tok.border_thickness,
                        }),
                        radii: [tok.radius; 4],
                        shadow: None,
                    },
                );
                scene.add_node(
                    tile,
                    Style::default(),
                    NodeKind::Icon {
                        codepoint: glyph,
                        size: tok.glyph_size,
                        color: tok.glyph_color,
                    },
                );
                if hidden {
                    scene.set_transform(
                        tile,
                        NodeTransform {
                            opacity: 0.45,
                            ..Default::default()
                        },
                    );
                }
            }

            let words = scene.add_node(
                row,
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
            if hidden {
                scene.set_transform(
                    words,
                    NodeTransform {
                        opacity: 0.45,
                        ..Default::default()
                    },
                );
            }
            scene.add_node(
                words,
                Style::default(),
                NodeKind::Text(Box::new(TextNodeData::new(
                    if hidden {
                        format!("{} (hidden)", crate::l10n::L10n::t(title))
                    } else {
                        title.to_string()
                    },
                    TextStyle {
                        font_family: look.font_key().to_string(),
                        font_size: 14.0,
                        color: look.ink,
                        trimming: TextTrimming::CharacterEllipsis,
                        ..TextStyle::default()
                    },
                ))),
            );
            scene.add_node(
                words,
                Style {
                    margin: taffy::Rect {
                        left: length(0.0),
                        top: length(2.0),
                        right: length(0.0),
                        bottom: length(0.0),
                    },
                    ..Default::default()
                },
                NodeKind::Text(Box::new(TextNodeData::new(
                    help,
                    TextStyle {
                        font_family: look.font_key().to_string(),
                        font_size: 12.0,
                        color: theme.dim,
                        ..TextStyle::default()
                    },
                ))),
            );

            let actions = scene.add_node(
                row,
                Style {
                    flex_direction: FlexDirection::Row,
                    align_items: AlignItems::CENTER,
                    gap: Size {
                        width: length(2.0),
                        height: length(0.0),
                    },
                    margin: taffy::Rect {
                        left: length(8.0),
                        top: length(0.0),
                        right: length(0.0),
                        bottom: length(0.0),
                    },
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

            if HomeLayout::CAN_SWAP.contains(&sec.as_str()) {
                let swapped = layout.is_swapped(sec);
                let sec_swap = sec.clone();
                let ev_swap = Arc::clone(&self.events);
                let swap_btn = make_icon_button(
                    scene,
                    actions,
                    theme,
                    swap_icon_vector(if swapped { theme.accent } else { theme.dim }),
                    Arc::new(move || {
                        ev_swap
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .push(StartPageEvent::SwapSection(sec_swap.clone(), !swapped));
                    }),
                );
                scene.set_tooltip(swap_btn, Some(swap_tip(sec)));
                if swapped
                    && let Some(n) = scene.nodes.get_mut(swap_btn)
                    && let NodeKind::Container { ref mut bg, .. } = n.kind
                {
                    *bg = Some(theme.selected.clone());
                }
            } else {
                add_gap(scene, actions);
            }

            if HomeLayout::CAN_HIDE.contains(&sec.as_str()) {
                let sec_hide = sec.clone();
                let ev_hide = Arc::clone(&self.events);
                let hide_btn = make_glyph_button(
                    scene,
                    actions,
                    theme,
                    if hidden { '\u{E8F8}' } else { '\u{E7B3}' },
                    if hidden { theme.dim } else { look.ink },
                    Arc::new(move || {
                        ev_hide
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .push(StartPageEvent::HideSection(sec_hide.clone(), !hidden));
                    }),
                );
                scene.set_tooltip(hide_btn, Some(if hidden { "Show" } else { "Hide" }));
            } else {
                add_gap(scene, actions);
            }

            let sec_up = sec.clone();
            let ev_up = Arc::clone(&self.events);
            let up_btn = make_icon_button(
                scene,
                actions,
                theme,
                up_down_chevron_vector(true, look.ink),
                Arc::new(move || {
                    ev_up
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .push(StartPageEvent::MoveSection(sec_up.clone(), i as isize - 1));
                }),
            );
            scene.set_tooltip(up_btn, Some("Move up"));
            set_button_enabled(scene, up_btn, i > 0);

            let sec_dn = sec.clone();
            let ev_dn = Arc::clone(&self.events);
            let down_btn = make_icon_button(
                scene,
                actions,
                theme,
                up_down_chevron_vector(false, look.ink),
                Arc::new(move || {
                    ev_dn
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .push(StartPageEvent::MoveSection(sec_dn.clone(), i as isize + 1));
                }),
            );
            scene.set_tooltip(down_btn, Some("Move down"));
            set_button_enabled(scene, down_btn, i + 1 < count);

            let sec_enter = sec.clone();
            let sec_exit = sec.clone();
            let sec_drag = sec.clone();
            let ev_in = Arc::clone(&self.events);
            let ev_out = Arc::clone(&self.events);
            let ev_dn_drag = Arc::clone(&self.events);
            let hover_bg = theme.hover;
            if let Some(n) = scene.nodes.get_mut(row) {
                n.cursor = CursorKind::NsResize;
                n.handlers.on_pointer_enter = Some(Arc::new(move |_| {
                    ev_in
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .push(StartPageEvent::HoverSection(sec_enter.clone(), true));
                }));
                n.handlers.on_pointer_exit = Some(Arc::new(move |_| {
                    ev_out
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .push(StartPageEvent::HoverSection(sec_exit.clone(), false));
                }));
                let _ = hover_bg;
                n.handlers.on_pointer_down = Some(Arc::new(move |id, ev| {
                    if ev.button == Some(holm_ui::PointerButton::Left) {
                        ev.handled = true;
                        ev_dn_drag
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .push(StartPageEvent::DragStart(sec_drag.clone(), id, ev.y));
                    }
                }));
            }

            self.section_rows.push((sec.clone(), row));
        }
    }

    fn fill_tools(
        &mut self,
        scene: &mut Scene,
        theme: &HubTheme,
        settings: &AppSettings,
        layout: &HomeLayout,
    ) {
        self.tool_chips.clear();
        self.tool_press = None;
        self.tool_dragging = false;
        clear_children(scene, self.tool_strip_node);
        let look = &theme.look;
        let tools = bar_tools();

        for name in &layout.tool_order {
            let Some(spec) = tools.iter().find(|t| t.name == name) else {
                continue;
            };
            let picked = name == &self.selected_tool;
            let hidden = layout.is_tool_hidden(name);
            let on = spec.is_on(settings);

            let chip = scene.add_node(
                self.tool_strip_node,
                Style {
                    size: Size {
                        width: length(30.0),
                        height: length(30.0),
                    },
                    justify_content: JustifyContent::CENTER,
                    align_items: AlignItems::CENTER,
                    ..Default::default()
                },
                NodeKind::Container {
                    bg: if picked {
                        Some(theme.selected.clone())
                    } else {
                        None
                    },
                    border: Some(BorderStyle {
                        brush: Brush::Solid(if picked { theme.accent } else { theme.line }),
                        width: if picked { 1.5 } else { 1.0 },
                    }),
                    radii: [look.pick(2.0, theme.round(9.0) as f32); 4],
                    shadow: None,
                },
            );
            if !on || hidden {
                scene.set_transform(
                    chip,
                    NodeTransform {
                        opacity: 0.4,
                        ..Default::default()
                    },
                );
            }
            let icon_color = if picked { look.ink } else { theme.dim };
            if spec.is_ai {
                let ic = scene.add_node(
                    chip,
                    Style {
                        size: Size {
                            width: length(15.0),
                            height: length(15.0),
                        },
                        ..Default::default()
                    },
                    NodeKind::Custom(Box::new(AiTinyIcon {
                        color: icon_color,
                    size: 15.0,
                    })),
                );
                if let Some(n) = scene.nodes.get_mut(ic) {
                    n.handlers.transparent_to_hit = true;
                }
            } else if let Some(ch) = spec.glyph {
                let ic = scene.add_node(
                    chip,
                    Style::default(),
                    NodeKind::Icon {
                        codepoint: ch,
                        size: 15.0,
                        color: icon_color,
                    },
                );
                if let Some(n) = scene.nodes.get_mut(ic) {
                    n.handlers.transparent_to_hit = true;
                }
            }
            let nm = name.clone();
            let ev_drag = Arc::clone(&self.events);
            if let Some(n) = scene.nodes.get_mut(chip) {
                n.cursor = CursorKind::Pointer;
                n.handlers.on_pointer_down = Some(Arc::new(move |id, ev| {
                    if ev.button == Some(holm_ui::PointerButton::Left) {
                        ev.handled = true;
                        ev_drag
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .push(StartPageEvent::ToolDragStart(nm.clone(), id, ev.x));
                    }
                }));
            }
            let title = crate::l10n::L10n::t(spec.title);
            let tip = if hidden {
                format!("{title} (hidden)")
            } else if on {
                title
            } else {
                format!("{title} (switched off)")
            };
            scene.set_tooltip(chip, Some(&tip));
            self.tool_chips.push((name.clone(), chip));
        }

        let idx = layout
            .tool_order
            .iter()
            .position(|t| t == &self.selected_tool);
        set_button_enabled(scene, self.tool_left_btn, idx.is_some_and(|i| i > 0));
        set_button_enabled(
            scene,
            self.tool_right_btn,
            idx.is_some_and(|i| i + 1 < layout.tool_order.len()),
        );

        let chosen = tools.iter().find(|t| t.name == self.selected_tool);
        let chosen_on = chosen.is_some_and(|t| t.is_on(settings));
        let checked = chosen_on && !layout.is_tool_hidden(&self.selected_tool);
        let can_toggle = chosen_on || chosen.is_some_and(|t| t.can_enable());
        set_checkbox_visual(scene, self.show_tool_check, theme, checked);
        if let Some(n) = scene.nodes.get_mut(self.show_tool_check) {
            n.transform.opacity = if can_toggle { 1.0 } else { 0.4 };
        }
        let label = match chosen {
            Some(c) => crate::l10n::L10n::format_str("Show {0} in tool bar", &[&crate::l10n::L10n::t(c.title)]),
            None => "Show in tool bar".to_string(),
        };
        scene.set_text(self.show_tool_label, label);
        if let Some(c) = chosen
            && !chosen_on
            && let Some(hint) = c.disabled_hint
        {
            scene.set_text(self.tool_hint_node, hint);
            scene.set_visible(self.tool_hint_node, true);
        } else {
            scene.set_visible(self.tool_hint_node, false);
        }
    }

    fn rebuild_preview(
        &mut self,
        scene: &mut Scene,
        theme: &HubTheme,
        settings: &AppSettings,
        layout: &HomeLayout,
    ) {
        self.preview_parts.clear();
        clear_children(scene, self.preview_host);

        let look = &theme.look;
        let round = look.pick(4.0_f32, 22.0_f32);
        let edge_color = if look.current.edge != 0 {
            Color32(look.current.edge)
        } else {
            theme.edge
        };
        let box_node = scene.add_node(
            self.preview_host,
            Style {
                flex_direction: FlexDirection::Column,
                size: Size {
                    width: length(PREVIEW_WIDTH),
                    height: auto(),
                },
                padding: taffy::Rect {
                    left: length(16.0),
                    top: length(12.0),
                    right: length(16.0),
                    bottom: length(14.0),
                },
                ..Default::default()
            },
            NodeKind::Container {
                bg: Some(look.notch_fill()),
                border: Some(BorderStyle {
                    brush: Brush::Solid(edge_color),
                    width: 1.0,
                }),
                radii: [0.0, 0.0, round, round],
                shadow: None,
            },
        );
        if let Some(n) = scene.nodes.get_mut(box_node) {
            n.clip_to_bounds = true;
        }

        let shown: Vec<&str> = layout
            .sections
            .iter()
            .map(String::as_str)
            .filter(|s| !layout.is_hidden(s))
            .collect();
        let ink = look.ink;
        let dim = look.ink_a(0x99);
        let faint = look.ink_a(0x40);
        let fill = look.ink_a(0x1A);

        for (i, &sec) in shown.iter().enumerate() {
            let above = i > 0;
            let below = i + 1 < shown.len();
            let top_gap = if i == 0
                || sec == HomeLayout::STATUS
                || shown[i - 1] == HomeLayout::STATUS
            {
                0.0
            } else {
                5.0
            };
            let frame = scene.add_node(
                box_node,
                Style {
                    flex_direction: FlexDirection::Column,
                    size: Size {
                        width: percent(1.0),
                        height: auto(),
                    },
                    padding: taffy::Rect {
                        left: length(3.0),
                        top: length(2.0),
                        right: length(3.0),
                        bottom: length(2.0),
                    },
                    margin: taffy::Rect {
                        left: length(-4.0),
                        top: length(top_gap),
                        right: length(-4.0),
                        bottom: length(0.0),
                    },
                    ..Default::default()
                },
                NodeKind::Container {
                    bg: None,
                    border: Some(BorderStyle {
                        brush: Brush::Solid(Color32::TRANSPARENT),
                        width: 1.0,
                    }),
                    radii: [4.0; 4],
                    shadow: None,
                },
            );
            self.preview_parts.insert(sec.to_string(), frame);
            let swapped = layout.is_swapped(sec);

            match sec {
                HomeLayout::TOOLS => {
                    let row = scene.add_node(
                        frame,
                        Style {
                            flex_direction: FlexDirection::Row,
                            align_items: AlignItems::CENTER,
                            justify_content: if look.instrument {
                                JustifyContent::SPACE_BETWEEN
                            } else {
                                JustifyContent::CENTER
                            },
                            size: Size {
                                width: percent(1.0),
                                height: length(16.0),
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
                    let icons = scene.add_node(
                        row,
                        Style {
                            flex_direction: FlexDirection::Row,
                            align_items: AlignItems::CENTER,
                            gap: Size {
                                width: length(6.0),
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
                    for tname in &layout.tool_order {
                        if !layout.is_tool_hidden(tname)
                            && let Some(spec) = bar_tools().iter().find(|t| t.name == tname)
                            && spec.is_on(settings)
                        {
                            if spec.is_ai {
                                scene.add_node(
                                    icons,
                                    Style {
                                        size: Size {
                                            width: length(9.0),
                                            height: length(9.0),
                                        },
                                        ..Default::default()
                                    },
                                    NodeKind::Custom(Box::new(AiTinyIcon {
                                        color: dim,
                                        size: 9.0,
                                    })),
                                );
                            } else if let Some(ch) = spec.glyph {
                                scene.add_node(
                                    icons,
                                    Style::default(),
                                    NodeKind::Icon {
                                        codepoint: ch,
                                        size: 9.0,
                                        color: dim,
                                    },
                                );
                            }
                        }
                    }
                    scene.add_node(
                        row,
                        Style {
                            margin: taffy::Rect {
                                left: length(6.0),
                                top: length(0.0),
                                right: length(0.0),
                                bottom: length(0.0),
                            },
                            ..Default::default()
                        },
                        NodeKind::Icon {
                            codepoint: '\u{E708}',
                            size: 8.0,
                            color: faint,
                        },
                    );
                }
                HomeLayout::MAIN => {
                    let grid = scene.add_node(
                        frame,
                        Style {
                            flex_direction: FlexDirection::Row,
                            justify_content: JustifyContent::SPACE_BETWEEN,
                            align_items: AlignItems::FLEX_START,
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
                    let add_clock = |sc: &mut Scene| {
                        let col = sc.add_node(
                            grid,
                            Style {
                                flex_direction: FlexDirection::Column,
                                align_items: if swapped {
                                    AlignItems::FLEX_END
                                } else {
                                    AlignItems::FLEX_START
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
                        sc.add_node(
                            col,
                            Style::default(),
                            NodeKind::Text(Box::new(TextNodeData::new(
                                "09:41",
                                TextStyle {
                                    font_family: look.font_key().to_string(),
                                    font_size: 20.0,
                                    weight: 300,
                                    color: ink,
                                    ..TextStyle::default()
                                },
                            ))),
                        );
                        sc.add_node(
                            col,
                            Style {
                                size: Size {
                                    width: length(58.0),
                                    height: length(4.0),
                                },
                                margin: taffy::Rect {
                                    left: length(0.0),
                                    top: length(2.0),
                                    right: length(0.0),
                                    bottom: length(0.0),
                                },
                                ..Default::default()
                            },
                            NodeKind::Container {
                                bg: Some(Brush::Solid(faint)),
                                border: None,
                                radii: [2.0; 4],
                                shadow: None,
                            },
                        );
                    };
                    let add_weather = |sc: &mut Scene| {
                        let w = sc.add_node(
                            grid,
                            Style {
                                flex_direction: FlexDirection::Row,
                                align_items: AlignItems::CENTER,
                                margin: taffy::Rect {
                                    left: length(0.0),
                                    top: length(4.0),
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
                        sc.add_node(
                            w,
                            Style::default(),
                            NodeKind::Icon {
                                codepoint: '\u{E706}',
                                size: 11.0,
                                color: ink,
                            },
                        );
                        sc.add_node(
                            w,
                            Style {
                                margin: taffy::Rect {
                                    left: length(4.0),
                                    top: length(0.0),
                                    right: length(0.0),
                                    bottom: length(0.0),
                                },
                                ..Default::default()
                            },
                            NodeKind::Text(Box::new(TextNodeData::new(
                                "18°",
                                TextStyle {
                                    font_family: look.font_key().to_string(),
                                    font_size: 12.0,
                                    weight: 300,
                                    color: ink,
                                    ..TextStyle::default()
                                },
                            ))),
                        );
                    };
                    if swapped {
                        add_weather(scene);
                        add_clock(scene);
                    } else {
                        add_clock(scene);
                        add_weather(scene);
                    }
                }
                HomeLayout::TODAY => {
                    let row = scene.add_node(
                        frame,
                        Style {
                            flex_direction: FlexDirection::Row,
                            gap: Size {
                                width: length(5.0),
                                height: length(0.0),
                            },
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
                    let glyphs = if swapped {
                        ['\u{E70B}', '\u{EA8F}']
                    } else {
                        ['\u{EA8F}', '\u{E70B}']
                    };
                    for g in glyphs {
                        add_mini_card(scene, row, look, g, dim, fill, faint);
                    }
                }
                HomeLayout::LIVE => {
                    let mc = add_mini_card(
                        scene,
                        frame,
                        look,
                        '\u{E896}',
                        dim,
                        look.ink_a(0x10),
                        faint,
                    );
                    scene.set_transform(
                        mc,
                        NodeTransform {
                            opacity: 0.6,
                            ..Default::default()
                        },
                    );
                }
                HomeLayout::SHELF => {
                    let chips = scene.add_node(
                        frame,
                        Style {
                            flex_direction: FlexDirection::Row,
                            gap: Size {
                                width: length(4.0),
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
                    scene.set_transform(
                        chips,
                        NodeTransform {
                            opacity: 0.6,
                            ..Default::default()
                        },
                    );
                    for _ in 0..3 {
                        scene.add_node(
                            chips,
                            Style {
                                size: Size {
                                    width: length(30.0),
                                    height: length(12.0),
                                },
                                ..Default::default()
                            },
                            NodeKind::Container {
                                bg: Some(Brush::Solid(fill)),
                                border: None,
                                radii: [look.pick(1.0, 4.0); 4],
                                shadow: None,
                            },
                        );
                    }
                }
                _ => {
                    if above {
                        scene.add_node(
                            frame,
                            Style {
                                size: Size {
                                    width: percent(1.0),
                                    height: length(1.0),
                                },
                                margin: taffy::Rect {
                                    left: length(0.0),
                                    top: length(6.0),
                                    right: length(0.0),
                                    bottom: length(5.0),
                                },
                                ..Default::default()
                            },
                            NodeKind::Container {
                                bg: Some(Brush::Solid(fill)),
                                border: None,
                                radii: [0.0; 4],
                                shadow: None,
                            },
                        );
                    }
                    let row = scene.add_node(
                        frame,
                        Style {
                            flex_direction: FlexDirection::Row,
                            justify_content: JustifyContent::SPACE_BETWEEN,
                            align_items: AlignItems::CENTER,
                            size: Size {
                                width: percent(1.0),
                                height: length(14.0),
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
                    let add_bat = |sc: &mut Scene| {
                        let b = sc.add_node(
                            row,
                            Style {
                                flex_direction: FlexDirection::Row,
                                align_items: AlignItems::CENTER,
                                gap: Size {
                                    width: length(4.0),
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
                        let shell = sc.add_node(
                            b,
                            Style {
                                size: Size {
                                    width: length(14.0),
                                    height: length(7.0),
                                },
                                padding: taffy::Rect {
                                    left: length(1.0),
                                    top: length(1.0),
                                    right: length(1.0),
                                    bottom: length(1.0),
                                },
                                ..Default::default()
                            },
                            NodeKind::Container {
                                bg: None,
                                border: Some(BorderStyle {
                                    brush: Brush::Solid(dim),
                                    width: 1.0,
                                }),
                                radii: [1.5; 4],
                                shadow: None,
                            },
                        );
                        sc.add_node(
                            shell,
                            Style {
                                size: Size {
                                    width: length(8.0),
                                    height: percent(1.0),
                                },
                                ..Default::default()
                            },
                            NodeKind::Container {
                                bg: Some(Brush::Solid(dim)),
                                border: None,
                                radii: [0.5; 4],
                                shadow: None,
                            },
                        );
                        sc.add_node(
                            b,
                            Style::default(),
                            NodeKind::Text(Box::new(TextNodeData::new(
                                "85%",
                                TextStyle {
                                    font_family: look.font_key().to_string(),
                                    font_size: 8.0,
                                    weight: 600,
                                    color: ink,
                                    ..TextStyle::default()
                                },
                            ))),
                        );
                    };
                    let add_vol = |sc: &mut Scene| {
                        let v = sc.add_node(
                            row,
                            Style {
                                flex_direction: FlexDirection::Row,
                                align_items: AlignItems::CENTER,
                                gap: Size {
                                    width: length(4.0),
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
                        sc.add_node(
                            v,
                            Style::default(),
                            NodeKind::Icon {
                                codepoint: '\u{E995}',
                                size: 9.0,
                                color: dim,
                            },
                        );
                        let track = sc.add_node(
                            v,
                            Style {
                                size: Size {
                                    width: length(44.0),
                                    height: length(3.0),
                                },
                                ..Default::default()
                            },
                            NodeKind::Container {
                                bg: Some(Brush::Solid(fill)),
                                border: None,
                                radii: [1.5; 4],
                                shadow: None,
                            },
                        );
                        sc.add_node(
                            track,
                            Style {
                                size: Size {
                                    width: length(22.0),
                                    height: percent(1.0),
                                },
                                ..Default::default()
                            },
                            NodeKind::Container {
                                bg: Some(Brush::Solid(theme.accent)),
                                border: None,
                                radii: [1.5; 4],
                                shadow: None,
                            },
                        );
                    };
                    if swapped {
                        add_vol(scene);
                        add_bat(scene);
                    } else {
                        add_bat(scene);
                        add_vol(scene);
                    }
                    if below {
                        scene.add_node(
                            frame,
                            Style {
                                size: Size {
                                    width: percent(1.0),
                                    height: length(1.0),
                                },
                                margin: taffy::Rect {
                                    left: length(0.0),
                                    top: length(5.0),
                                    right: length(0.0),
                                    bottom: length(6.0),
                                },
                                ..Default::default()
                            },
                            NodeKind::Container {
                                bg: Some(Brush::Solid(fill)),
                                border: None,
                                radii: [0.0; 4],
                                shadow: None,
                            },
                        );
                    }
                }
            }
        }
    }
}

fn add_mini_card(
    scene: &mut Scene,
    parent: NodeId,
    look: &Look,
    glyph: char,
    dim: Color32,
    fill: Color32,
    faint: Color32,
) -> NodeId {
    let card = scene.add_node(
        parent,
        Style {
            flex_direction: FlexDirection::Row,
            align_items: AlignItems::CENTER,
            flex_grow: 1.0,
            flex_shrink: 1.0,
            size: Size {
                width: auto(),
                height: length(20.0),
            },
            padding: taffy::Rect {
                left: length(7.0),
                top: length(0.0),
                right: length(7.0),
                bottom: length(0.0),
            },
            gap: Size {
                width: length(5.0),
                height: length(0.0),
            },
            ..Default::default()
        },
        NodeKind::Container {
            bg: Some(Brush::Solid(fill)),
            border: None,
            radii: [look.pick(1.0, 6.0); 4],
            shadow: None,
        },
    );
    scene.add_node(
        card,
        Style::default(),
        NodeKind::Icon {
            codepoint: glyph,
            size: 8.0,
            color: dim,
        },
    );
    scene.add_node(
        card,
        Style {
            size: Size {
                width: length(40.0),
                height: length(4.0),
            },
            ..Default::default()
        },
        NodeKind::Container {
            bg: Some(Brush::Solid(faint)),
            border: None,
            radii: [2.0; 4],
            shadow: None,
        },
    );
    card
}

pub(crate) fn add_caption(scene: &mut Scene, parent: NodeId, theme: &HubTheme, title: &str) {
    scene.add_node(
        parent,
        Style {
            margin: taffy::Rect {
                left: length(4.0),
                top: length(0.0),
                right: length(0.0),
                bottom: length(6.0),
            },
            ..Default::default()
        },
        NodeKind::Text(Box::new(TextNodeData::new(
            title.to_uppercase(),
            TextStyle {
                font_family: theme.look.font_key().to_string(),
                font_size: 11.0,
                weight: 600,
                color: theme.dim,
                ..TextStyle::default()
            },
        ))),
    );
}

fn add_note(scene: &mut Scene, parent: NodeId, theme: &HubTheme, text: &str) {
    scene.add_node(
        parent,
        Style {
            margin: taffy::Rect {
                left: length(4.0),
                top: length(8.0),
                right: length(0.0),
                bottom: length(0.0),
            },
            ..Default::default()
        },
        NodeKind::Text(Box::new(TextNodeData::new(
            text,
            TextStyle {
                font_family: theme.look.font_key().to_string(),
                font_size: 12.0,
                color: theme.dim,
                ..TextStyle::default()
            },
        ))),
    );
}

fn make_card(scene: &mut Scene, parent: NodeId, theme: &HubTheme) -> NodeId {
    scene.add_node(
        parent,
        Style {
            flex_direction: FlexDirection::Column,
            size: Size {
                width: percent(1.0),
                height: auto(),
            },
            ..Default::default()
        },
        if theme.look.instrument {
            NodeKind::Container {
                bg: None,
                border: None,
                radii: [0.0; 4],
                shadow: None,
            }
        } else {
            NodeKind::Container {
                bg: Some(theme.card.clone()),
                border: if theme.look.aero {
                    Some(BorderStyle {
                        brush: Brush::Solid(theme.line),
                        width: 1.0,
                    })
                } else {
                    None
                },
                radii: [theme.round(12.0) as f32; 4],
                shadow: None,
            }
        },
    )
}

fn add_gap(scene: &mut Scene, parent: NodeId) {
    scene.add_node(
        parent,
        Style {
            size: Size {
                width: length(28.0),
                height: length(28.0),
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
}

/// C# `StartPage.SwapTip`.
fn swap_tip(section: &str) -> &'static str {
    match section {
        HomeLayout::MAIN => "Swap sides: the weather left of the clock, the cover right of the title",
        HomeLayout::TODAY => "Swap sides: the note first",
        _ => "Swap sides: the volume on the left",
    }
}

fn make_icon_button(
    scene: &mut Scene,
    parent: NodeId,
    theme: &HubTheme,
    vector: VectorNodeData,
    on_click: Arc<dyn Fn() + Send + Sync>,
) -> NodeId {
    let btn = scene.add_node(
        parent,
        Style {
            size: Size {
                width: length(28.0),
                height: length(28.0),
            },
            justify_content: JustifyContent::CENTER,
            align_items: AlignItems::CENTER,
            ..Default::default()
        },
        NodeKind::Container {
            bg: None,
            border: None,
            radii: [theme.look.pick(2.0, theme.round(7.0) as f32); 4],
            shadow: None,
        },
    );
    let inner = scene.add_node(
        btn,
        Style {
            size: Size {
                width: length(14.0),
                height: length(14.0),
            },
            ..Default::default()
        },
        NodeKind::Vector(Box::new(vector)),
    );
    if let Some(n) = scene.nodes.get_mut(inner) {
        n.handlers.transparent_to_hit = true;
    }
    if let Some(n) = scene.nodes.get_mut(btn) {
        n.cursor = CursorKind::Pointer;
        n.handlers.on_pointer_down = Some(Arc::new(|_, ev| {
            ev.handled = true;
        }));
        n.handlers.on_click = Some(Arc::new(move |_, ev| {
            ev.handled = true;
            on_click();
        }));
    }
    btn
}

fn make_glyph_button(
    scene: &mut Scene,
    parent: NodeId,
    theme: &HubTheme,
    glyph: char,
    color: Color32,
    on_click: Arc<dyn Fn() + Send + Sync>,
) -> NodeId {
    let btn = scene.add_node(
        parent,
        Style {
            size: Size {
                width: length(28.0),
                height: length(28.0),
            },
            justify_content: JustifyContent::CENTER,
            align_items: AlignItems::CENTER,
            ..Default::default()
        },
        NodeKind::Container {
            bg: None,
            border: None,
            radii: [theme.look.pick(2.0, theme.round(7.0) as f32); 4],
            shadow: None,
        },
    );
    let inner = scene.add_node(
        btn,
        Style::default(),
        NodeKind::Icon {
            codepoint: glyph,
            size: 14.0,
            color,
        },
    );
    if let Some(n) = scene.nodes.get_mut(inner) {
        n.handlers.transparent_to_hit = true;
    }
    if let Some(n) = scene.nodes.get_mut(btn) {
        n.cursor = CursorKind::Pointer;
        n.handlers.on_pointer_down = Some(Arc::new(|_, ev| {
            ev.handled = true;
        }));
        n.handlers.on_click = Some(Arc::new(move |_, ev| {
            ev.handled = true;
            on_click();
        }));
    }
    btn
}

pub(crate) fn set_button_enabled(scene: &mut Scene, btn: NodeId, enabled: bool) {
    scene.set_transform(
        btn,
        NodeTransform {
            opacity: if enabled { 1.0 } else { 0.35 },
            ..Default::default()
        },
    );
    if let Some(n) = scene.nodes.get_mut(btn) {
        n.handlers.transparent_to_hit = !enabled;
    }
}

pub(crate) fn make_action_button(
    scene: &mut Scene,
    parent: NodeId,
    theme: &HubTheme,
    label: &str,
    primary: bool,
    margin: taffy::Rect<LengthPercentageAuto>,
    on_click: Arc<dyn Fn() + Send + Sync>,
) -> NodeId {
    let tok = theme.action_tokens(primary);
    let btn = scene.add_node(
        parent,
        Style {
            min_size: Size {
                width: auto(),
                height: length(tok.min_height),
            },
            justify_content: JustifyContent::CENTER,
            align_items: AlignItems::CENTER,
            padding: taffy::Rect {
                left: length(tok.pad[0]),
                top: length(tok.pad[1]),
                right: length(tok.pad[2]),
                bottom: length(tok.pad[3]),
            },
            margin,
            ..Default::default()
        },
        NodeKind::Container {
            bg: Some(tok.bg),
            border: Some(BorderStyle {
                brush: Brush::Solid(tok.border),
                width: tok.border_thickness,
            }),
            radii: [tok.radius; 4],
            shadow: None,
        },
    );
    let txt = scene.add_node(
        btn,
        Style::default(),
        NodeKind::Text(Box::new(TextNodeData::new(
            label,
            TextStyle {
                font_family: theme.look.font_key().to_string(),
                font_size: tok.font_size,
                weight: tok.font_weight,
                color: tok.fg,
                ..TextStyle::default()
            },
        ))),
    );
    if let Some(n) = scene.nodes.get_mut(txt) {
        n.handlers.transparent_to_hit = true;
    }
    if let Some(n) = scene.nodes.get_mut(btn) {
        n.cursor = CursorKind::Pointer;
        n.handlers.on_pointer_down = Some(Arc::new(|_, ev| {
            ev.handled = true;
        }));
        n.handlers.on_click = Some(Arc::new(move |_, ev| {
            ev.handled = true;
            on_click();
        }));
    }
    btn
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn make_checkbox_row(
    scene: &mut Scene,
    parent: NodeId,
    theme: &HubTheme,
    label: &str,
    checked: bool,
    font_size: f32,
    margin: taffy::Rect<LengthPercentageAuto>,
    on_click: Arc<dyn Fn() + Send + Sync>,
) -> (NodeId, NodeId, NodeId) {
    let row = scene.add_node(
        parent,
        Style {
            flex_direction: FlexDirection::Row,
            align_items: AlignItems::CENTER,
            gap: Size {
                width: length(8.0),
                height: length(0.0),
            },
            margin,
            ..Default::default()
        },
        NodeKind::Container {
            bg: None,
            border: None,
            radii: [0.0; 4],
            shadow: None,
        },
    );
    let box_node = scene.add_node(
        row,
        Style {
            size: Size {
                width: length(18.0),
                height: length(18.0),
            },
            justify_content: JustifyContent::CENTER,
            align_items: AlignItems::CENTER,
            flex_shrink: 0.0,
            ..Default::default()
        },
        NodeKind::Container {
            bg: Some(Brush::Solid(if checked {
                theme.accent
            } else {
                Color32::TRANSPARENT
            })),
            border: Some(BorderStyle {
                brush: Brush::Solid(if checked {
                    theme.accent
                } else {
                    theme.dim
                }),
                width: 1.5,
            }),
            radii: [theme.round(4.0) as f32; 4],
            shadow: None,
        },
    );
    let check_icon = scene.add_node(
        box_node,
        Style {
            display: if checked { Display::Flex } else { Display::None },
            ..Default::default()
        },
        NodeKind::Icon {
            codepoint: '\u{E73E}',
            size: 11.0,
            color: theme.on_accent,
        },
    );
    if let Some(n) = scene.nodes.get_mut(check_icon) {
        n.handlers.transparent_to_hit = true;
    }
    if let Some(n) = scene.nodes.get_mut(box_node) {
        n.handlers.transparent_to_hit = true;
    }
    let label_node = scene.add_node(
        row,
        Style {
            flex_shrink: 1.0,
            ..Default::default()
        },
        NodeKind::Text(Box::new(TextNodeData::new(
            label,
            TextStyle {
                font_family: theme.look.font_key().to_string(),
                font_size,
                color: theme.look.ink,
                ..TextStyle::default()
            },
        ))),
    );
    if let Some(n) = scene.nodes.get_mut(label_node) {
        n.handlers.transparent_to_hit = true;
    }
    if let Some(n) = scene.nodes.get_mut(row) {
        n.cursor = CursorKind::Pointer;
        n.handlers.on_click = Some(Arc::new(move |_, ev| {
            ev.handled = true;
            on_click();
        }));
    }
    (row, box_node, label_node)
}

pub(crate) fn set_checkbox_visual(
    scene: &mut Scene,
    box_node: NodeId,
    theme: &HubTheme,
    checked: bool,
) {
    let check_icon = scene
        .nodes
        .get(box_node)
        .and_then(|n| n.children.first().copied());
    if let Some(n) = scene.nodes.get_mut(box_node)
        && let NodeKind::Container {
            ref mut bg,
            ref mut border,
            ..
        } = n.kind
    {
        *bg = Some(Brush::Solid(if checked {
            theme.accent
        } else {
            Color32::TRANSPARENT
        }));
        *border = Some(BorderStyle {
            brush: Brush::Solid(if checked {
                theme.accent
            } else {
                theme.dim
            }),
            width: 1.5,
        });
        scene.mark_dirty(box_node, holm_ui::DirtyFlags::PAINT);
    }
    if let Some(ic) = check_icon {
        scene.set_visible(ic, checked);
    }
}

fn drag_handle_vector(color: Color32) -> VectorNodeData {
    let mut pb = VectorPathBuilder::new();
    for y in [0.0_f32, 4.6, 9.2] {
        for x in [0.0_f32, 4.6] {
            pb.move_to([x, y])
                .line_to([x + 2.4, y])
                .line_to([x + 2.4, y + 2.4])
                .line_to([x, y + 2.4])
                .close();
        }
    }
    VectorNodeData {
        path: pb.build(),
        fill: Some(Brush::Solid(color)),
        even_odd: false,
        stroke: None,
        glow: None,
    }
}

fn up_down_chevron_vector(up: bool, color: Color32) -> VectorNodeData {
    let mut pb = VectorPathBuilder::new();
    if up {
        pb.move_to([2.0, 9.0]).line_to([7.0, 4.0]).line_to([12.0, 9.0]);
    } else {
        pb.move_to([2.0, 4.0]).line_to([7.0, 9.0]).line_to([12.0, 4.0]);
    }
    VectorNodeData {
        path: pb.build(),
        fill: None,
        even_odd: false,
        stroke: Some((Brush::Solid(color), 1.6, LineCap::Round, LineJoin::Round)),
        glow: None,
    }
}

fn side_chevron_vector(left: bool, color: Color32) -> VectorNodeData {
    let mut pb = VectorPathBuilder::new();
    if left {
        pb.move_to([9.0, 2.0]).line_to([4.0, 7.0]).line_to([9.0, 12.0]);
    } else {
        pb.move_to([4.0, 2.0]).line_to([9.0, 7.0]).line_to([4.0, 12.0]);
    }
    VectorNodeData {
        path: pb.build(),
        fill: None,
        even_odd: false,
        stroke: Some((Brush::Solid(color), 1.6, LineCap::Round, LineJoin::Round)),
        glow: None,
    }
}

fn swap_icon_vector(color: Color32) -> VectorNodeData {
    let mut pb = VectorPathBuilder::new();
    pb.move_to([1.0, 4.5])
        .line_to([13.0, 4.5])
        .move_to([10.0, 1.5])
        .line_to([13.0, 4.5])
        .line_to([10.0, 7.5])
        .move_to([13.0, 10.5])
        .line_to([1.0, 10.5])
        .move_to([4.0, 7.5])
        .line_to([1.0, 10.5])
        .line_to([4.0, 13.5]);
    VectorNodeData {
        path: pb.build(),
        fill: None,
        even_odd: false,
        stroke: Some((Brush::Solid(color), 1.5, LineCap::Round, LineJoin::Round)),
        glow: None,
    }
}

#[allow(dead_code)]
fn _unused_designs_import_check() {
    let _ = Designs::built_in().len();
}

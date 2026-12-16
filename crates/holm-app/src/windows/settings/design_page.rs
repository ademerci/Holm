//! `Settings › Design`: 24 built-in + imported `custom-*.json` design tiles
//! (`Classic` & `Instrument`), accent colour dots + custom `#RRGGBB` + screen pipette,
//! JSON import, AI prompt copy, and restart notice (`Holm.App/NotchWindow.Design.cs`).

use std::path::Path;
use std::sync::{Arc, Mutex};

use holm_core::design::{Design, Designs};
use holm_core::settings::AppSettings;
use holm_ui::display_list::{Brush, Color32};
use holm_ui::text::{TextStyle, TextTrimming};
use holm_ui::{
    BorderStyle, CursorKind, DesignDetail, DirtyFlags, DotMatrix, HubTheme, Look, NodeId,
    NodeKind, PrismGlass, Scene, TextInputState, TextNodeData,
};
use taffy::prelude::*;

use crate::host::HostClipboard;
use crate::windows::notch::home::clear_children;
use crate::windows::settings::start_page::{add_caption, make_action_button};

pub const ACCENT_CHOICES: &[(&str, u32)] = &[
    ("Blue", 0xFF0A_84FF),
    ("Purple", 0xFFBF_5AF2),
    ("Pink", 0xFFFF_375F),
    ("Red", 0xFFFF_453A),
    ("Orange", 0xFFFF_9F0A),
    ("Yellow", 0xFFFF_D60A),
    ("Green", 0xFF30_D158),
    ("Graphite", 0xFF8E_8E93),
];

pub fn design_prompt() -> String {
    let ids: Vec<&str> = Designs::built_in().iter().map(|d| d.id.as_str()).collect();
    format!(
        "Write a design for Holm, a notch app for Windows and Linux, as one JSON object. Holm imports it in Settings › Design.\n\
Only \"name\" is required. Colours are \"#RRGGBB\" or \"#AARRGGBB\" (alpha first). Keys:\n\
- \"name\": up to 40 characters; \"description\": one short line\n\
- \"base\": the built-in design to start from: {}\n\
- \"layout\": \"classic\" (icons, round) or \"instrument\" (tools as words, small corners)\n\
- \"fill\": the notch's colour, or a list of 2-8 colours for a gradient; \"fillKind\": \"vertical\", \"diagonal\" or \"conic\"\n\
- \"edge\": a line around the notch and window; \"edgeWidth\": 0-4; \"glow\": true to make the edge glow\n\
- \"ink\": text and icons; \"accent\": buttons, switches, progress; \"toggle\": switches when on, if not the accent\n\
- \"panel\", \"sidebar\", \"card\", \"line\", \"dim\" (secondary text), \"faint\": the Holm window\n\
- \"corners\": 0-30; \"glass\": true for a frosted window; \"shadow\": a hard shadow colour\n\
- \"font\": \"sans\", \"mono\", \"serif\", \"plex\" (IBM Plex Mono) or \"spectral\" (Spectral serif); \"caps\": true for headings in capitals\n\
- \"coverColors\": true to wash the notch in the playing song's cover colours\n\
Keep \"ink\" readable on \"fill\" and \"panel\". Answer with the JSON only.\n\
The design I want:",
        ids.join(", ")
    )
}

#[derive(Debug, Clone)]
pub enum DesignPageEvent {
    PickDesign(String),
    SetAccent(String),
    CommitHex(String),
    PickFromScreen,
    ImportDesign,
    CopyAiPrompt,
    RestartNow,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DesignPageAction {
    OpenColorPickerForDesign,
    PickDesignFile,
    RestartApp,
}

pub struct DesignPageController {
    pub root: NodeId,
    pub chosen_id: String,
    pub restart_banner_visible: bool,
    restart_banner: NodeId,
    tiles_node: NodeId,
    dots_node: NodeId,
    hex_input: NodeId,
    status_node: NodeId,
    events: Arc<Mutex<Vec<DesignPageEvent>>>,
}

impl DesignPageController {
    pub fn build(
        scene: &mut Scene,
        parent: NodeId,
        theme: &HubTheme,
        settings: &AppSettings,
    ) -> Self {
        let events = Arc::new(Mutex::new(Vec::new()));
        let look = &theme.look;
        let chosen_id = look.current.id.clone();

        let root = scene.add_node(
            parent,
            Style {
                flex_direction: FlexDirection::Column,
                size: Size {
                    width: percent(1.0),
                    height: auto(),
                },
                gap: Size {
                    width: length(0.0),
                    height: length(8.0),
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

        let restart_banner = scene.add_node(
            root,
            Style {
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::CENTER,
                justify_content: JustifyContent::SPACE_BETWEEN,
                size: Size {
                    width: percent(1.0),
                    height: auto(),
                },
                padding: taffy::Rect {
                    left: length(16.0),
                    top: length(12.0),
                    right: length(16.0),
                    bottom: length(12.0),
                },
                margin: taffy::Rect {
                    left: length(0.0),
                    top: length(0.0),
                    right: length(0.0),
                    bottom: length(10.0),
                },
                display: Display::None,
                ..Default::default()
            },
            NodeKind::Container {
                bg: Some(theme.card.clone()),
                border: None,
                radii: [theme.round(12.0) as f32; 4],
                shadow: None,
            },
        );
        scene.add_node(
            restart_banner,
            Style {
                flex_grow: 1.0,
                flex_shrink: 1.0,
                ..Default::default()
            },
            NodeKind::Text(Box::new(TextNodeData::new(
                "Holm shows the new look after a restart.",
                TextStyle {
                    font_family: look.font_key().to_string(),
                    font_size: 13.0,
                    color: look.ink,
                    ..TextStyle::default()
                },
            ))),
        );
        let ev_rst = Arc::clone(&events);
        make_action_button(
            scene,
            restart_banner,
            theme,
            "Restart now",
            true,
            taffy::Rect::zero(),
            Arc::new(move || {
                ev_rst
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push(DesignPageEvent::RestartNow);
            }),
        );

        // Designs grid
        add_caption(scene, root, theme, "Design");
        let tiles_node = scene.add_node(
            root,
            Style {
                flex_direction: FlexDirection::Row,
                flex_wrap: FlexWrap::Wrap,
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

        // Accent colour section
        scene.add_node(
            root,
            Style {
                size: Size {
                    width: length(1.0),
                    height: length(10.0),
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
        add_caption(scene, root, theme, "Accent colour");
        let dots_node = scene.add_node(
            root,
            Style {
                flex_direction: FlexDirection::Row,
                flex_wrap: FlexWrap::Wrap,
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

        let accent_row = scene.add_node(
            root,
            Style {
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::CENTER,
                gap: Size {
                    width: length(10.0),
                    height: length(0.0),
                },
                margin: taffy::Rect {
                    left: length(0.0),
                    top: length(8.0),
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
        scene.add_node(
            accent_row,
            Style::default(),
            NodeKind::Text(Box::new(TextNodeData::new(
                "Your own:",
                TextStyle {
                    font_family: look.font_key().to_string(),
                    font_size: 13.0,
                    color: theme.dim,
                    ..TextStyle::default()
                },
            ))),
        );

        let ft = theme.field_tokens();
        let hex_box = scene.add_node(
            accent_row,
            Style {
                size: Size {
                    width: length(110.0),
                    height: length(32.0),
                },
                padding: taffy::Rect {
                    left: length(ft.pad[0]),
                    top: length(ft.pad[1]),
                    right: length(ft.pad[0]),
                    bottom: length(ft.pad[1]),
                },
                justify_content: JustifyContent::CENTER,
                ..Default::default()
            },
            NodeKind::Container {
                bg: Some(Brush::Solid(ft.fill)),
                border: Some(BorderStyle {
                    brush: Brush::Solid(ft.border),
                    width: 1.0,
                }),
                radii: [ft.radius; 4],
                shadow: None,
            },
        );
        let hex_input = scene.add_node(
            hex_box,
            Style {
                size: Size {
                    width: percent(1.0),
                    height: percent(1.0),
                },
                ..Default::default()
            },
            NodeKind::TextInput(TextInputState {
                text: settings.accent_color.clone(),
                placeholder: "#RRGGBB".to_string(),
                multiline: false,
                submit_on_enter: true,
                max_length: Some(9),
                style: TextStyle {
                    font_family: look.font_key().to_string(),
                    font_size: ft.font_size,
                    color: ft.fg,
                    ..TextStyle::default()
                },
                caret_color: Some(theme.accent),
                selection_color: Some(ft.selection),
                ..Default::default()
            }),
        );
        let ev_sub = Arc::clone(&events);
        let ev_blur = Arc::clone(&events);
        if let Some(n) = scene.nodes.get_mut(hex_input) {
            n.handlers.on_submit = Some(Arc::new(move |_, txt| {
                ev_sub
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push(DesignPageEvent::CommitHex(txt.to_string()));
            }));
            n.handlers.on_blur = Some(Arc::new(move |_| {
                ev_blur
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push(DesignPageEvent::CommitHex(String::new()));
            }));
        }
        let ev_pick = Arc::clone(&events);
        make_action_button(
            scene,
            accent_row,
            theme,
            "Pick from screen",
            false,
            taffy::Rect::zero(),
            Arc::new(move || {
                ev_pick
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push(DesignPageEvent::PickFromScreen);
            }),
        );

        // Your own designs section
        scene.add_node(
            root,
            Style {
                size: Size {
                    width: length(1.0),
                    height: length(10.0),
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
        add_caption(scene, root, theme, "Your own designs");
        scene.add_node(
            root,
            Style::default(),
            NodeKind::Text(Box::new(TextNodeData::new(
                "A design is a small JSON file. Copy the prompt, add what you'd like, and let an AI write it; then import the file.",
                TextStyle {
                    font_family: look.font_key().to_string(),
                    font_size: 13.0,
                    color: theme.dim,
                    ..TextStyle::default()
                },
            ))),
        );
        let import_row = scene.add_node(
            root,
            Style {
                flex_direction: FlexDirection::Row,
                gap: Size {
                    width: length(10.0),
                    height: length(0.0),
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
        let ev_imp = Arc::clone(&events);
        make_action_button(
            scene,
            import_row,
            theme,
            "Import a design…",
            true,
            taffy::Rect::zero(),
            Arc::new(move || {
                ev_imp
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push(DesignPageEvent::ImportDesign);
            }),
        );
        let ev_cp = Arc::clone(&events);
        make_action_button(
            scene,
            import_row,
            theme,
            "Copy AI prompt",
            false,
            taffy::Rect::zero(),
            Arc::new(move || {
                ev_cp
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push(DesignPageEvent::CopyAiPrompt);
            }),
        );

        let status_node = scene.add_node(
            root,
            Style {
                display: Display::None,
                ..Default::default()
            },
            NodeKind::Text(Box::new(TextNodeData::new(
                "",
                TextStyle {
                    font_family: look.font_key().to_string(),
                    font_size: 13.0,
                    color: theme.dim,
                    ..TextStyle::default()
                },
            ))),
        );

        let ctrl = Self {
            root,
            chosen_id,
            restart_banner_visible: false,
            restart_banner,
            tiles_node,
            dots_node,
            hex_input,
            status_node,
            events,
        };
        ctrl.fill_tiles(scene, theme, &Designs::load_imported());
        ctrl.fill_dots(scene, theme, settings);
        ctrl
    }

    pub fn fill_tiles(&self, scene: &mut Scene, theme: &HubTheme, imported: &[Design]) {
        clear_children(scene, self.tiles_node);
        for design in Designs::built_in().iter().chain(imported.iter()) {
            let chosen = design.id == self.chosen_id;
            let tile = build_design_tile(scene, self.tiles_node, theme, design, chosen);
            let did = design.id.clone();
            let ev_pick = Arc::clone(&self.events);
            if let Some(n) = scene.nodes.get_mut(tile) {
                n.cursor = CursorKind::Pointer;
                n.handlers.on_click = Some(Arc::new(move |_, ev| {
                    ev.handled = true;
                    ev_pick
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .push(DesignPageEvent::PickDesign(did.clone()));
                }));
            }
        }
    }

    pub fn fill_dots(&self, scene: &mut Scene, theme: &HubTheme, settings: &AppSettings) {
        clear_children(scene, self.dots_node);
        let ev_own = Arc::clone(&self.events);
        make_action_button(
            scene,
            self.dots_node,
            theme,
            "The design's own",
            false,
            taffy::Rect {
                left: length(0.0),
                top: length(0.0),
                right: length(12.0),
                bottom: length(0.0),
            },
            Arc::new(move || {
                ev_own
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push(DesignPageEvent::SetAccent(String::new()));
            }),
        );

        for &(name, color) in ACCENT_CHOICES {
            let val = format!("#{:06X}", color & 0x00FF_FFFF);
            let on = settings.accent_color.eq_ignore_ascii_case(&val);
            let dot = scene.add_node(
                self.dots_node,
                Style {
                    size: Size {
                        width: length(28.0),
                        height: length(28.0),
                    },
                    margin: taffy::Rect {
                        left: length(0.0),
                        top: length(0.0),
                        right: length(10.0),
                        bottom: length(0.0),
                    },
                    ..Default::default()
                },
                NodeKind::Container {
                    bg: Some(Brush::Solid(Color32(color))),
                    border: Some(BorderStyle {
                        brush: Brush::Solid(if on {
                            theme.look.ink
                        } else {
                            Color32::TRANSPARENT
                        }),
                        width: 2.0,
                    }),
                    radii: [14.0; 4],
                    shadow: None,
                },
            );
            scene.set_tooltip(dot, Some(name));
            let ev_dot = Arc::clone(&self.events);
            if let Some(n) = scene.nodes.get_mut(dot) {
                n.cursor = CursorKind::Pointer;
                n.handlers.on_click = Some(Arc::new(move |_, ev| {
                    ev.handled = true;
                    ev_dot
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .push(DesignPageEvent::SetAccent(val.clone()));
                }));
            }
        }
    }

    pub fn set_accent_color(
        &mut self,
        scene: &mut Scene,
        theme: &HubTheme,
        settings: &mut AppSettings,
        value: &str,
    ) {
        settings.accent_color = value.to_string();
        settings.save();
        self.set_hex_input_text(scene, value);
        self.mark_changed(scene);
        self.fill_dots(scene, theme, settings);
    }

    pub fn apply_picked_hex(
        &mut self,
        scene: &mut Scene,
        theme: &HubTheme,
        settings: &mut AppSettings,
        picked: &str,
    ) -> bool {
        if let Some(c) = Designs::try_color(picked) {
            let norm = format!("#{:06X}", c & 0x00FF_FFFF);
            self.set_accent_color(scene, theme, settings, &norm);
            true
        } else {
            false
        }
    }

    pub fn import_design_from_path(
        &mut self,
        scene: &mut Scene,
        theme: &HubTheme,
        settings: &mut AppSettings,
        path: &Path,
        designs_dir: Option<&Path>,
    ) -> Result<Design, String> {
        let res = match designs_dir {
            Some(dir) => Designs::import_into(path, dir),
            None => Designs::import(path),
        };
        match res {
            Ok(design) => {
                self.chosen_id = design.id.clone();
                settings.design = design.id.clone();
                settings.save();
                self.mark_changed(scene);
                let imported = match designs_dir {
                    Some(dir) => Designs::load_imported_in(dir),
                    None => Designs::load_imported(),
                };
                self.fill_tiles(scene, theme, &imported);
                self.set_status(scene, &crate::l10n::L10n::format_str("“{0}” is imported and chosen.", &[&design.name]));
                Ok(design)
            }
            Err(err) => {
                self.set_status(scene, &err);
                Err(err)
            }
        }
    }

    fn set_hex_input_text(&self, scene: &mut Scene, value: &str) {
        if let Some(n) = scene.nodes.get_mut(self.hex_input)
            && let NodeKind::TextInput(ref mut inp) = n.kind
        {
            inp.text = value.to_string();
            inp.caret_index = inp.text.len();
            inp.selection_anchor = None;
            inp.cached_layout = None;
            scene.mark_dirty(self.hex_input, DirtyFlags::LAYOUT | DirtyFlags::PAINT);
        }
    }

    fn mark_changed(&mut self, scene: &mut Scene) {
        self.restart_banner_visible = true;
        scene.set_visible(self.restart_banner, true);
    }

    fn set_status(&self, scene: &mut Scene, text: &str) {
        scene.set_text(self.status_node, text);
        scene.set_visible(self.status_node, true);
    }

    pub fn drain_and_apply(
        &mut self,
        scene: &mut Scene,
        theme: &HubTheme,
        settings: &mut AppSettings,
        clipboard: Option<&dyn HostClipboard>,
    ) -> (bool, Vec<DesignPageAction>) {
        let evs: Vec<DesignPageEvent> = {
            let mut g = self.events.lock().unwrap_or_else(|e| e.into_inner());
            std::mem::take(&mut *g)
        };
        let mut actions = Vec::new();
        let mut settings_changed = false;

        for ev in evs {
            match ev {
                DesignPageEvent::PickDesign(id) => {
                    self.chosen_id = id.clone();
                    settings.design = id;
                    settings.save();
                    self.mark_changed(scene);
                    self.fill_tiles(scene, theme, &Designs::load_imported());
                    settings_changed = true;
                }
                DesignPageEvent::SetAccent(val) => {
                    self.set_accent_color(scene, theme, settings, &val);
                    settings_changed = true;
                }
                DesignPageEvent::CommitHex(submitted) => {
                    let raw = if submitted.is_empty() {
                        scene
                            .nodes
                            .get(self.hex_input)
                            .and_then(|n| match &n.kind {
                                NodeKind::TextInput(t) => Some(t.text.clone()),
                                _ => None,
                            })
                            .unwrap_or_default()
                    } else {
                        submitted
                    };
                    let mut text = raw.trim().to_string();
                    if !text.is_empty() && !text.starts_with('#') {
                        text.insert(0, '#');
                    }
                    if text != settings.accent_color {
                        if text.is_empty()
                            || (text.len() == 7 && Designs::try_color(&text).is_some())
                        {
                            self.set_accent_color(scene, theme, settings, &text.to_uppercase());
                            settings_changed = true;
                        } else {
                            self.set_hex_input_text(scene, &settings.accent_color);
                        }
                    }
                }
                DesignPageEvent::PickFromScreen => {
                    actions.push(DesignPageAction::OpenColorPickerForDesign);
                }
                DesignPageEvent::ImportDesign => {
                    actions.push(DesignPageAction::PickDesignFile);
                }
                DesignPageEvent::CopyAiPrompt => {
                    let copied = clipboard.is_some_and(|c| c.set_text(&design_prompt()));
                    self.set_status(
                        scene,
                        if copied {
                            "Copied. Paste it into your AI and describe the look you want."
                        } else {
                            "The clipboard is busy; try again."
                        },
                    );
                }
                DesignPageEvent::RestartNow => {
                    actions.push(DesignPageAction::RestartApp);
                }
            }
        }
        (settings_changed, actions)
    }
}

pub fn build_design_tile(
    scene: &mut Scene,
    parent: NodeId,
    theme: &HubTheme,
    design: &Design,
    chosen: bool,
) -> NodeId {
    let corner = design.corners.min(12.0) as f32;
    let tile = scene.add_node(
        parent,
        Style {
            size: Size {
                width: length(132.0),
                height: length(84.0),
            },
            margin: taffy::Rect {
                left: length(0.0),
                top: length(0.0),
                right: length(10.0),
                bottom: length(10.0),
            },
            flex_direction: FlexDirection::Column,
            justify_content: JustifyContent::SPACE_BETWEEN,
            ..Default::default()
        },
        NodeKind::Container {
            bg: Some(Brush::Solid(Color32(design.panel | 0xFF00_0000))),
            border: Some(BorderStyle {
                brush: Brush::Solid(if chosen {
                    theme.accent
                } else {
                    Color32(design.window_edge_color())
                }),
                width: if chosen { 2.5 } else { 1.0 },
            }),
            radii: [corner; 4],
            shadow: None,
        },
    );
    if let Some(n) = scene.nodes.get_mut(tile) {
        n.clip_to_bounds = true;
    }
    scene.set_tooltip(tile, Some(&crate::l10n::L10n::t(&design.description)));

    if let Some(detail) = DesignDetail::from_design(design, true) {
        let dnode = scene.add_node(
            tile,
            Style {
                position: Position::Absolute,
                inset: taffy::Rect {
                    left: length(0.0),
                    top: length(0.0),
                    right: length(0.0),
                    bottom: length(0.0),
                },
                ..Default::default()
            },
            NodeKind::Custom(Box::new(detail)),
        );
        if let Some(n) = scene.nodes.get_mut(dnode) {
            n.handlers.transparent_to_hit = true;
        }
    }

    if design.id == DotMatrix::DESIGN_ID {
        let grid_node = scene.add_node(
            tile,
            Style {
                position: Position::Absolute,
                inset: taffy::Rect {
                    left: length(0.0),
                    top: length(0.0),
                    right: length(0.0),
                    bottom: length(0.0),
                },
                ..Default::default()
            },
            NodeKind::Container {
                bg: Some(DotMatrix::grid(design.ink, 0x30, 5.0)),
                border: None,
                radii: [0.0; 4],
                shadow: None,
            },
        );
        if let Some(n) = scene.nodes.get_mut(grid_node) {
            n.handlers.transparent_to_hit = true;
        }
    }

    let notch_row = scene.add_node(
        tile,
        Style {
            size: Size {
                width: percent(1.0),
                height: auto(),
            },
            justify_content: JustifyContent::CENTER,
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
    if let Some(n) = scene.nodes.get_mut(notch_row) {
        n.handlers.transparent_to_hit = true;
    }
    let nr = if design.instrument { 3.0 } else { 8.0 };
    let notch = scene.add_node(
        notch_row,
        Style {
            size: Size {
                width: length(64.0),
                height: length(16.0),
            },
            ..Default::default()
        },
        NodeKind::Container {
            bg: Some(Look::notch_fill_for(design)),
            border: if design.edge != 0 {
                Some(BorderStyle {
                    brush: Brush::Solid(Color32(design.edge)),
                    width: design.edge_width.min(2.0) as f32,
                })
            } else {
                None
            },
            radii: [0.0, 0.0, nr, nr],
            shadow: None,
        },
    );
    if let Some(n) = scene.nodes.get_mut(notch) {
        n.handlers.transparent_to_hit = true;
    }
    if design.id == PrismGlass::DESIGN_ID {
        let pnode = scene.add_node(
            notch,
            Style {
                size: Size {
                    width: percent(1.0),
                    height: percent(1.0),
                },
                ..Default::default()
            },
            NodeKind::Custom(Box::new(PrismGlass::new(7.0))),
        );
        if let Some(n) = scene.nodes.get_mut(pnode) {
            n.handlers.transparent_to_hit = true;
        }
    }

    let words = scene.add_node(
        tile,
        Style {
            flex_direction: FlexDirection::Column,
            margin: taffy::Rect {
                left: length(10.0),
                top: length(0.0),
                right: length(10.0),
                bottom: length(9.0),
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
    let title_text = if design.caps {
        design.name.to_uppercase()
    } else {
        design.name.clone()
    };
    let tnode = scene.add_node(
        words,
        Style::default(),
        NodeKind::Text(Box::new(TextNodeData::new(
            title_text,
            TextStyle {
                font_family: Look::font_for(design).to_string(),
                font_size: 13.0,
                weight: 600,
                color: Color32(design.ink),
                trimming: TextTrimming::CharacterEllipsis,
                ..TextStyle::default()
            },
        ))),
    );
    if let Some(n) = scene.nodes.get_mut(tnode) {
        n.handlers.transparent_to_hit = true;
    }
    let bar = scene.add_node(
        words,
        Style {
            size: Size {
                width: length(18.0),
                height: length(4.0),
            },
            margin: taffy::Rect {
                left: length(0.0),
                top: length(5.0),
                right: length(0.0),
                bottom: length(0.0),
            },
            ..Default::default()
        },
        NodeKind::Container {
            bg: Some(Brush::Solid(Color32(design.accent))),
            border: None,
            radii: [2.0; 4],
            shadow: None,
        },
    );
    if let Some(n) = scene.nodes.get_mut(bar) {
        n.handlers.transparent_to_hit = true;
    }

    tile
}

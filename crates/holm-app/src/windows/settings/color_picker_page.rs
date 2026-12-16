//! Hub screen color picker page (`Holm.App/ColorPickerPage.cs`).

use std::sync::{Arc, Mutex};

use holm_core::design::Designs;
use holm_ui::display_list::{Brush, Color32};
use holm_ui::theme::HubTheme;
use holm_ui::{
    BorderStyle, CursorKind, DirtyFlags, NodeId, NodeKind, Scene, TextNodeData, TextStyle,
};
use taffy::prelude::*;

use crate::host::HostClipboard;
use crate::windows::notch::language::tr;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ColorPickerPageEvent {
    PickClicked,
    CopyClicked,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ColorPickerPageAction {
    StartScreenPick,
}

pub struct ColorPickerPageController {
    pub root: NodeId,
    pub picked_hex: Option<String>,
    pub swatch_node: NodeId,
    pub hex_label: NodeId,
    pub status_label: NodeId,
    pub copy_btn: NodeId,
    events: Arc<Mutex<Vec<ColorPickerPageEvent>>>,
}

impl ColorPickerPageController {
    pub fn build(scene: &mut Scene, parent: NodeId, theme: &HubTheme) -> Self {
        let look = &theme.look;
        let font = look.font_key().to_string();
        let events = Arc::new(Mutex::new(Vec::new()));

        let root = scene.add_node(
            parent,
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

        scene.add_node(
            root,
            Style {
                margin: taffy::Rect {
                    left: length(0.0),
                    top: length(0.0),
                    right: length(0.0),
                    bottom: length(14.0),
                },
                ..Default::default()
            },
            NodeKind::Text(Box::new(TextNodeData::new(
                tr("Pick any color from your screen. The hex code is copied to your clipboard automatically."),
                TextStyle {
                    font_family: font.clone(),
                    font_size: 13.0,
                    color: theme.dim,
                    ..TextStyle::default()
                },
            ))),
        );

        let card = scene.add_node(
            root,
            Style {
                flex_direction: FlexDirection::Column,
                size: Size {
                    width: percent(1.0),
                    height: auto(),
                },
                padding: taffy::Rect {
                    left: length(18.0),
                    top: length(18.0),
                    right: length(18.0),
                    bottom: length(18.0),
                },
                ..Default::default()
            },
            NodeKind::Container {
                bg: Some(theme.card.clone()),
                border: if look.aero {
                    Some(BorderStyle {
                        brush: Brush::Solid(theme.line),
                        width: 1.0,
                    })
                } else {
                    None
                },
                radii: [theme.round(12.0) as f32; 4],
                shadow: None,
            },
        );

        let top_row = scene.add_node(
            card,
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

        let swatch_node = scene.add_node(
            top_row,
            Style {
                size: Size {
                    width: length(56.0),
                    height: length(56.0),
                },
                flex_shrink: 0.0,
                margin: taffy::Rect {
                    left: length(0.0),
                    top: length(0.0),
                    right: length(16.0),
                    bottom: length(0.0),
                },
                ..Default::default()
            },
            NodeKind::Container {
                bg: Some(Brush::Solid(theme.card_strong)),
                border: Some(BorderStyle {
                    brush: Brush::Solid(theme.line),
                    width: 1.0,
                }),
                radii: [theme.round(12.0) as f32; 4],
                shadow: None,
            },
        );

        let info_col = scene.add_node(
            top_row,
            Style {
                flex_direction: FlexDirection::Column,
                flex_grow: 1.0,
                ..Default::default()
            },
            NodeKind::Container {
                bg: None,
                border: None,
                radii: [0.0; 4],
                shadow: None,
            },
        );

        let hex_label = scene.add_node(
            info_col,
            Style::default(),
            NodeKind::Text(Box::new(TextNodeData::new(
                tr("No color picked yet"),
                TextStyle {
                    font_family: font.clone(),
                    font_size: 20.0,
                    weight: 600,
                    color: look.ink,
                    ..TextStyle::default()
                },
            ))),
        );

        let status_label = scene.add_node(
            info_col,
            Style {
                margin: taffy::Rect {
                    left: length(0.0),
                    top: length(4.0),
                    right: length(0.0),
                    bottom: length(0.0),
                },
                display: Display::None,
                ..Default::default()
            },
            NodeKind::Text(Box::new(TextNodeData::new(
                "",
                TextStyle {
                    font_family: font.clone(),
                    font_size: 12.5,
                    color: theme.green,
                    ..TextStyle::default()
                },
            ))),
        );

        let actions_row = scene.add_node(
            card,
            Style {
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::CENTER,
                gap: Size {
                    width: length(10.0),
                    height: length(0.0),
                },
                margin: taffy::Rect {
                    left: length(0.0),
                    top: length(18.0),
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

        let ev_pick = Arc::clone(&events);
        let _pick_btn = make_hub_action_button(
            scene,
            actions_row,
            theme,
            tr("Pick a color"),
            true,
            Arc::new(move || {
                ev_pick
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push(ColorPickerPageEvent::PickClicked);
            }),
        );

        let ev_copy = Arc::clone(&events);
        let copy_btn = make_hub_action_button(
            scene,
            actions_row,
            theme,
            tr("Copy hex"),
            false,
            Arc::new(move || {
                ev_copy
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push(ColorPickerPageEvent::CopyClicked);
            }),
        );
        scene.set_visible(copy_btn, false);

        Self {
            root,
            picked_hex: None,
            swatch_node,
            hex_label,
            status_label,
            copy_btn,
            events,
        }
    }

    pub fn apply_picked(
        &mut self,
        scene: &mut Scene,
        theme: &HubTheme,
        hex: &str,
        copied: bool,
    ) {
        let normalized = hex.trim().to_ascii_uppercase();
        if let Some(argb) = Designs::try_color(&normalized)
            && let Some(n) = scene.nodes.get_mut(self.swatch_node)
            && let NodeKind::Container { ref mut bg, .. } = n.kind
        {
            *bg = Some(Brush::Solid(Color32(argb | 0xFF00_0000)));
            scene.mark_dirty(self.swatch_node, DirtyFlags::PAINT);
        }
        self.picked_hex = Some(normalized.clone());
        scene.set_text(self.hex_label, normalized);
        scene.set_visible(self.copy_btn, true);

        let status = if copied {
            tr("Copied to clipboard")
        } else {
            tr("The clipboard is busy; try Copy hex")
        };
        if let Some(n) = scene.nodes.get_mut(self.status_label)
            && let NodeKind::Text(ref mut t) = n.kind
        {
            t.style.color = if copied { theme.green } else { theme.red };
        }
        scene.set_text(self.status_label, status);
        scene.set_visible(self.status_label, true);
    }

    pub fn drain_and_apply(
        &self,
        scene: &mut Scene,
        theme: &HubTheme,
        clipboard: Option<&dyn HostClipboard>,
    ) -> Vec<ColorPickerPageAction> {
        let evs: Vec<ColorPickerPageEvent> = {
            let mut g = self.events.lock().unwrap_or_else(|e| e.into_inner());
            std::mem::take(&mut *g)
        };
        let mut actions = Vec::new();
        for ev in evs {
            match ev {
                ColorPickerPageEvent::PickClicked => {
                    actions.push(ColorPickerPageAction::StartScreenPick);
                }
                ColorPickerPageEvent::CopyClicked => {
                    if let Some(ref hex) = self.picked_hex {
                        let ok = clipboard.is_some_and(|c| c.set_text(hex));
                        if let Some(n) = scene.nodes.get_mut(self.status_label)
                            && let NodeKind::Text(ref mut t) = n.kind
                        {
                            t.style.color = if ok { theme.green } else { theme.red };
                        }
                        scene.set_text(
                            self.status_label,
                            if ok {
                                tr("Copied to clipboard")
                            } else {
                                tr("The clipboard is busy; try again")
                            },
                        );
                        scene.set_visible(self.status_label, true);
                    }
                }
            }
        }
        actions
    }
}

fn make_hub_action_button(
    scene: &mut Scene,
    parent: NodeId,
    theme: &HubTheme,
    label: &str,
    primary: bool,
    on_click: Arc<dyn Fn() + Send + Sync>,
) -> NodeId {
    let tok = theme.action_tokens(primary);
    let btn = scene.add_node(
        parent,
        Style {
            justify_content: JustifyContent::CENTER,
            align_items: AlignItems::CENTER,
            padding: taffy::Rect {
                left: length(tok.pad[0]),
                top: length(tok.pad[1]),
                right: length(tok.pad[0]),
                bottom: length(tok.pad[1]),
            },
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
    let lbl = scene.add_node(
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
    if let Some(n) = scene.nodes.get_mut(lbl) {
        n.handlers.transparent_to_hit = true;
    }
    if let Some(n) = scene.nodes.get_mut(btn) {
        n.cursor = CursorKind::Pointer;
        n.handlers.on_click = Some(Arc::new(move |_, ev| {
            ev.handled = true;
            on_click();
        }));
    }
    btn
}

#[cfg(test)]
mod tests {
    use super::*;
    use holm_core::settings::AppSettings;
    use holm_platform::ClipPrivacy;

    struct TestClipboard(Mutex<Option<String>>);
    impl HostClipboard for TestClipboard {
        fn read_privacy(&self) -> ClipPrivacy {
            ClipPrivacy::Keep
        }
        fn read_text(&self) -> Option<String> {
            self.0.lock().unwrap().clone()
        }
        fn set_text(&self, text: &str) -> bool {
            *self.0.lock().unwrap() = Some(text.to_string());
            true
        }
        fn clear(&self) -> bool {
            *self.0.lock().unwrap() = None;
            true
        }
        fn read_image_bgra(&self) -> Option<holm_platform::ScreenImage> {
            None
        }
        fn set_image_bgra(&self, _: &holm_platform::ScreenImage) -> bool {
            false
        }
    }

    #[test]
    fn color_picker_page_pick_updates_swatch_and_copies() {
        let mut scene = Scene::new();
        let theme = HubTheme::from_settings(&AppSettings::default());
        let root = scene.root;
        let mut page = ColorPickerPageController::build(&mut scene, root, &theme);

        assert!(page.picked_hex.is_none());
        assert!(!scene.nodes.get(page.copy_btn).unwrap().visible);

        page.events
            .lock()
            .unwrap()
            .push(ColorPickerPageEvent::PickClicked);
        assert_eq!(
            page.drain_and_apply(&mut scene, &theme, None),
            vec![ColorPickerPageAction::StartScreenPick]
        );

        page.apply_picked(&mut scene, &theme, "#1a2b3c", true);
        assert_eq!(page.picked_hex.as_deref(), Some("#1A2B3C"));
        assert!(scene.nodes.get(page.copy_btn).unwrap().visible);

        let clip = TestClipboard(Mutex::new(None));
        page.events
            .lock()
            .unwrap()
            .push(ColorPickerPageEvent::CopyClicked);
        let _ = page.drain_and_apply(&mut scene, &theme, Some(&clip));
        assert_eq!(clip.read_text().as_deref(), Some("#1A2B3C"));
    }
}

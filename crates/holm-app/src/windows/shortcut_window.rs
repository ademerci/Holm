//! Interactive shortcut recorder dialog for global notch hotkeys
//! (`Holm.App/ShortcutWindow.cs`).

use std::sync::{Arc, Mutex};

use holm_platform::{HotKeyCombo, HotKeyModifiers};
use holm_ui::display_list::Brush;
use holm_ui::theme::HubTheme;
use holm_ui::{
    BorderStyle, CursorKind, DirtyFlags, KeyCode, Modifiers, NodeId, NodeKind, Scene, TextAlign,
    TextNodeData, TextStyle,
};
use taffy::prelude::*;

use super::notch::language::tr;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShortcutOutcome {
    Picked(HotKeyCombo),
    Cancelled,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShortcutDialogEvent {
    CancelClicked,
}

pub struct ShortcutWindowController {
    pub root: NodeId,
    pub preview_node: NodeId,
    pub error_node: NodeId,
    pub current: HotKeyCombo,
    events: Arc<Mutex<Vec<ShortcutDialogEvent>>>,
}

impl ShortcutWindowController {
    pub fn build(
        scene: &mut Scene,
        parent: NodeId,
        theme: &HubTheme,
        current: HotKeyCombo,
    ) -> Self {
        let look = &theme.look;
        let font = look.font_key().to_string();
        let events = Arc::new(Mutex::new(Vec::new()));

        let root = scene.add_node(
            parent,
            Style {
                flex_direction: FlexDirection::Column,
                size: Size {
                    width: length(360.0),
                    height: auto(),
                },
                padding: taffy::Rect {
                    left: length(24.0),
                    top: length(22.0),
                    right: length(24.0),
                    bottom: length(22.0),
                },
                ..Default::default()
            },
            NodeKind::Container {
                bg: Some(Brush::Solid(theme.raised)),
                border: Some(BorderStyle {
                    brush: Brush::Solid(theme.edge),
                    width: 1.0,
                }),
                radii: [theme.round(16.0) as f32; 4],
                shadow: None,
            },
        );
        if let Some(n) = scene.nodes.get_mut(root) {
            n.handlers.on_pointer_down = Some(Arc::new(|_, ev| {
                ev.handled = true;
            }));
        }

        scene.add_node(
            root,
            Style::default(),
            NodeKind::Text(Box::new(TextNodeData::new(
                tr("New shortcut"),
                TextStyle {
                    font_family: font.clone(),
                    font_size: 17.0,
                    weight: 600,
                    color: look.ink,
                    ..TextStyle::default()
                },
            ))),
        );

        scene.add_node(
            root,
            Style {
                margin: taffy::Rect {
                    left: length(0.0),
                    top: length(6.0),
                    right: length(0.0),
                    bottom: length(16.0),
                },
                ..Default::default()
            },
            NodeKind::Text(Box::new(TextNodeData::new(
                tr("Press the keys you want to use.\nInclude Ctrl, Alt or Win with a key — or press F1–F12 on its own. Esc cancels."),
                TextStyle {
                    font_family: font.clone(),
                    font_size: 13.0,
                    color: theme.dim,
                    ..TextStyle::default()
                },
            ))),
        );

        let keycap = scene.add_node(
            root,
            Style {
                justify_content: JustifyContent::CENTER,
                align_items: AlignItems::CENTER,
                size: Size {
                    width: percent(1.0),
                    height: length(56.0),
                },
                padding: taffy::Rect {
                    left: length(14.0),
                    top: length(10.0),
                    right: length(14.0),
                    bottom: length(10.0),
                },
                ..Default::default()
            },
            NodeKind::Container {
                bg: Some(theme.card.clone()),
                border: Some(BorderStyle {
                    brush: Brush::Solid(theme.accent),
                    width: 1.5,
                }),
                radii: [theme.round(12.0) as f32; 4],
                shadow: None,
            },
        );

        let preview_node = scene.add_node(
            keycap,
            Style::default(),
            NodeKind::Text(Box::new(TextNodeData::new(
                current.to_string(),
                TextStyle {
                    font_family: font.clone(),
                    font_size: 20.0,
                    weight: 600,
                    color: look.ink,
                    align: TextAlign::Center,
                    ..TextStyle::default()
                },
            ))),
        );

        let error_node = scene.add_node(
            root,
            Style {
                margin: taffy::Rect {
                    left: length(0.0),
                    top: length(10.0),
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
                    font_size: 12.0,
                    color: theme.red,
                    ..TextStyle::default()
                },
            ))),
        );

        let footer = scene.add_node(
            root,
            Style {
                flex_direction: FlexDirection::Row,
                justify_content: JustifyContent::FLEX_END,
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
        let tok = theme.action_tokens(false);
        let cancel_btn = scene.add_node(
            footer,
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
            cancel_btn,
            Style::default(),
            NodeKind::Text(Box::new(TextNodeData::new(
                tr("Cancel"),
                TextStyle {
                    font_family: font,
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
        let ev_q = Arc::clone(&events);
        if let Some(n) = scene.nodes.get_mut(cancel_btn) {
            n.cursor = CursorKind::Pointer;
            n.handlers.on_click = Some(Arc::new(move |_, ev| {
                ev.handled = true;
                ev_q.lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push(ShortcutDialogEvent::CancelClicked);
            }));
        }

        Self {
            root,
            preview_node,
            error_node,
            current,
            events,
        }
    }

    pub fn drain_events(&self) -> Vec<ShortcutDialogEvent> {
        let mut g = self.events.lock().unwrap_or_else(|e| e.into_inner());
        std::mem::take(&mut *g)
    }

    pub fn on_key_down(
        &mut self,
        scene: &mut Scene,
        key: KeyCode,
        modifiers: Modifiers,
    ) -> Option<ShortcutOutcome> {
        if key == KeyCode::Escape {
            return Some(ShortcutOutcome::Cancelled);
        }

        let hk_mods = ui_modifiers_to_hotkey(modifiers);
        if is_modifier_only_key(key) {
            let preview = if hk_mods == HotKeyModifiers::NONE {
                self.current.to_string()
            } else {
                format_modifier_preview(hk_mods)
            };
            scene.set_text(self.preview_node, preview);
            scene.set_visible(self.error_node, false);
            scene.mark_dirty(self.preview_node, DirtyFlags::LAYOUT | DirtyFlags::PAINT);
            return None;
        }

        let Some(key_name) = ui_key_to_hotkey_name(key) else {
            scene.set_text(
                self.error_node,
                tr("Choose a letter, digit, Space, or an F1–F12 key."),
            );
            scene.set_visible(self.error_node, true);
            scene.mark_dirty(self.error_node, DirtyFlags::LAYOUT | DirtyFlags::PAINT);
            return None;
        };

        let combo = HotKeyCombo::new(hk_mods, key_name);
        if combo.is_valid() {
            scene.set_text(self.preview_node, combo.to_string());
            scene.set_visible(self.error_node, false);
            return Some(ShortcutOutcome::Picked(combo));
        }

        scene.set_text(self.preview_node, combo.to_string());
        scene.set_text(
            self.error_node,
            tr("Include Ctrl, Alt or Win with that key — or press F1–F12 on its own."),
        );
        scene.set_visible(self.error_node, true);
        scene.mark_dirty(self.preview_node, DirtyFlags::LAYOUT | DirtyFlags::PAINT);
        scene.mark_dirty(self.error_node, DirtyFlags::LAYOUT | DirtyFlags::PAINT);
        None
    }
}

pub fn ui_modifiers_to_hotkey(mods: Modifiers) -> HotKeyModifiers {
    let mut out = HotKeyModifiers::NONE;
    if mods.contains(Modifiers::CTRL) {
        out |= HotKeyModifiers::CTRL;
    }
    if mods.contains(Modifiers::ALT) {
        out |= HotKeyModifiers::ALT;
    }
    if mods.contains(Modifiers::SHIFT) {
        out |= HotKeyModifiers::SHIFT;
    }
    if mods.contains(Modifiers::SUPER) {
        out |= HotKeyModifiers::WIN;
    }
    out
}

pub fn format_modifier_preview(mods: HotKeyModifiers) -> String {
    let mut parts = Vec::new();
    if mods.contains(HotKeyModifiers::CTRL) {
        parts.push("Ctrl");
    }
    if mods.contains(HotKeyModifiers::ALT) {
        parts.push("Alt");
    }
    if mods.contains(HotKeyModifiers::SHIFT) {
        parts.push("Shift");
    }
    if mods.contains(HotKeyModifiers::WIN) {
        parts.push("Win");
    }
    if parts.is_empty() {
        "…".to_string()
    } else {
        format!("{}+…", parts.join("+"))
    }
}

pub fn is_modifier_only_key(key: KeyCode) -> bool {
    match key {
        KeyCode::Other(code) => matches!(
            code,
            // Win32 modifiers
            0x10..=0x12 | 0x5B | 0x5C | 0xA0..=0xA5
            // X11 modifiers (Shift_L..Hyper_R)
            | 0xFFE1..=0xFFEE
            // Linux evdev modifiers (Ctrl/Shift/Alt/Super)
            | 29 | 42 | 54 | 56 | 97 | 100 | 125 | 126
        ),
        _ => false,
    }
}

pub fn ui_key_to_hotkey_name(key: KeyCode) -> Option<String> {
    match key {
        KeyCode::A => Some("A".to_string()),
        KeyCode::C => Some("C".to_string()),
        KeyCode::V => Some("V".to_string()),
        KeyCode::X => Some("X".to_string()),
        KeyCode::Y => Some("Y".to_string()),
        KeyCode::Z => Some("Z".to_string()),
        KeyCode::Space => Some("Space".to_string()),
        KeyCode::F11 => Some("F11".to_string()),
        KeyCode::Char(c) if c.is_ascii_alphanumeric() => Some(c.to_ascii_uppercase().to_string()),
        KeyCode::Other(code) => {
            if (0xFFBE..=0xFFC9).contains(&code) {
                Some(format!("F{}", code - 0xFFBE + 1))
            } else if (0x70..=0x7B).contains(&code) {
                Some(format!("F{}", code - 0x70 + 1))
            } else if (59..=68).contains(&code) {
                Some(format!("F{}", code - 59 + 1))
            } else if code == 88 {
                Some("F12".to_string())
            } else if (0x30..=0x39).contains(&code) || (0x41..=0x5A).contains(&code) {
                Some(char::from(code as u8).to_string())
            } else {
                None
            }
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use holm_core::settings::AppSettings;

    fn node_text(scene: &Scene, id: NodeId) -> String {
        match &scene.nodes.get(id).unwrap().kind {
            NodeKind::Text(t) => t.text.clone(),
            _ => String::new(),
        }
    }

    #[test]
    fn shortcut_window_validates_modifiers_f_keys_and_escape() {
        let mut scene = Scene::new();
        let theme = HubTheme::from_settings(&AppSettings::default());
        let root = scene.root;
        let mut ctrl =
            ShortcutWindowController::build(&mut scene, root, &theme, HotKeyCombo::default_combo());

        // Lone letter without Ctrl/Alt/Win is rejected with hint
        let none = ctrl.on_key_down(&mut scene, KeyCode::Char('k'), Modifiers::SHIFT);
        assert!(none.is_none());
        assert!(scene.nodes.get(ctrl.error_node).unwrap().visible);
        assert!(node_text(&scene, ctrl.error_node).contains("Ctrl"));

        // Ctrl+Alt+K succeeds
        let picked = ctrl.on_key_down(
            &mut scene,
            KeyCode::Char('k'),
            Modifiers::CTRL | Modifiers::ALT,
        );
        assert_eq!(
            picked,
            Some(ShortcutOutcome::Picked(HotKeyCombo::parse(Some(
                "Ctrl+Alt+K"
            ))))
        );
        assert!(!scene.nodes.get(ctrl.error_node).unwrap().visible);

        // Standalone F11 succeeds cleanly
        let fkey = ctrl.on_key_down(&mut scene, KeyCode::F11, Modifiers::empty());
        assert_eq!(
            fkey,
            Some(ShortcutOutcome::Picked(HotKeyCombo::parse(Some("F11"))))
        );

        // Escape cancels
        let cancelled = ctrl.on_key_down(&mut scene, KeyCode::Escape, Modifiers::empty());
        assert_eq!(cancelled, Some(ShortcutOutcome::Cancelled));
    }
}

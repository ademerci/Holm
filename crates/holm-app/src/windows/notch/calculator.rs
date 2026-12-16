//! Calculator keypad & scientific key extras (`Holm.App/NotchWindow.Calculator.cs`).
//!
//! Both extras stay off until enabled under `Settings › Start page`.

use std::sync::{Arc, Mutex};

use holm_core::settings::AppSettings;
use holm_core::tools::calculator::Calculator;
use holm_core::tools::calculator_keypad::CalculatorKeypad;
use holm_ui::display_list::{Brush, Color32};
use holm_ui::text::TextStyle;
use holm_ui::{
    BorderStyle, DirtyFlags, Look, NodeId, NodeKind, NotchButton, NotchButtonContent, Scene,
    TextNodeData,
};
use taffy::prelude::*;

use crate::windows::notch::ai_wings::{set_text_color, wire_notch_button};
use crate::windows::notch::language::tr;

pub const CALC_KEY_SIZE: f32 = 36.0;

pub const PAD_KEYS: &[&str] = &[
    "C", "±", "%", "/", "7", "8", "9", "*", "4", "5", "6", "-", "1", "2", "3", "+", "0", ".", "=",
];

pub const SCIENTIFIC_KEYS: &[&str] = &[
    "(", ")", "π", "x²", "x³", "^", "√", "1/x", "n!", "sin", "cos", "tan", "ln", "log", "e",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CalculatorExtraAction {
    InsertScientific(String),
    PressKeypad(String),
    CopyResult,
}

#[derive(Clone)]
struct KeypadButtonMeta {
    key: String,
    node_id: NodeId,
    button: NotchButton,
    label_node: NodeId,
    rest_fill: Brush,
    rest_ink: Color32,
    rest_border: Option<BorderStyle>,
}

/// Manages the typed scientific bar + phone-style `CalculatorKeypad` UI inside the Calculator tool page.
pub struct CalculatorKeypadController {
    pub keypad: CalculatorKeypad,
    pub typed_container: NodeId,
    pub typed_scientific_row: NodeId,
    pub keypad_panel: NodeId,
    pub keypad_scientific: NodeId,
    pub keypad_number_node: NodeId,
    keys: Vec<KeypadButtonMeta>,
    actions: Arc<Mutex<Vec<CalculatorExtraAction>>>,
}

pub fn keypad_key_label(key: &str) -> &str {
    match key {
        "C" => "AC",
        "/" => "÷",
        "*" => "×",
        "-" => "−",
        "^" => "xʸ",
        _ => key,
    }
}

pub fn typed_text_for_key(key: &str) -> String {
    match key {
        "√" => "sqrt(".to_string(),
        "x²" => "^2".to_string(),
        "x³" => "^3".to_string(),
        "1/x" => "1/(".to_string(),
        "n!" => "!".to_string(),
        "π" => "pi".to_string(),
        "sin" | "cos" | "tan" | "ln" | "log" => format!("{key}("),
        _ => key.to_string(),
    }
}

/// Inserts a scientific snippet at `cursor_byte`, keeping `Calculator::MAX_INPUT_LEN`.
pub fn insert_typed_calc_text(current: &str, cursor_byte: usize, key: &str) -> (String, usize) {
    let insert = typed_text_for_key(key);
    let mut safe_at = cursor_byte.min(current.len());
    while safe_at > 0 && !current.is_char_boundary(safe_at) {
        safe_at -= 1;
    }
    let mut next = String::with_capacity(current.len() + insert.len());
    next.push_str(&current[..safe_at]);
    next.push_str(&insert);
    next.push_str(&current[safe_at..]);
    if next.chars().count() > Calculator::MAX_INPUT_LEN {
        return (current.to_string(), safe_at);
    }
    (next, safe_at + insert.len())
}

impl CalculatorKeypadController {
    pub fn build(
        scene: &mut Scene,
        calc_page: NodeId,
        typed_container: NodeId,
        look: &Look,
    ) -> Self {
        let actions = Arc::new(Mutex::new(Vec::new()));
        let font = look.font_key().to_string();

        // 1. Typed mode's scientific row (8-column grid underneath the typed sum)
        let typed_scientific_row = scene.add_node(
            calc_page,
            Style {
                flex_direction: FlexDirection::Row,
                flex_wrap: FlexWrap::Wrap,
                margin: taffy::Rect {
                    left: length(-2.0),
                    top: length(6.0),
                    right: length(-2.0),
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
        let sci_fill = Brush::Solid(look.ink_a(0x1A));
        for &key in SCIENTIFIC_KEYS {
            let acts = Arc::clone(&actions);
            let k = key.to_string();
            let (btn_node, btn, label_node) = make_calc_key(
                scene,
                typed_scientific_row,
                look,
                &font,
                key,
                sci_fill.clone(),
                look.ink,
                None,
                Some(46.0),
                26.0,
                12.0,
                look.pick(3.0, 13.0),
                2.0,
                Arc::new(move || {
                    acts.lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .push(CalculatorExtraAction::InsertScientific(k.clone()));
                }),
            );
            let _ = (btn_node, btn, label_node);
        }

        // 2. Keypad mode container
        let keypad_panel = scene.add_node(
            calc_page,
            Style {
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::CENTER,
                align_self: Some(AlignItems::CENTER),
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

        let num_btn = NotchButton::with_pressed_scale(look, NotchButtonContent::None, 0.98);
        {
            let acts = Arc::clone(&actions);
            num_btn.set_on_click(Some(Arc::new(move || {
                acts.lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push(CalculatorExtraAction::CopyResult);
            })));
        }
        let num_btn_node = scene.add_node(
            keypad_panel,
            Style {
                size: Size {
                    width: percent(1.0),
                    height: length(48.0),
                },
                padding: taffy::Rect {
                    left: length(8.0),
                    top: length(0.0),
                    right: length(8.0),
                    bottom: length(0.0),
                },
                margin: taffy::Rect {
                    left: length(3.0),
                    top: length(0.0),
                    right: length(3.0),
                    bottom: length(2.0),
                },
                align_items: AlignItems::CENTER,
                justify_content: JustifyContent::FLEX_END,
                ..Default::default()
            },
            NodeKind::Custom(Box::new(num_btn.clone())),
        );
        wire_notch_button(scene, num_btn_node, &num_btn);
        let keypad_number_node = scene.add_node(
            num_btn_node,
            Style::default(),
            NodeKind::Text(Box::new(TextNodeData::new(
                "0",
                TextStyle {
                    font_family: font.clone(),
                    font_size: 32.0,
                    weight: 400,
                    color: look.ink,
                    ..TextStyle::default()
                },
            ))),
        );

        let keys_row = scene.add_node(
            keypad_panel,
            Style {
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::FLEX_END,
                ..Default::default()
            },
            NodeKind::Container {
                bg: None,
                border: None,
                radii: [0.0; 4],
                shadow: None,
            },
        );

        let mut keys = Vec::with_capacity(PAD_KEYS.len() + SCIENTIFIC_KEYS.len());

        // Scientific keypad block (3 cols x 5 rows)
        let keypad_scientific = scene.add_node(
            keys_row,
            Style {
                flex_direction: FlexDirection::Column,
                margin: taffy::Rect {
                    left: length(0.0),
                    top: length(0.0),
                    right: length(10.0),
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
        for chunk in SCIENTIFIC_KEYS.chunks(3) {
            let row_node = scene.add_node(
                keypad_scientific,
                Style {
                    flex_direction: FlexDirection::Row,
                    ..Default::default()
                },
                NodeKind::Container {
                    bg: None,
                    border: None,
                    radii: [0.0; 4],
                    shadow: None,
                },
            );
            for &key in chunk {
                let acts = Arc::clone(&actions);
                let k = key.to_string();
                let (node_id, button, label_node) = make_calc_key(
                    scene,
                    row_node,
                    look,
                    &font,
                    key,
                    sci_fill.clone(),
                    look.ink,
                    None,
                    Some(CALC_KEY_SIZE),
                    CALC_KEY_SIZE,
                    13.0,
                    look.pick(3.0, CALC_KEY_SIZE * 0.5),
                    3.0,
                    Arc::new(move || {
                        acts.lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .push(CalculatorExtraAction::PressKeypad(k.clone()));
                    }),
                );
                keys.push(KeypadButtonMeta {
                    key: key.to_string(),
                    node_id,
                    button,
                    label_node,
                    rest_fill: sci_fill.clone(),
                    rest_ink: look.ink,
                    rest_border: None,
                });
            }
        }

        // Standard 4-col pad (5 rows; "0" spans 2 columns)
        let pad_col = scene.add_node(
            keys_row,
            Style {
                flex_direction: FlexDirection::Column,
                ..Default::default()
            },
            NodeKind::Container {
                bg: None,
                border: None,
                radii: [0.0; 4],
                shadow: None,
            },
        );
        let default_num_fill = look.pick(
            Brush::Solid(Color32::TRANSPARENT),
            Brush::Solid(look.ink_a(0x2E)),
        );
        let default_border = look.pick(
            Some(BorderStyle {
                brush: Brush::Solid(look.ink_a(0x4D)),
                width: 1.0,
            }),
            None,
        );
        let rows: [&[&str]; 5] = [
            &PAD_KEYS[0..4],
            &PAD_KEYS[4..8],
            &PAD_KEYS[8..12],
            &PAD_KEYS[12..16],
            &PAD_KEYS[16..19],
        ];
        for r in rows {
            let row_node = scene.add_node(
                pad_col,
                Style {
                    flex_direction: FlexDirection::Row,
                    ..Default::default()
                },
                NodeKind::Container {
                    bg: None,
                    border: None,
                    radii: [0.0; 4],
                    shadow: None,
                },
            );
            for &key in r {
                let is_op = matches!(key, "+" | "-" | "*" | "/" | "=");
                let is_fn = matches!(key, "C" | "±" | "%");
                let fill = if is_op {
                    Brush::Solid(look.accent)
                } else if is_fn {
                    Brush::Solid(look.ink_a(0x4D))
                } else {
                    default_num_fill.clone()
                };
                let ink = if is_op { look.on_accent } else { look.ink };
                let border = if is_op || is_fn {
                    None
                } else {
                    default_border.clone()
                };
                let w = if key == "0" {
                    2.0 * CALC_KEY_SIZE + 6.0
                } else {
                    CALC_KEY_SIZE
                };
                let acts = Arc::clone(&actions);
                let k = key.to_string();
                let (node_id, button, label_node) = make_calc_key(
                    scene,
                    row_node,
                    look,
                    &font,
                    key,
                    fill.clone(),
                    ink,
                    border.clone(),
                    Some(w),
                    CALC_KEY_SIZE,
                    17.0,
                    look.pick(3.0, CALC_KEY_SIZE * 0.5),
                    3.0,
                    Arc::new(move || {
                        acts.lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .push(CalculatorExtraAction::PressKeypad(k.clone()));
                    }),
                );
                keys.push(KeypadButtonMeta {
                    key: key.to_string(),
                    node_id,
                    button,
                    label_node,
                    rest_fill: fill,
                    rest_ink: ink,
                    rest_border: border,
                });
            }
        }

        Self {
            keypad: CalculatorKeypad::new(),
            typed_container,
            typed_scientific_row,
            keypad_panel,
            keypad_scientific,
            keypad_number_node,
            keys,
            actions,
        }
    }

    pub fn sync_layout(
        &mut self,
        scene: &mut Scene,
        look: &Look,
        settings: &AppSettings,
        calc_hint_node: NodeId,
    ) -> (bool, Option<String>) {
        let keypad_on = settings.calculator_keypad;
        let sci_on = settings.calculator_scientific;
        scene.set_visible(self.typed_container, !keypad_on);
        scene.set_visible(self.typed_scientific_row, !keypad_on && sci_on);
        scene.set_visible(self.keypad_panel, keypad_on);
        scene.set_visible(self.keypad_scientific, sci_on);
        if keypad_on {
            let res = self.sync_keypad_view(scene, look, calc_hint_node);
            (true, res)
        } else {
            (false, None)
        }
    }

    pub fn press(&mut self, scene: &mut Scene, look: &Look, key: &str, calc_hint_node: NodeId) -> Option<String> {
        self.keypad.press(key);
        self.sync_keypad_view(scene, look, calc_hint_node)
    }

    pub fn sync_keypad_view(
        &self,
        scene: &mut Scene,
        look: &Look,
        calc_hint_node: NodeId,
    ) -> Option<String> {
        let shown = self.keypad.display().replace('-', "−");
        scene.set_text(self.keypad_number_node, shown);
        let result = if self.keypad.error() {
            None
        } else {
            Some(self.keypad.display().to_string())
        };
        scene.set_text(
            calc_hint_node,
            if self.keypad.error() {
                ""
            } else {
                tr("Click the number to copy")
            },
        );

        let lit = self.keypad.active_operator().map(|c| c.to_string());
        for meta in &self.keys {
            if meta.key == "C" {
                scene.set_text(
                    meta.label_node,
                    if self.keypad.clears_all() { "AC" } else { "C" },
                );
            }
            let on = lit.as_deref() == Some(meta.key.as_str());
            meta.button.set_rest(if on {
                Brush::Solid(look.on_accent)
            } else {
                meta.rest_fill.clone()
            });
            set_text_color(
                scene,
                meta.label_node,
                if on { look.accent } else { meta.rest_ink },
            );
            if let Some(n) = scene.nodes.get_mut(meta.node_id)
                && let NodeKind::Container { ref mut border, .. } = n.kind
            {
                *border = if on {
                    Some(BorderStyle {
                        brush: Brush::Solid(look.accent),
                        width: 2.0,
                    })
                } else {
                    meta.rest_border.clone()
                };
                scene.mark_dirty(meta.node_id, DirtyFlags::PAINT);
            }
        }
        result
    }

    pub fn drain_actions(&self) -> Vec<CalculatorExtraAction> {
        let mut guard = self.actions.lock().unwrap_or_else(|e| e.into_inner());
        std::mem::take(&mut *guard)
    }
}

#[allow(clippy::too_many_arguments)]
fn make_calc_key(
    scene: &mut Scene,
    parent: NodeId,
    look: &Look,
    font: &str,
    key: &str,
    fill: Brush,
    ink: Color32,
    border: Option<BorderStyle>,
    width: Option<f32>,
    height: f32,
    font_size: f32,
    corner_radius: f32,
    margin: f32,
    on_click: Arc<dyn Fn() + Send + Sync>,
) -> (NodeId, NotchButton, NodeId) {
    let wrap = scene.add_node(
        parent,
        Style {
            size: Size {
                width: width.map(length).unwrap_or_else(auto),
                height: length(height),
            },
            margin: taffy::Rect {
                left: length(margin),
                top: length(margin),
                right: length(margin),
                bottom: length(margin),
            },
            align_items: AlignItems::CENTER,
            justify_content: JustifyContent::CENTER,
            ..Default::default()
        },
        NodeKind::Container {
            bg: None,
            border,
            radii: [corner_radius; 4],
            shadow: None,
        },
    );
    let btn = NotchButton::with_pressed_scale(look, NotchButtonContent::None, 0.94);
    btn.set_rest(fill);
    btn.set_on_click(Some(on_click));
    let btn_node = scene.add_node(
        wrap,
        Style {
            size: Size {
                width: percent(1.0),
                height: percent(1.0),
            },
            padding: taffy::Rect {
                left: length(if width.is_none() { 6.0 } else { 0.0 }),
                top: length(0.0),
                right: length(if width.is_none() { 6.0 } else { 0.0 }),
                bottom: length(0.0),
            },
            align_items: AlignItems::CENTER,
            justify_content: JustifyContent::CENTER,
            ..Default::default()
        },
        NodeKind::Custom(Box::new(btn.clone())),
    );
    wire_notch_button(scene, btn_node, &btn);
    let label_node = scene.add_node(
        btn_node,
        Style::default(),
        NodeKind::Text(Box::new(TextNodeData::new(
            keypad_key_label(key),
            TextStyle {
                font_family: font.to_string(),
                font_size,
                weight: 400,
                color: ink,
                ..TextStyle::default()
            },
        ))),
    );
    (wrap, btn, label_node)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keypad_controller_evaluates_operator_highlights_and_scientific_insertion() {
        assert_eq!(typed_text_for_key("√"), "sqrt(");
        assert_eq!(typed_text_for_key("x²"), "^2");
        assert_eq!(typed_text_for_key("π"), "pi");
        assert_eq!(typed_text_for_key("sin"), "sin(");
        assert_eq!(insert_typed_calc_text("12+", 3, "√"), ("12+sqrt(".to_string(), 8));

        let mut scene = Scene::new();
        let settings = AppSettings {
            calculator_keypad: true,
            calculator_scientific: true,
            ..Default::default()
        };
        let look = Look::from_settings(&settings);
        let typed = scene.add_node(
            scene.root,
            Style::default(),
            NodeKind::Container {
                bg: None,
                border: None,
                radii: [0.0; 4],
                shadow: None,
            },
        );
        let hint = scene.add_node(
            scene.root,
            Style::default(),
            NodeKind::Text(Box::new(TextNodeData::new("", TextStyle::default()))),
        );
        let root = scene.root;
        let mut ctrl = CalculatorKeypadController::build(&mut scene, root, typed, &look);
        let (is_kp, _) = ctrl.sync_layout(&mut scene, &look, &settings, hint);
        assert!(is_kp);

        ctrl.press(&mut scene, &look, "2", hint);
        ctrl.press(&mut scene, &look, "+", hint);
        assert_eq!(ctrl.keypad.active_operator(), Some('+'));
        let res = ctrl.press(&mut scene, &look, "3", hint);
        assert_eq!(res.as_deref(), Some("3"));
        let eq = ctrl.press(&mut scene, &look, "=", hint);
        assert_eq!(eq.as_deref(), Some("5"));
    }
}

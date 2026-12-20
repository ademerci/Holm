//! Open-notch web search tool (`Holm.App/NotchWindow.Search.cs`).
//!
//! Nothing leaves the machine before pressing Enter; typed text clears when results open in
//! the user's default browser.

use std::path::Path;
use std::sync::{Arc, Mutex};

use holm_core::settings::AppSettings;
use holm_core::web_search::WebSearch;
use holm_platform::ShellPlatform;
use holm_ui::display_list::Brush;
use holm_ui::text::{TextStyle, TextTrimming};
use holm_ui::{
    Look, NodeId, NodeKind, NotchButton, NotchButtonContent, Scene, TextInputState, TextNodeData,
};
use taffy::prelude::*;

use crate::windows::notch::ai_wings::{set_text_color, wire_notch_button};
use crate::windows::notch::language::tr;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SearchAction {
    FocusInput(NodeId),
    QueryChanged,
    Submit,
    PickEngine(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SearchSubmitOutcome {
    Empty,
    Opened(String),
}

#[derive(Clone)]
struct EnginePill {
    id: String,
    button: NotchButton,
    rest_fill: Brush,
    label_node: NodeId,
}

/// Controller for the inline `Search` tool page.
pub struct SearchController {
    pub page_node: NodeId,
    pub input_node: NodeId,
    pub hint_node: NodeId,
    engines: Vec<EnginePill>,
    actions: Arc<Mutex<Vec<SearchAction>>>,
}

impl SearchController {
    pub fn build(scene: &mut Scene, parent: NodeId, look: &Look) -> Self {
        let actions = Arc::new(Mutex::new(Vec::new()));
        let font = look.font_key().to_string();

        let page_node = scene.add_node(
            parent,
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

        scene.add_node(
            page_node,
            Style {
                margin: taffy::Rect {
                    left: length(0.0),
                    top: length(0.0),
                    right: length(0.0),
                    bottom: length(6.0),
                },
                ..Default::default()
            },
            NodeKind::Text(Box::new(TextNodeData::new(
                look.heading(tr("Search")),
                TextStyle {
                    font_family: font.clone(),
                    font_size: 11.0,
                    color: look.dim_notch,
                    ..TextStyle::default()
                },
            ))),
        );

        let input_node = scene.add_node(
            page_node,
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
                ..Default::default()
            },
            NodeKind::TextInput(TextInputState {
                placeholder: tr("Search the web").to_string(),
                multiline: false,
                submit_on_enter: true,
                max_length: Some(500),
                style: TextStyle {
                    font_family: font.clone(),
                    font_size: 13.0,
                    color: look.ink,
                    ..TextStyle::default()
                },
                caret_color: Some(look.accent),
                ..Default::default()
            }),
        );
        {
            let a_focus = Arc::clone(&actions);
            let a_ch = Arc::clone(&actions);
            let a_sub = Arc::clone(&actions);
            if let Some(n) = scene.nodes.get_mut(input_node) {
                n.handlers.on_pointer_down = Some(Arc::new(move |_, _| {
                    a_focus
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .push(SearchAction::FocusInput(input_node));
                }));
                n.handlers.on_change = Some(Arc::new(move |_, _| {
                    a_ch.lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .push(SearchAction::QueryChanged);
                }));
                n.handlers.on_submit = Some(Arc::new(move |_, _| {
                    a_sub
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .push(SearchAction::Submit);
                }));
            }
        }

        let engines_wrap = scene.add_node(
            page_node,
            Style {
                flex_direction: FlexDirection::Row,
                flex_wrap: FlexWrap::Wrap,
                margin: taffy::Rect {
                    left: length(-3.0),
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

        let default_pill_bg = look.pick(
            Brush::Solid(holm_ui::Color32::TRANSPARENT),
            Brush::Solid(look.ink_a(0x2E)),
        );
        let mut engines = Vec::with_capacity(WebSearch::ENGINES.len());
        for engine in WebSearch::ENGINES {
            let mut btn = NotchButton::pill(look, "", Some(default_pill_bg.clone()));
            let _ = &mut btn;
            // Use None content + child TextNode so active color toggles without modifying holm-ui.
            let btn = NotchButton::with_pressed_scale(look, NotchButtonContent::None, 0.94);
            btn.set_rest(default_pill_bg.clone());
            let eng_id = engine.id.to_string();
            let acts = Arc::clone(&actions);
            btn.set_on_click(Some(Arc::new(move || {
                acts.lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push(SearchAction::PickEngine(eng_id.clone()));
            })));
            let btn_node = scene.add_node(
                engines_wrap,
                Style {
                    padding: taffy::Rect {
                        left: length(12.0),
                        top: length(0.0),
                        right: length(12.0),
                        bottom: length(0.0),
                    },
                    margin: taffy::Rect {
                        left: length(3.0),
                        top: length(3.0),
                        right: length(3.0),
                        bottom: length(3.0),
                    },
                    min_size: Size {
                        width: length(54.0),
                        height: length(26.0),
                    },
                    size: Size {
                        width: auto(),
                        height: length(26.0),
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
                    engine.name,
                    TextStyle {
                        font_family: font.clone(),
                        font_size: 12.0,
                        weight: 500,
                        color: look.ink,
                        ..TextStyle::default()
                    },
                ))),
            );
            engines.push(EnginePill {
                id: engine.id.to_string(),
                button: btn,
                rest_fill: default_pill_bg.clone(),
                label_node,
            });
        }

        let hint_node = scene.add_node(
            page_node,
            Style {
                margin: taffy::Rect {
                    left: length(4.0),
                    top: length(6.0),
                    right: length(0.0),
                    bottom: length(4.0),
                },
                ..Default::default()
            },
            NodeKind::Text(Box::new(TextNodeData::new(
                "",
                TextStyle {
                    font_family: font,
                    font_size: 11.0,
                    color: look.dim_notch,
                    trimming: TextTrimming::CharacterEllipsis,
                    max_lines: Some(1),
                    ..TextStyle::default()
                },
            ))),
        );

        Self {
            page_node,
            input_node,
            hint_node,
            engines,
            actions,
        }
    }

    pub fn show(&self, scene: &mut Scene, look: &Look, settings: &AppSettings) {
        let chosen = WebSearch::find(Some(&settings.search_engine));
        for pill in &self.engines {
            let on = pill.id == chosen.id;
            pill.button.set_rest(if on {
                Brush::Solid(look.accent)
            } else {
                pill.rest_fill.clone()
            });
            set_text_color(
                scene,
                pill.label_node,
                if on { look.on_accent } else { look.ink },
            );
        }
        scene.set_text(
            self.hint_node,
            format!("Enter opens {} in your browser", chosen.name),
        );
    }

    pub fn pick_engine(
        &self,
        scene: &mut Scene,
        look: &Look,
        settings: &mut AppSettings,
        engine_id: &str,
        typing: bool,
    ) {
        settings.search_engine = WebSearch::find(Some(engine_id)).id.to_string();
        settings.save();
        self.show(scene, look, settings);
        if typing {
            scene.set_focus(Some(self.input_node));
        }
    }

    pub fn query_text(&self, scene: &Scene) -> String {
        scene
            .nodes
            .get(self.input_node)
            .and_then(|n| match &n.kind {
                NodeKind::TextInput(ti) => Some(ti.text.clone()),
                _ => None,
            })
            .unwrap_or_default()
    }

    pub fn set_query_text(&self, scene: &mut Scene, text: &str) {
        if let Some(n) = scene.nodes.get_mut(self.input_node)
            && let NodeKind::TextInput(ref mut ti) = n.kind
        {
            ti.text = text.to_string();
            ti.caret_index = ti.text.len();
            ti.selection_anchor = None;
            ti.cached_layout = None;
            scene.mark_dirty(
                self.input_node,
                holm_ui::DirtyFlags::LAYOUT | holm_ui::DirtyFlags::PAINT,
            );
        }
    }

    pub fn run_search(
        &self,
        scene: &mut Scene,
        settings: &AppSettings,
        shell: &dyn ShellPlatform,
    ) -> SearchSubmitOutcome {
        let query = self.query_text(scene);
        let Some(url) = WebSearch::url(Some(&settings.search_engine), Some(&query)) else {
            return SearchSubmitOutcome::Empty;
        };
        shell.open(Path::new(&url));
        self.set_query_text(scene, "");
        SearchSubmitOutcome::Opened(url)
    }

    pub fn drain_actions(&self) -> Vec<SearchAction> {
        let mut guard = self.actions.lock().unwrap_or_else(|e| e.into_inner());
        std::mem::take(&mut *guard)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use holm_platform::NoShellPlatform;

    #[test]
    fn search_controller_picks_engines_and_submits_query() {
        let mut scene = Scene::new();
        let mut settings = AppSettings::default();
        let look = Look::from_settings(&settings);
        let root = scene.root;
        let ctrl = SearchController::build(&mut scene, root, &look);
        ctrl.show(&mut scene, &look, &settings);

        assert_eq!(ctrl.engines.len(), WebSearch::ENGINES.len());
        ctrl.pick_engine(&mut scene, &look, &mut settings, "duckduckgo", false);
        assert_eq!(settings.search_engine, "duckduckgo");

        // Empty submission does not clear or open
        assert_eq!(
            ctrl.run_search(&mut scene, &settings, &NoShellPlatform),
            SearchSubmitOutcome::Empty
        );

        ctrl.set_query_text(&mut scene, "rust lang");
        assert_eq!(
            ctrl.run_search(&mut scene, &settings, &NoShellPlatform),
            SearchSubmitOutcome::Opened("https://duckduckgo.com/?q=rust%20lang".to_string())
        );
        assert_eq!(ctrl.query_text(&scene), "");
    }
}

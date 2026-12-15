//! Weather city live suggestions controller (`Holm.App/NotchWindow.Weather.cs`).
//!
//! Debounces `Weather::suggest_async` (220 ms, up to 5 suggestions), maintains Up/Down
//! keyboard highlight, mouse hover highlight, and click/Enter selection.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use holm_core::system::weather::{Weather, WeatherPlace};
use holm_platform::UiDispatcher;
use holm_ui::display_list::{Brush, Color32};
use holm_ui::text::{TextStyle, TextTrimming};
use holm_ui::{
    CursorKind, DirtyFlags, Look, MotionScheduler, NodeId, NodeKind, Scene, TextNodeData,
};
use taffy::prelude::*;

use crate::state::timers;
use crate::windows::notch::home::clear_children;

pub const WEATHER_SUGGEST_DEBOUNCE_S: f64 = 0.250;

#[derive(Debug, Clone, PartialEq)]
pub enum WeatherSuggestAction {
    Accept(WeatherPlace),
    FallbackFind(String),
}

struct PendingSuggest {
    query: String,
    cancelled: Arc<AtomicBool>,
    places: Vec<WeatherPlace>,
}

/// Manages debounced city autocomplete inside `home::weather_setup`.
pub struct WeatherSuggestController {
    pub list_node: NodeId,
    pub suggestions: Vec<WeatherPlace>,
    pub highlight_idx: isize,
    row_nodes: Vec<NodeId>,
    pending_query: Option<String>,
    cancel_token: Option<Arc<AtomicBool>>,
    pending_result: Arc<Mutex<Option<PendingSuggest>>>,
    accepted: Arc<Mutex<Option<WeatherPlace>>>,
    hover_bg: Color32,
    ink_color: Color32,
    dim_color: Color32,
    font_key: String,
}

/// The rest of a place's label after its name, dimmed beside it ("Zurich" + "Switzerland").
pub fn place_region(place: &WeatherPlace) -> &str {
    place
        .label
        .strip_prefix(place.name.as_str())
        .and_then(|rest| rest.strip_prefix(", "))
        .unwrap_or("")
}

impl WeatherSuggestController {
    pub fn build(scene: &mut Scene, weather_setup: NodeId, look: &Look) -> Self {
        let list_node = scene.add_node(
            weather_setup,
            Style {
                flex_direction: FlexDirection::Column,
                size: Size {
                    width: percent(1.0),
                    height: auto(),
                },
                margin: taffy::Rect {
                    left: length(0.0),
                    top: length(4.0),
                    right: length(0.0),
                    bottom: length(0.0),
                },
                display: Display::None,
                ..Default::default()
            },
            NodeKind::Container {
                bg: Some(Brush::Solid(look.ink_a(0x12))),
                border: Some(holm_ui::BorderStyle {
                    brush: Brush::Solid(look.ink_a(0x22)),
                    width: 1.0,
                }),
                radii: [8.0; 4],
                shadow: None,
            },
        );

        Self {
            list_node,
            suggestions: Vec::new(),
            highlight_idx: -1,
            row_nodes: Vec::new(),
            pending_query: None,
            cancel_token: None,
            pending_result: Arc::new(Mutex::new(None)),
            accepted: Arc::new(Mutex::new(None)),
            hover_bg: look.ink_a(0x22),
            ink_color: look.ink,
            dim_color: look.dim_notch,
            font_key: look.font_key().to_string(),
        }
    }

    pub fn clear(&mut self, scene: &mut Scene, motion: &mut MotionScheduler, now_s: f64) {
        motion.set_timer_enabled(timers::TIMER_WEATHER_SUGGEST_220MS, false, now_s);
        self.pending_query = None;
        if let Some(c) = self.cancel_token.take() {
            c.store(true, Ordering::SeqCst);
        }
        self.suggestions.clear();
        self.highlight_idx = -1;
        self.row_nodes.clear();
        clear_children(scene, self.list_node);
        scene.set_visible(self.list_node, false);
    }

    pub fn on_input_changed(
        &mut self,
        scene: &mut Scene,
        motion: &mut MotionScheduler,
        query: &str,
        choosing_place: bool,
        now_s: f64,
    ) {
        if !choosing_place {
            return;
        }
        let trimmed = query.trim();
        if trimmed.chars().count() < 2 {
            self.clear(scene, motion, now_s);
            return;
        }
        self.pending_query = Some(trimmed.to_string());
        motion.set_timer(
            timers::TIMER_WEATHER_SUGGEST_220MS,
            WEATHER_SUGGEST_DEBOUNCE_S,
            false,
            now_s,
        );
    }

    pub fn on_debounce_fired(
        &mut self,
        choosing_place: bool,
        selftest_mode: bool,
        runtime_handle: Option<&tokio::runtime::Handle>,
        dispatcher: &Arc<dyn UiDispatcher>,
    ) {
        if !choosing_place || selftest_mode {
            return;
        }
        let Some(query) = self.pending_query.take() else {
            return;
        };
        if let Some(c) = self.cancel_token.take() {
            c.store(true, Ordering::SeqCst);
        }
        let cancelled = Arc::new(AtomicBool::new(false));
        self.cancel_token = Some(Arc::clone(&cancelled));
        let pending = Arc::clone(&self.pending_result);
        let disp = Arc::clone(dispatcher);

        let work = async move {
            if let Ok(places) = Weather::suggest_async(&query, 5).await {
                if cancelled.load(Ordering::SeqCst) {
                    return;
                }
                *pending.lock().unwrap_or_else(|e| e.into_inner()) = Some(PendingSuggest {
                    query,
                    cancelled,
                    places,
                });
                disp.post(Box::new(|| {}));
            }
        };

        if let Some(rt) = runtime_handle {
            rt.spawn(work);
        } else if let Ok(rt) = tokio::runtime::Handle::try_current() {
            rt.spawn(work);
        }
    }

    pub fn poll_pending(&mut self, scene: &mut Scene, choosing_place: bool) -> bool {
        let Some(res) = self
            .pending_result
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
        else {
            return false;
        };
        if res.cancelled.load(Ordering::SeqCst) || !choosing_place {
            return false;
        }
        let _ = &res.query;
        self.set_suggestions(scene, res.places);
        true
    }

    pub fn set_suggestions(&mut self, scene: &mut Scene, places: Vec<WeatherPlace>) {
        self.suggestions = places;
        self.highlight_idx = -1;
        self.render_rows(scene);
    }

    fn render_rows(&mut self, scene: &mut Scene) {
        clear_children(scene, self.list_node);
        self.row_nodes.clear();
        if self.suggestions.is_empty() {
            scene.set_visible(self.list_node, false);
            return;
        }
        scene.set_visible(self.list_node, true);
        for (idx, place) in self.suggestions.iter().enumerate() {
            let row = scene.add_node(
                self.list_node,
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
                    flex_direction: FlexDirection::Row,
                    gap: Size {
                        width: length(6.0),
                        height: length(0.0),
                    },
                    ..Default::default()
                },
                NodeKind::Container {
                    bg: None,
                    border: None,
                    radii: [6.0; 4],
                    shadow: None,
                },
            );
            let region = place_region(place);
            let name = if region.is_empty() { &place.label } else { &place.name };
            scene.add_node(
                row,
                Style {
                    flex_shrink: 0.0,
                    ..Style::default()
                },
                NodeKind::Text(Box::new(TextNodeData::new(
                    name.clone(),
                    TextStyle {
                        font_family: self.font_key.clone(),
                        font_size: 12.0,
                        color: self.ink_color,
                        trimming: TextTrimming::CharacterEllipsis,
                        max_lines: Some(1),
                        ..TextStyle::default()
                    },
                ))),
            );
            if !region.is_empty() {
                scene.add_node(
                    row,
                    Style {
                        min_size: Size {
                            width: length(0.0),
                            height: auto(),
                        },
                        flex_shrink: 1.0,
                        ..Style::default()
                    },
                    NodeKind::Text(Box::new(TextNodeData::new(
                        region.to_string(),
                        TextStyle {
                            font_family: self.font_key.clone(),
                            font_size: 11.0,
                            color: self.dim_color,
                            trimming: TextTrimming::CharacterEllipsis,
                            max_lines: Some(1),
                            ..TextStyle::default()
                        },
                    ))),
                );
            }
            if let Some(n) = scene.nodes.get_mut(row) {
                let acc = Arc::clone(&self.accepted);
                let p = place.clone();
                n.cursor = CursorKind::Pointer;
                n.handlers.on_pointer_down = Some(Arc::new(move |_, _| {
                    *acc.lock().unwrap_or_else(|e| e.into_inner()) = Some(p.clone());
                }));
            }
            let _ = idx;
            self.row_nodes.push(row);
        }
    }

    pub fn move_highlight(&mut self, scene: &mut Scene, delta: isize) {
        if self.suggestions.is_empty() {
            return;
        }
        let len = self.suggestions.len() as isize;
        let next = if self.highlight_idx < 0 {
            if delta >= 0 { 0 } else { len - 1 }
        } else {
            (self.highlight_idx + delta).clamp(0, len - 1)
        };
        self.set_highlight(scene, next);
    }

    pub fn set_highlight(&mut self, scene: &mut Scene, index: isize) {
        self.highlight_idx = index;
        for (i, &node_id) in self.row_nodes.iter().enumerate() {
            if let Some(n) = scene.nodes.get_mut(node_id)
                && let NodeKind::Container { ref mut bg, .. } = n.kind
            {
                *bg = if (i as isize) == index {
                    Some(Brush::Solid(self.hover_bg))
                } else {
                    None
                };
                scene.mark_dirty(node_id, DirtyFlags::PAINT);
            }
        }
    }

    pub fn highlighted_place(&self) -> Option<WeatherPlace> {
        if self.highlight_idx >= 0 {
            self.suggestions.get(self.highlight_idx as usize).cloned()
        } else {
            None
        }
    }

    pub fn take_accepted(&self) -> Option<WeatherPlace> {
        self.accepted
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use holm_core::settings::AppSettings;

    #[test]
    fn suggestion_rows_split_the_name_from_its_region() {
        let place = |name: &str, label: &str| WeatherPlace {
            name: name.into(),
            label: label.into(),
            latitude: 0.0,
            longitude: 0.0,
        };
        assert_eq!(place_region(&place("Zurich", "Zurich, Switzerland")), "Switzerland");
        assert_eq!(place_region(&place("Zug", "Zug")), "");
        assert_eq!(place_region(&place("Bern", "Berne, Switzerland")), "");
    }

    #[test]
    fn weather_suggest_highlight_navigation_and_clear() {
        let mut scene = Scene::new();
        let mut motion = MotionScheduler::new();
        let look = Look::from_settings(&AppSettings::default());
        let root = scene.root;
        let mut ctrl = WeatherSuggestController::build(&mut scene, root, &look);

        // Short query clears
        ctrl.on_input_changed(&mut scene, &mut motion, "a", true, 0.0);
        assert!(ctrl.suggestions.is_empty());

        ctrl.set_suggestions(
            &mut scene,
            vec![
                WeatherPlace {
                    name: "Zurich".into(),
                    label: "Zurich, Switzerland".into(),
                    latitude: 47.37,
                    longitude: 8.54,
                },
                WeatherPlace {
                    name: "Zug".into(),
                    label: "Zug, Switzerland".into(),
                    latitude: 47.17,
                    longitude: 8.51,
                },
            ],
        );
        ctrl.move_highlight(&mut scene, 1);
        assert_eq!(ctrl.highlighted_place().unwrap().name, "Zurich");
        ctrl.move_highlight(&mut scene, 1);
        assert_eq!(ctrl.highlighted_place().unwrap().name, "Zug");

        ctrl.clear(&mut scene, &mut motion, 1.0);
        assert!(ctrl.suggestions.is_empty());
        assert_eq!(ctrl.highlighted_place(), None);
    }
}

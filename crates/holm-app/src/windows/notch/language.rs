//! Localization bridge & `Settings › Language` page (`Holm.App/NotchWindow.Language.cs`).
//!
//! `tr()` delegates to [`crate::l10n::L10n::t`], which embeds the upstream
//! `Holm.App/Localization/*.json` catalogs.

use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex};

use holm_core::settings::AppSettings;
use holm_ui::display_list::Brush;
use holm_ui::text::TextStyle;
use holm_ui::{BorderStyle, CursorKind, HubTheme, NodeId, NodeKind, NotchButton, Scene, TextNodeData};
use taffy::prelude::*;

use crate::windows::notch::ai_wings::wire_notch_button;
use crate::windows::notch::home::clear_children;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LanguageOption {
    pub code: &'static str,
    pub label: &'static str,
    pub catalog: Option<&'static str>,
}

/// Supported interface languages matching `Holm.App/Localization/L10n.cs`.
pub const LANGUAGES: &[LanguageOption] = &[
    LanguageOption {
        code: "system",
        label: "System default",
        catalog: None,
    },
    LanguageOption {
        code: "en",
        label: "English",
        catalog: None,
    },
    LanguageOption {
        code: "de",
        label: "Deutsch",
        catalog: Some("German"),
    },
    LanguageOption {
        code: "es",
        label: "Español",
        catalog: Some("Spanish"),
    },
    LanguageOption {
        code: "it",
        label: "Italiano",
        catalog: Some("Italian"),
    },
    LanguageOption {
        code: "fr",
        label: "Français",
        catalog: Some("French"),
    },
    LanguageOption {
        code: "gsw",
        label: "Schwiizerdütsch",
        catalog: Some("SwissGerman"),
    },
];

/// Translates `key` with the active catalog (`L10n.T`), returning a `'static` string.
///
/// Each distinct translation is interned once, so the memory used is bounded by the
/// catalog size, never by the number of calls.
pub fn tr(key: &'static str) -> &'static str {
    static INTERNED: LazyLock<Mutex<HashMap<String, &'static str>>> =
        LazyLock::new(|| Mutex::new(HashMap::new()));
    let translated = crate::l10n::L10n::t(key);
    if translated == key {
        return key;
    }
    let mut map = INTERNED.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(&s) = map.get(&translated) {
        return s;
    }
    let leaked: &'static str = Box::leak(translated.clone().into_boxed_str());
    map.insert(translated, leaked);
    leaked
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LanguagePageAction {
    SelectLanguage(String),
    RestartRequested,
}

/// Controller for `Settings › Language`.
pub struct LanguagePageController {
    pub root: NodeId,
    pub restart_banner: NodeId,
    pub list_node: NodeId,
    pub restart_visible: bool,
    pub actions: Arc<Mutex<Vec<LanguagePageAction>>>,
}

impl LanguagePageController {
    pub fn build(scene: &mut Scene, parent: NodeId, settings: &AppSettings, theme: &HubTheme) -> Self {
        let actions = Arc::new(Mutex::new(Vec::new()));
        let look = &theme.look;
        let font = look.font_key().to_string();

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

        let restart_banner = scene.add_node(
            root,
            Style {
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::CENTER,
                justify_content: JustifyContent::SPACE_BETWEEN,
                padding: taffy::Rect {
                    left: length(14.0),
                    top: length(10.0),
                    right: length(14.0),
                    bottom: length(10.0),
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
                bg: Some(theme.selected.clone()),
                border: Some(BorderStyle {
                    brush: Brush::Solid(theme.line),
                    width: 1.0,
                }),
                radii: [theme.round(10.0) as f32; 4],
                shadow: None,
            },
        );
        scene.add_node(
            restart_banner,
            Style {
                flex_grow: 1.0,
                ..Default::default()
            },
            NodeKind::Text(Box::new(TextNodeData::new(
                tr("Restart Holm to apply this change."),
                TextStyle {
                    font_family: font.clone(),
                    font_size: 12.5,
                    color: look.ink,
                    ..TextStyle::default()
                },
            ))),
        );
        let restart_btn = NotchButton::pill(
            look,
            tr("Restart"),
            Some(Brush::Solid(theme.accent)),
        );
        {
            let a = Arc::clone(&actions);
            restart_btn.set_on_click(Some(Arc::new(move || {
                a.lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push(LanguagePageAction::RestartRequested);
            })));
        }
        let restart_btn_node = scene.add_node(
            restart_banner,
            Style {
                margin: taffy::Rect {
                    left: length(10.0),
                    top: length(0.0),
                    right: length(0.0),
                    bottom: length(0.0),
                },
                ..Default::default()
            },
            NodeKind::Custom(Box::new(restart_btn.clone())),
        );
        wire_notch_button(scene, restart_btn_node, &restart_btn);

        let list_node = scene.add_node(
            root,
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

        let ctrl = Self {
            root,
            restart_banner,
            list_node,
            restart_visible: false,
            actions,
        };
        ctrl.refresh(scene, settings, theme);
        ctrl
    }

    pub fn refresh(&self, scene: &mut Scene, settings: &AppSettings, theme: &HubTheme) {
        clear_children(scene, self.list_node);
        scene.set_visible(self.restart_banner, self.restart_visible);

        let look = &theme.look;
        let font = look.font_key().to_string();
        let chosen_code = normalize_language(&settings.language);

        for entry in LANGUAGES {
            let chosen = entry.code == chosen_code;
            let row = scene.add_node(
                self.list_node,
                Style {
                    flex_direction: FlexDirection::Row,
                    align_items: AlignItems::CENTER,
                    justify_content: JustifyContent::SPACE_BETWEEN,
                    size: Size {
                        width: percent(1.0),
                        height: auto(),
                    },
                    padding: taffy::Rect {
                        left: length(14.0),
                        top: length(11.0),
                        right: length(14.0),
                        bottom: length(11.0),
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
                    bg: Some(if chosen {
                        theme.selected.clone()
                    } else {
                        theme.card.clone()
                    }),
                    border: Some(BorderStyle {
                        brush: Brush::Solid(theme.line),
                        width: 1.0,
                    }),
                    radii: [theme.round(10.0) as f32; 4],
                    shadow: None,
                },
            );
            let label = if entry.code == "system" {
                tr(entry.label)
            } else {
                entry.label
            };
            scene.add_node(
                row,
                Style::default(),
                NodeKind::Text(Box::new(TextNodeData::new(
                    label,
                    TextStyle {
                        font_family: font.clone(),
                        font_size: 13.0,
                        weight: if chosen { 600 } else { 400 },
                        color: look.ink,
                        ..TextStyle::default()
                    },
                ))),
            );
            if chosen {
                scene.add_node(
                    row,
                    Style::default(),
                    NodeKind::Text(Box::new(TextNodeData::new(
                        "\u{E73E}",
                        TextStyle {
                            font_family: "icons".to_string(),
                            font_size: 13.0,
                            color: theme.accent,
                            ..TextStyle::default()
                        },
                    ))),
                );
            }
            if !chosen && let Some(n) = scene.nodes.get_mut(row) {
                let acts = Arc::clone(&self.actions);
                let code = entry.code.to_string();
                n.cursor = CursorKind::Pointer;
                n.handlers.on_pointer_enter = Some(Arc::new(move |_| {}));
                n.handlers.on_pointer_down = Some(Arc::new(move |_, _| {
                    acts.lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .push(LanguagePageAction::SelectLanguage(code.clone()));
                }));
            }
        }
    }

    pub fn select_language(
        &mut self,
        scene: &mut Scene,
        settings: &mut AppSettings,
        theme: &HubTheme,
        code: &str,
    ) -> bool {
        let next = normalize_language(code);
        if normalize_language(&settings.language) == next {
            return false;
        }
        settings.language = next.to_string();
        settings.save();
        self.restart_visible = true;
        self.refresh(scene, settings, theme);
        true
    }

    pub fn drain_actions(&self) -> Vec<LanguagePageAction> {
        let mut guard = self.actions.lock().unwrap_or_else(|e| e.into_inner());
        std::mem::take(&mut *guard)
    }

    pub fn drain_and_apply(
        &mut self,
        scene: &mut Scene,
        settings: &mut AppSettings,
        theme: &HubTheme,
    ) -> (bool, Vec<LanguagePageAction>) {
        let acts = self.drain_actions();
        let mut changed = false;
        let mut forwarded = Vec::new();
        for act in acts {
            match act {
                LanguagePageAction::SelectLanguage(code) => {
                    if self.select_language(scene, settings, theme, &code) {
                        changed = true;
                    }
                }
                LanguagePageAction::RestartRequested => {
                    forwarded.push(LanguagePageAction::RestartRequested);
                }
            }
        }
        (changed, forwarded)
    }
}

pub fn normalize_language(code: &str) -> &'static str {
    let trimmed = code.trim();
    LANGUAGES
        .iter()
        .find(|e| e.code.eq_ignore_ascii_case(trimmed))
        .map(|e| e.code)
        .unwrap_or("system")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn language_catalog_matches_csharp_and_select_updates_restart_banner() {
        assert_eq!(LANGUAGES.len(), 7);
        assert_eq!(LANGUAGES[0].code, "system");
        assert_eq!(LANGUAGES[6].code, "gsw");
        assert_eq!(normalize_language("DE"), "de");
        assert_eq!(normalize_language("unknown"), "system");

        let mut scene = Scene::new();
        let mut settings = AppSettings::default();
        let theme = HubTheme::from_settings(&settings);
        let root = scene.root;
        let mut ctrl = LanguagePageController::build(&mut scene, root, &settings, &theme);
        assert!(!ctrl.restart_visible);

        // Selecting the already active code is a no-op
        assert!(!ctrl.select_language(&mut scene, &mut settings, &theme, "system"));
        assert!(!ctrl.restart_visible);

        // Selecting "de" updates settings and shows restart banner
        assert!(ctrl.select_language(&mut scene, &mut settings, &theme, "de"));
        assert_eq!(settings.language, "de");
        assert!(ctrl.restart_visible);
    }
}

//! The AI launcher at the bottom right of the open notch (`NotchWindow.Ai.cs`): a preset opens
//! its website, a chosen app opens that app. Right-click › Customize › AI button picks it.

use std::path::Path;

use holm_core::security::SecurityGuards;
use holm_core::settings::AppSettings;
use holm_platform::PlatformServices;
use holm_ui::{SurfaceRole, UiEngine};

use super::{NotchCommand, NotchWindow};
use crate::host::{FileFilterSpec, FilePickPurpose, FilePickerOptions, HostSession, MenuItemSpec};
use crate::l10n::L10n;
use crate::state::AppState;

pub const AI_CUSTOM: &str = "custom";

/// `(key, name, website)` as C# `AiPresets`.
pub const AI_PRESETS: [(&str, &str, &str); 5] = [
    ("claude", "Claude", "https://claude.ai/new"),
    ("gemini", "Gemini", "https://gemini.google.com/app"),
    ("chatgpt", "ChatGPT", "https://chatgpt.com/"),
    ("copilot", "Microsoft Copilot", "https://copilot.microsoft.com/"),
    ("github-copilot", "GitHub Copilot", "https://github.com/copilot"),
];

/// What the AI menu picked (`ai_set:<key>`, `ai_pick`, `ai_off`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AiMenuPick {
    Preset(String),
    Custom,
    Choose,
    Off,
}

impl AiMenuPick {
    pub fn parse(id: &str) -> Option<Self> {
        match id {
            "ai_pick" => Some(Self::Choose),
            "ai_off" => Some(Self::Off),
            "ai_custom" => Some(Self::Custom),
            other => other
                .strip_prefix("ai_set:")
                .filter(|k| AI_PRESETS.iter().any(|(key, _, _)| key == k))
                .map(|k| Self::Preset(k.to_string())),
        }
    }
}

fn file_stem(path: &str) -> Option<String> {
    Path::new(path)
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .filter(|s| !s.is_empty())
}

/// The name on the button, `None` while it is off (`AiName`).
pub fn ai_name(settings: &AppSettings) -> Option<String> {
    match settings.ai.as_deref() {
        Some(AI_CUSTOM) => settings.ai_path.as_deref().and_then(file_stem),
        Some(key) => AI_PRESETS
            .iter()
            .find(|(k, _, _)| *k == key)
            .map(|(_, name, _)| (*name).to_string()),
        None => None,
    }
}

/// Presets, the chosen app, Choose app…, and Off (`FillAiMenu`).
pub fn ai_menu(settings: &AppSettings) -> MenuItemSpec {
    let current = settings.ai.as_deref();
    let choice = |id: String, label: String, key: Option<&str>| MenuItemSpec::Action {
        id,
        label,
        enabled: true,
        checked: Some(current == key),
    };
    let mut items: Vec<MenuItemSpec> = AI_PRESETS
        .iter()
        .map(|(key, name, _)| choice(format!("ai_set:{key}"), (*name).to_string(), Some(key)))
        .collect();
    if let Some(name) = settings.ai_path.as_deref().and_then(file_stem) {
        items.push(choice("ai_custom".into(), name, Some(AI_CUSTOM)));
    }
    items.push(MenuItemSpec::Separator);
    items.push(MenuItemSpec::Action {
        id: "ai_pick".into(),
        label: "Choose app…".into(),
        enabled: true,
        checked: None,
    });
    items.push(choice("ai_off".into(), "Off".into(), None));
    MenuItemSpec::Submenu {
        label: "AI button".into(),
        enabled: true,
        items,
    }
}

impl NotchWindow {
    /// Shows the launcher with its mark, or hides it (`UpdateAiButton`).
    pub(crate) fn refresh_ai_launcher(&mut self, engine: &mut UiEngine, state: &AppState) {
        if let Some(surf) = engine.surfaces.get_mut(&SurfaceRole::OverlayNotch) {
            self.ai_wings
                .update_launcher(&mut surf.scene, &mut engine.textures, &state.look, &state.settings);
        }
    }

    /// The menu picked an AI (or Off, or Choose app…). Returns whether settings changed.
    pub(crate) fn pick_ai(
        &mut self,
        pick: AiMenuPick,
        engine: &mut UiEngine,
        state: &mut AppState,
        session: &mut Option<&mut dyn HostSession>,
    ) -> bool {
        let (key, path) = match pick {
            AiMenuPick::Preset(k) => (Some(k), state.settings.ai_path.clone()),
            AiMenuPick::Custom => (Some(AI_CUSTOM.to_string()), state.settings.ai_path.clone()),
            AiMenuPick::Off => (None, state.settings.ai_path.clone()),
            AiMenuPick::Choose => {
                let Some(sess) = session.as_deref_mut() else {
                    return false;
                };
                let filters = if cfg!(windows) {
                    vec![FileFilterSpec {
                        name: L10n::t("Apps and shortcuts"),
                        extensions: ["exe", "lnk", "url", "appref-ms"].map(String::from).to_vec(),
                    }]
                } else {
                    Vec::new()
                };
                // The choice comes back in `choose_ai_app`.
                state.file_picks.open(
                    sess,
                    Some(SurfaceRole::OverlayNotch),
                    &FilePickerOptions {
                        title: L10n::t("Choose the app the AI button opens"),
                        allow_multiple: false,
                        filters,
                    },
                    FilePickPurpose::AiApp,
                );
                return false;
            }
        };
        state.settings.ai = key;
        state.settings.ai_path = path;
        self.refresh_ai_launcher(engine, state);
        true
    }

    /// The app picked for the AI button ("Choose app…" answered).
    pub(crate) fn choose_ai_app(&mut self, engine: &mut UiEngine, state: &mut AppState, path: &Path) {
        state.settings.ai = Some(AI_CUSTOM.to_string());
        state.settings.ai_path = Some(path.to_string_lossy().into_owned());
        self.refresh_ai_launcher(engine, state);
        self.pending_commands.push(NotchCommand::SaveSettings);
    }

    /// The launcher was clicked: closes the notch and opens the site or app (`OpenAi`).
    pub(crate) fn open_ai_launcher(
        &mut self,
        settings: &AppSettings,
        platform: &PlatformServices,
        motion: &mut holm_ui::MotionScheduler,
        now_s: f64,
    ) {
        let custom = settings.ai.as_deref() == Some(AI_CUSTOM);
        let target = if custom {
            settings.ai_path.clone()
        } else {
            AI_PRESETS
                .iter()
                .find(|(k, _, _)| Some(*k) == settings.ai.as_deref())
                .map(|(_, _, web)| (*web).to_string())
        };
        let Some(target) = target else {
            return;
        };
        self.motion.record_closed_at(self.last_pointer);
        self.expanded_request = false;
        let opened = if !custom {
            platform.shell.open(Path::new(&target));
            true
        } else if cfg!(target_os = "linux") && target.ends_with(".desktop") {
            file_stem(&target).is_some_and(|entry| {
                SecurityGuards::is_safe_linux_app_id(Some(&entry)) && platform.shell.open_app(&entry)
            })
        } else if SecurityGuards::is_link(Path::new(&target)) {
            // Refused: a link could be swapped for something else after it was chosen.
            false
        } else {
            platform.shell.open(Path::new(&target));
            true
        };
        if !opened {
            holm_core::diag::Diag::log("AI button: refused or failed");
            let name = ai_name(settings).unwrap_or_default();
            self.notify.show_peek(
                &format!("{}{name}", L10n::t("Can't open ")),
                "",
                3.0,
                now_s,
                motion,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_and_menu_ids() {
        let mut s = AppSettings {
            ai: None,
            ..AppSettings::default()
        };
        assert_eq!(ai_name(&s), None);
        s.ai = Some("gemini".into());
        assert_eq!(ai_name(&s).as_deref(), Some("Gemini"));
        s.ai = Some(AI_CUSTOM.into());
        s.ai_path = Some("/usr/share/applications/org.example.Chat.desktop".into());
        assert_eq!(ai_name(&s).as_deref(), Some("org.example.Chat"));
        assert_eq!(AiMenuPick::parse("ai_set:claude"), Some(AiMenuPick::Preset("claude".into())));
        assert_eq!(AiMenuPick::parse("ai_set:evil"), None);
        assert_eq!(AiMenuPick::parse("ai_off"), Some(AiMenuPick::Off));
        let MenuItemSpec::Submenu { items, .. } = ai_menu(&s) else {
            panic!("submenu");
        };
        // 5 presets, the chosen app, separator, Choose app…, Off.
        assert_eq!(items.len(), 9);
    }
}

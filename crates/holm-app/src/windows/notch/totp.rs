//! Open-notch authenticator (TOTP) tool (`Holm.App/NotchWindow.Totp.cs`).
//!
//! Displays a 2-column grid of sealed TOTP tiles with current code, next code, remaining seconds,
//! one-click copy, and clipboard 2FA offer detection.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use holm_core::settings::AppSettings;
use holm_core::sharing::SharingError;
use holm_core::totp::{TotpCode, TotpEntry, TotpParser, TotpStore};
use holm_platform::{ClipPrivacy, IdentityPlatform};
use holm_ui::display_list::Color32;
use holm_ui::text::{TextStyle, TextTrimming};
use holm_ui::{
    Look, MotionScheduler, NodeId, NodeKind, NotchButton, NotchButtonContent, Scene, ScrollData,
    TextNodeData,
};
use taffy::prelude::*;

use crate::state::timers;
use crate::windows::notch::ai_wings::wire_notch_button;
use crate::windows::notch::home::clear_children;
use crate::windows::notch::language::tr;

pub const TOTP_GLYPH: char = '\u{E8D7}';
const RED_COLOR: Color32 = Color32(0xFFFF_453A);
const GREEN_COLOR: Color32 = Color32(0xFF30_D158);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TotpAction {
    OpenSettings,
    CopyEntry(String),
}

#[derive(Clone)]
struct TotpTileNodes {
    entry: TotpEntry,
    remaining_node: NodeId,
    next_node: NodeId,
    code_node: NodeId,
}

/// Manages `TotpStore`, the open-notch TOTP page, 1s tile refresh, and clipboard 2FA prompts.
pub struct TotpController {
    pub store: Arc<TotpStore>,
    pub page_node: NodeId,
    pub empty_node: NodeId,
    pub rows_node: NodeId,
    tiles: Vec<TotpTileNodes>,
    copied_id: Option<String>,
    copied_until_ms: i64,
    pub last_copied_code: Option<String>,
    pub last_suggested_secret: Option<String>,
    ink_color: Color32,
    faint_color: Color32,
    dim_color: Color32,
    accent_color: Color32,
    font_key: String,
    actions: Arc<Mutex<Vec<TotpAction>>>,
    dirty_from_store: Arc<Mutex<bool>>,
}

pub fn open_totp_store(storage_dir: &std::path::Path, identity: Arc<dyn IdentityPlatform>) -> Arc<TotpStore> {
    let id_p = Arc::clone(&identity);
    let id_u = identity;
    Arc::new(TotpStore::with_closures(
        storage_dir.join("totp.json"),
        move |data, entropy| {
            id_p.protect(data, entropy)
                .map_err(|e| SharingError::Identity(e.to_string()))
        },
        move |data, entropy| {
            id_u.unprotect(data, entropy)
                .map_err(|e| SharingError::Identity(e.to_string()))
        },
    ))
}

impl TotpController {
    pub fn build(
        scene: &mut Scene,
        parent: NodeId,
        look: &Look,
        storage_dir: PathBuf,
        identity: Arc<dyn IdentityPlatform>,
    ) -> Self {
        let store = open_totp_store(&storage_dir, identity);
        let dirty_from_store = Arc::new(Mutex::new(false));
        {
            let dirty = Arc::clone(&dirty_from_store);
            store.on_changed(move || {
                *dirty.lock().unwrap_or_else(|e| e.into_inner()) = true;
            });
        }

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

        // Header row: "Authenticator" + "+" button opening Settings › Authenticator
        let header = scene.add_node(
            page_node,
            Style {
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::CENTER,
                justify_content: JustifyContent::SPACE_BETWEEN,
                margin: taffy::Rect {
                    left: length(2.0),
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
            header,
            Style::default(),
            NodeKind::Text(Box::new(TextNodeData::new(
                look.heading(tr("Authenticator")),
                TextStyle {
                    font_family: font.clone(),
                    font_size: 11.0,
                    color: look.dim_notch,
                    ..TextStyle::default()
                },
            ))),
        );
        let manage_btn = NotchButton::default_round(look, NotchButtonContent::Label("+".into()));
        {
            let acts = Arc::clone(&actions);
            manage_btn.set_on_click(Some(Arc::new(move || {
                acts.lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push(TotpAction::OpenSettings);
            })));
        }
        let manage_node = scene.add_node(
            header,
            Style {
                size: Size {
                    width: length(24.0),
                    height: length(24.0),
                },
                align_items: AlignItems::CENTER,
                justify_content: JustifyContent::CENTER,
                ..Default::default()
            },
            NodeKind::Custom(Box::new(manage_btn.clone())),
        );
        wire_notch_button(scene, manage_node, &manage_btn);
        scene.set_tooltip(manage_node, Some("Add or import 2FA codes in Settings"));

        let empty_node = scene.add_node(
            page_node,
            Style {
                margin: taffy::Rect {
                    left: length(2.0),
                    top: length(4.0),
                    right: length(2.0),
                    bottom: length(6.0),
                },
                display: Display::None,
                ..Default::default()
            },
            NodeKind::Text(Box::new(TextNodeData::new(
                tr("No authenticator codes yet."),
                TextStyle {
                    font_family: font.clone(),
                    font_size: 12.5,
                    color: look.faint_notch,
                    ..TextStyle::default()
                },
            ))),
        );

        let scroll = scene.add_node(
            page_node,
            Style {
                flex_direction: FlexDirection::Column,
                size: Size {
                    width: percent(1.0),
                    height: auto(),
                },
                max_size: Size {
                    width: auto(),
                    height: length(230.0),
                },
                ..Default::default()
            },
            NodeKind::ScrollView(ScrollData::default()),
        );
        let rows_node = scene.add_node(
            scroll,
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

        Self {
            store,
            page_node,
            empty_node,
            rows_node,
            tiles: Vec::new(),
            copied_id: None,
            copied_until_ms: 0,
            last_copied_code: None,
            last_suggested_secret: None,
            ink_color: look.ink,
            faint_color: look.faint_notch,
            dim_color: look.dim_notch,
            accent_color: look.accent,
            font_key: font,
            actions,
            dirty_from_store,
        }
    }

    pub fn take_store_dirty(&self) -> bool {
        let mut g = self
            .dirty_from_store
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let v = *g;
        *g = false;
        v
    }

    #[allow(clippy::too_many_arguments)]
    pub fn show(
        &mut self,
        scene: &mut Scene,
        look: &Look,
        motion: &mut MotionScheduler,
        active: bool,
        now_s: f64,
        now_unix_s: i64,
        now_ms: i64,
    ) {
        clear_children(scene, self.rows_node);
        self.tiles.clear();
        let entries = self.store.active();
        scene.set_visible(self.empty_node, entries.is_empty());

        if entries.is_empty() {
            motion.set_timer_enabled(timers::TIMER_TOTP_1S, false, now_s);
            let add_btn = NotchButton::row(look, NotchButtonContent::None);
            {
                let acts = Arc::clone(&self.actions);
                add_btn.set_on_click(Some(Arc::new(move || {
                    acts.lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .push(TotpAction::OpenSettings);
                })));
            }
            let row_node = scene.add_node(
                self.rows_node,
                Style {
                    size: Size {
                        width: percent(1.0),
                        height: auto(),
                    },
                    padding: taffy::Rect {
                        left: length(8.0),
                        top: length(6.0),
                        right: length(8.0),
                        bottom: length(6.0),
                    },
                    ..Default::default()
                },
                NodeKind::Custom(Box::new(add_btn.clone())),
            );
            wire_notch_button(scene, row_node, &add_btn);
            scene.add_node(
                row_node,
                Style::default(),
                NodeKind::Text(Box::new(TextNodeData::new(
                    tr("Add a QR code or key in Settings…"),
                    TextStyle {
                        font_family: self.font_key.clone(),
                        font_size: 12.5,
                        color: self.accent_color,
                        ..TextStyle::default()
                    },
                ))),
            );
            return;
        }

        for chunk in entries.chunks(2) {
            let pair = scene.add_node(
                self.rows_node,
                Style {
                    flex_direction: FlexDirection::Row,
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
            self.add_tile(scene, pair, look, &chunk[0], false);
            if let Some(right) = chunk.get(1) {
                self.add_tile(scene, pair, look, right, true);
            } else {
                // Spacer keeps single last tile left-aligned at 50% width like UniformGrid/2-col Grid
                scene.add_node(
                    pair,
                    Style {
                        flex_grow: 1.0,
                        flex_basis: length(0.0),
                        margin: taffy::Rect {
                            left: length(6.0),
                            top: length(0.0),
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
            }
        }

        self.update_tiles(scene, now_unix_s, now_ms);
        if active {
            motion.set_timer(timers::TIMER_TOTP_1S, 1.0, true, now_s);
        }
    }

    fn add_tile(
        &mut self,
        scene: &mut Scene,
        pair: NodeId,
        look: &Look,
        entry: &TotpEntry,
        is_right: bool,
    ) {
        let tile_btn = NotchButton::row(look, NotchButtonContent::None);
        {
            let acts = Arc::clone(&self.actions);
            let id = entry.id.clone();
            tile_btn.set_on_click(Some(Arc::new(move || {
                acts.lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push(TotpAction::CopyEntry(id.clone()));
            })));
        }
        let tile_node = scene.add_node(
            pair,
            Style {
                flex_grow: 1.0,
                flex_basis: length(0.0),
                flex_direction: FlexDirection::Column,
                margin: taffy::Rect {
                    left: length(if is_right { 6.0 } else { 0.0 }),
                    top: length(0.0),
                    right: length(0.0),
                    bottom: length(0.0),
                },
                padding: taffy::Rect {
                    left: length(8.0),
                    top: length(6.0),
                    right: length(8.0),
                    bottom: length(6.0),
                },
                ..Default::default()
            },
            NodeKind::Custom(Box::new(tile_btn.clone())),
        );
        wire_notch_button(scene, tile_node, &tile_btn);
        let copy_tip = crate::l10n::L10n::t("Click to copy the current code");
        let tip = match entry.account.as_deref().map(str::trim) {
            Some(account) if !account.is_empty() => format!("{account} \u{b7} {copy_tip}"),
            _ => copy_tip,
        };
        scene.set_tooltip(tile_node, Some(&tip));

        let top = scene.add_node(
            tile_node,
            Style {
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::CENTER,
                justify_content: JustifyContent::SPACE_BETWEEN,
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
            top,
            Style {
                flex_grow: 1.0,
                flex_shrink: 1.0,
                margin: taffy::Rect {
                    left: length(0.0),
                    top: length(0.0),
                    right: length(6.0),
                    bottom: length(0.0),
                },
                ..Default::default()
            },
            NodeKind::Text(Box::new(TextNodeData::new(
                entry.display_title(),
                TextStyle {
                    font_family: self.font_key.clone(),
                    font_size: 12.0,
                    weight: 500,
                    color: self.dim_color,
                    trimming: TextTrimming::CharacterEllipsis,
                    max_lines: Some(1),
                    ..TextStyle::default()
                },
            ))),
        );
        let remaining_node = scene.add_node(
            top,
            Style {
                flex_shrink: 0.0,
                ..Default::default()
            },
            NodeKind::Text(Box::new(TextNodeData::new(
                "30s",
                TextStyle {
                    font_family: self.font_key.clone(),
                    font_size: 10.0,
                    color: self.faint_color,
                    ..TextStyle::default()
                },
            ))),
        );

        let next_node = scene.add_node(
            tile_node,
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
                "",
                TextStyle {
                    font_family: "mono".to_string(),
                    font_size: 10.0,
                    color: self.faint_color,
                    ..TextStyle::default()
                },
            ))),
        );
        let code_node = scene.add_node(
            tile_node,
            Style {
                min_size: Size {
                    width: auto(),
                    height: length(28.0),
                },
                margin: taffy::Rect {
                    left: length(0.0),
                    top: length(2.0),
                    right: length(0.0),
                    bottom: length(0.0),
                },
                ..Default::default()
            },
            NodeKind::Text(Box::new(TextNodeData::new(
                "",
                TextStyle {
                    font_family: "mono".to_string(),
                    font_size: 21.0,
                    weight: 700,
                    color: self.ink_color,
                    ..TextStyle::default()
                },
            ))),
        );

        self.tiles.push(TotpTileNodes {
            entry: entry.clone(),
            remaining_node,
            next_node,
            code_node,
        });
    }

    pub fn update_tiles(&self, scene: &mut Scene, now_unix_s: i64, now_ms: i64) {
        for tile in &self.tiles {
            let generated = TotpCode::generate(&tile.entry, Some(now_unix_s));
            let copied = self.copied_id.as_deref() == Some(&tile.entry.id) && now_ms < self.copied_until_ms;
            scene.set_text(tile.remaining_node, format!("{}s", generated.remaining));
            if let Some(n) = scene.nodes.get_mut(tile.remaining_node)
                && let NodeKind::Text(ref mut td) = n.kind
            {
                td.style.color = if generated.remaining <= 5 {
                    RED_COLOR
                } else {
                    self.faint_color
                };
                td.cached_layout = None;
            }
            scene.set_text(
                tile.next_node,
                format!("Next {}", TotpCode::format(&generated.next_code)),
            );
            if copied {
                scene.set_text(tile.code_node, tr("Copied"));
                if let Some(n) = scene.nodes.get_mut(tile.code_node)
                    && let NodeKind::Text(ref mut td) = n.kind
                {
                    td.style.font_family = self.font_key.clone();
                    td.style.font_size = 15.0;
                    td.style.color = GREEN_COLOR;
                    td.cached_layout = None;
                }
            } else {
                scene.set_text(tile.code_node, TotpCode::format(&generated.code));
                if let Some(n) = scene.nodes.get_mut(tile.code_node)
                    && let NodeKind::Text(ref mut td) = n.kind
                {
                    td.style.font_family = "mono".to_string();
                    td.style.font_size = 21.0;
                    td.style.color = if generated.remaining <= 5 {
                        RED_COLOR
                    } else {
                        self.ink_color
                    };
                    td.cached_layout = None;
                }
            }
        }
    }

    pub fn copy_entry_code(
        &mut self,
        scene: &mut Scene,
        id: &str,
        now_unix_s: i64,
        now_ms: i64,
    ) -> Option<String> {
        let entry = self
            .store
            .active()
            .into_iter()
            .find(|e| e.id == id)?;
        let code = TotpCode::generate(&entry, Some(now_unix_s)).code;
        self.last_copied_code = Some(code.clone());
        self.copied_id = Some(entry.id);
        self.copied_until_ms = now_ms + 1400;
        self.update_tiles(scene, now_unix_s, now_ms);
        Some(code)
    }

    /// Detects 2FA links/keys on clipboard (`CheckClipboardForTotpAsync`), respecting `ClipPrivacy`
    /// and avoiding re-prompting for the user's just-copied TOTP code or already-stored secrets.
    pub fn check_clipboard_offer(
        &mut self,
        settings: &AppSettings,
        privacy: ClipPrivacy,
        text: Option<&str>,
        can_show_task: bool,
    ) -> Option<Vec<TotpEntry>> {
        if !settings.totp || !can_show_task || privacy != ClipPrivacy::Keep {
            return None;
        }
        let text = text?;
        if self.last_copied_code.as_deref() == Some(text) {
            return None;
        }
        let detected = TotpParser::detect_in_clipboard(Some(text))?;
        let fresh: Vec<TotpEntry> = detected
            .into_iter()
            .filter(|e| !self.store.has_secret(&e.secret))
            .collect();
        if fresh.is_empty() {
            return None;
        }
        let fp = fresh[0].secret.clone();
        if self.last_suggested_secret.as_deref() == Some(&fp) {
            return None;
        }
        self.last_suggested_secret = Some(fp);
        Some(fresh)
    }

    pub fn drain_actions(&self) -> Vec<TotpAction> {
        let mut guard = self.actions.lock().unwrap_or_else(|e| e.into_inner());
        std::mem::take(&mut *guard)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn totp_controller_stores_generates_copies_and_offers_clipboard_imports() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!(
            "holm-totp-ctrl-test-{}-{nanos}",
            std::process::id(),
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let mut scene = Scene::new();
        let mut motion = MotionScheduler::new();
        let settings = AppSettings::default();
        let look = Look::from_settings(&settings);
        let root = scene.root;
        let mut ctrl = TotpController::build(
            &mut scene,
            root,
            &look,
            dir.clone(),
            Arc::new(holm_platform::UnixIdentityPlatform::new(&dir)),
        );

        let uri = "otpauth://totp/GitHub:octocat?secret=JBSWY3DPEHPK3PXP&issuer=GitHub";
        let offer = ctrl
            .check_clipboard_offer(&settings, ClipPrivacy::Keep, Some(uri), true)
            .expect("should offer valid otpauth URI");
        assert_eq!(offer.len(), 1);
        // Same fingerprint is not suggested twice
        assert!(
            ctrl.check_clipboard_offer(&settings, ClipPrivacy::Keep, Some(uri), true)
                .is_none()
        );
        // Sensitive clipboard is never read/offered
        assert!(
            ctrl.check_clipboard_offer(&settings, ClipPrivacy::Skip, Some(uri), true)
                .is_none()
        );

        let saved = ctrl.store.add(&offer[0]).expect("add totp entry");
        ctrl.show(&mut scene, &look, &mut motion, true, 0.0, 1_700_000_000, 1000);
        assert_eq!(ctrl.tiles.len(), 1);
        let copied = ctrl
            .copy_entry_code(&mut scene, &saved.id, 1_700_000_000, 1000)
            .expect("copy code");
        assert_eq!(copied.len(), 6);

        let _ = std::fs::remove_dir_all(&dir);
    }
}

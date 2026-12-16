//! Hub Authenticator (2FA / TOTP) settings page (`Holm.App/TotpSettingsPage.cs`).

use std::fs;
use std::path::Path;
use std::sync::{Arc, Mutex};

use holm_core::totp::{TotpCode, TotpEntry, TotpParser, TotpStore};
use holm_ui::display_list::Brush;
use holm_ui::theme::HubTheme;
use holm_ui::{
    BorderStyle, CursorKind, DirtyFlags, NodeId, NodeKind, Scene, TextInputState, TextNodeData,
    TextStyle,
};
use taffy::prelude::*;

use crate::host::HostClipboard;
use crate::windows::notch::home::clear_children;
use crate::windows::notch::language::tr;
use crate::windows::qr_snip::QrSnipResult;

pub const MAX_BACKUP_FILE_BYTES: u64 = 4_000_000;
const COPIED_FLASH_MS: i64 = 1_400;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TotpSettingsEvent {
    ScanQrClicked,
    ImportFileClicked,
    AddManualSubmitted,
    CopyEntry(String),
    DeleteEntry(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TotpSettingsAction {
    StartQrSnip,
    PickBackupFile,
}

struct TotpRowNodes {
    entry: TotpEntry,
    last_code: String,
    last_urgent: bool,
    code_node: NodeId,
    next_node: NodeId,
    last_next: String,
    remaining_node: NodeId,
    copy_label: NodeId,
}

pub struct TotpSettingsController {
    pub root: NodeId,
    pub store: Arc<TotpStore>,
    unreadable_banner: NodeId,
    title_input: NodeId,
    secret_input: NodeId,
    feedback_node: NodeId,
    list_node: NodeId,
    rows: Vec<TotpRowNodes>,
    copied_id: Option<(String, i64)>,
    events: Arc<Mutex<Vec<TotpSettingsEvent>>>,
}

impl TotpSettingsController {
    pub fn build(
        scene: &mut Scene,
        parent: NodeId,
        theme: &HubTheme,
        store: Arc<TotpStore>,
        unix_s: i64,
        now_ms: i64,
    ) -> Self {
        let look = &theme.look;
        let font = look.font_key().to_string();
        let ft = theme.field_tokens();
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

        let unreadable_banner = scene.add_node(
            root,
            Style {
                size: Size {
                    width: percent(1.0),
                    height: auto(),
                },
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
                    bottom: length(12.0),
                },
                display: Display::None,
                ..Default::default()
            },
            NodeKind::Container {
                bg: Some(Brush::Solid(theme.red.scale_alpha(0.16))),
                border: Some(BorderStyle {
                    brush: Brush::Solid(theme.red.scale_alpha(0.5)),
                    width: 1.0,
                }),
                radii: [theme.round(10.0) as f32; 4],
                shadow: None,
            },
        );
        scene.add_node(
            unreadable_banner,
            Style::default(),
            NodeKind::Text(Box::new(TextNodeData::new(
                tr("Your saved authenticator codes couldn't be opened on this computer. Adding a new code starts a fresh list and keeps the old file as .unreadable."),
                TextStyle {
                    font_family: font.clone(),
                    font_size: 12.5,
                    color: look.ink,
                    ..TextStyle::default()
                },
            ))),
        );

        // Quick scan & file import card
        let import_card = make_card(scene, root, theme, 12.0);
        let import_btns = scene.add_node(
            import_card,
            Style {
                flex_direction: FlexDirection::Row,
                flex_wrap: FlexWrap::Wrap,
                gap: Size {
                    width: length(8.0),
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
        let ev_scan = Arc::clone(&events);
        let _scan_btn = make_button(
            scene,
            import_btns,
            theme,
            tr("Scan QR on screen"),
            true,
            Arc::new(move || {
                ev_scan
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push(TotpSettingsEvent::ScanQrClicked);
            }),
        );
        let ev_imp = Arc::clone(&events);
        let _import_btn = make_button(
            scene,
            import_btns,
            theme,
            tr("Import file"),
            false,
            Arc::new(move || {
                ev_imp
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push(TotpSettingsEvent::ImportFileClicked);
            }),
        );
        scene.add_node(
            import_card,
            Style {
                margin: taffy::Rect {
                    left: length(0.0),
                    top: length(8.0),
                    right: length(0.0),
                    bottom: length(0.0),
                },
                ..Default::default()
            },
            NodeKind::Text(Box::new(TextNodeData::new(
                tr("Supports Google Authenticator exports, Aegis or 2FAS JSON backups, or text files with otpauth:// links."),
                TextStyle {
                    font_family: font.clone(),
                    font_size: 12.0,
                    color: theme.dim,
                    ..TextStyle::default()
                },
            ))),
        );

        // Manual entry card
        let manual_card = make_card(scene, root, theme, 14.0);
        scene.add_node(
            manual_card,
            Style {
                margin: taffy::Rect {
                    left: length(0.0),
                    top: length(0.0),
                    right: length(0.0),
                    bottom: length(8.0),
                },
                ..Default::default()
            },
            NodeKind::Text(Box::new(TextNodeData::new(
                tr("Add manually"),
                TextStyle {
                    font_family: font.clone(),
                    font_size: 14.0,
                    weight: 600,
                    color: look.ink,
                    ..TextStyle::default()
                },
            ))),
        );

        let title_input = make_text_field(
            scene,
            manual_card,
            theme,
            &ft,
            tr("Label (optional, e.g. GitHub)"),
            None,
        );
        let secret_input = make_text_field(
            scene,
            manual_card,
            theme,
            &ft,
            tr("Setup key, otpauth:// link, or otpauth-migration:// export"),
            Some({
                let ev = Arc::clone(&events);
                Arc::new(move || {
                    ev.lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .push(TotpSettingsEvent::AddManualSubmitted);
                })
            }),
        );

        let add_row = scene.add_node(
            manual_card,
            Style {
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::CENTER,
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
        let ev_add = Arc::clone(&events);
        let _add_btn = make_button(
            scene,
            add_row,
            theme,
            tr("Add code"),
            false,
            Arc::new(move || {
                ev_add
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push(TotpSettingsEvent::AddManualSubmitted);
            }),
        );

        let feedback_node = scene.add_node(
            root,
            Style {
                margin: taffy::Rect {
                    left: length(2.0),
                    top: length(0.0),
                    right: length(2.0),
                    bottom: length(10.0),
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

        // "Your codes" with the green sealed note on the right (C# TotpSettingsPage.cs:100-110).
        let list_header = scene.add_node(
            root,
            Style {
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::CENTER,
                justify_content: JustifyContent::SPACE_BETWEEN,
                margin: taffy::Rect {
                    left: length(2.0),
                    top: length(4.0),
                    right: length(2.0),
                    bottom: length(8.0),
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
            list_header,
            Style::default(),
            NodeKind::Text(Box::new(TextNodeData::new(
                tr("Your codes"),
                TextStyle {
                    font_family: font.clone(),
                    font_size: 14.0,
                    weight: 600,
                    color: look.ink,
                    ..TextStyle::default()
                },
            ))),
        );
        scene.add_node(
            list_header,
            Style::default(),
            NodeKind::Text(Box::new(TextNodeData::new(
                tr("Encrypted on this computer"),
                TextStyle {
                    font_family: font.clone(),
                    font_size: 11.5,
                    color: theme.green,
                    ..TextStyle::default()
                },
            ))),
        );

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

        let mut ctrl = Self {
            root,
            store,
            unreadable_banner,
            title_input,
            secret_input,
            feedback_node,
            list_node,
            rows: Vec::new(),
            copied_id: None,
            events,
        };
        ctrl.refresh_list(scene, theme, unix_s, now_ms);
        ctrl
    }

    pub fn refresh_list(
        &mut self,
        scene: &mut Scene,
        theme: &HubTheme,
        unix_s: i64,
        now_ms: i64,
    ) {
        scene.set_visible(self.unreadable_banner, self.store.unreadable());
        self.rows.clear();
        clear_children(scene, self.list_node);

        let entries = self.store.active();
        let look = &theme.look;
        let font = look.font_key().to_string();

        if entries.is_empty() {
            scene.add_node(
                self.list_node,
                Style {
                    margin: taffy::Rect {
                        left: length(2.0),
                        top: length(4.0),
                        right: length(2.0),
                        bottom: length(4.0),
                    },
                    ..Default::default()
                },
                NodeKind::Text(Box::new(TextNodeData::new(
                    tr("No authenticator codes yet. Scan a QR code on your screen or paste a setup key above."),
                    TextStyle {
                        font_family: font,
                        font_size: 13.0,
                        color: theme.dim,
                        ..TextStyle::default()
                    },
                ))),
            );
            return;
        }

        let card = make_card(scene, self.list_node, theme, 0.0);
        for (i, entry) in entries.iter().enumerate() {
            if i > 0 || look.instrument {
                scene.add_node(
                    card,
                    Style {
                        size: Size {
                            width: percent(1.0),
                            height: length(1.0),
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

            let row = scene.add_node(
                card,
                Style {
                    flex_direction: FlexDirection::Row,
                    align_items: AlignItems::CENTER,
                    padding: taffy::Rect {
                        left: length(4.0),
                        top: length(8.0),
                        right: length(4.0),
                        bottom: length(8.0),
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

            let meta_col = scene.add_node(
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

            scene.add_node(
                meta_col,
                Style::default(),
                NodeKind::Text(Box::new(TextNodeData::new(
                    entry.display_title(),
                    TextStyle {
                        font_family: font.clone(),
                        font_size: 13.5,
                        weight: 600,
                        color: look.ink,
                        ..TextStyle::default()
                    },
                ))),
            );
            if let Some(ref acct) = entry.account
                && !acct.is_empty()
            {
                scene.add_node(
                    meta_col,
                    Style {
                        margin: taffy::Rect {
                            left: length(0.0),
                            top: length(1.0),
                            right: length(0.0),
                            bottom: length(0.0),
                        },
                        ..Default::default()
                    },
                    NodeKind::Text(Box::new(TextNodeData::new(
                        acct.clone(),
                        TextStyle {
                            font_family: font.clone(),
                            font_size: 11.5,
                            color: theme.dim,
                            ..TextStyle::default()
                        },
                    ))),
                );
            }

            let gen_res = TotpCode::generate(entry, Some(unix_s));
            let formatted = TotpCode::format(&gen_res.code);
            let urgent = gen_res.remaining <= 5;
            let next = next_label(&gen_res.next_code);
            let code_col = scene.add_node(
                row,
                Style {
                    flex_direction: FlexDirection::Column,
                    align_items: AlignItems::FLEX_END,
                    margin: taffy::Rect {
                        left: length(12.0),
                        top: length(0.0),
                        right: length(10.0),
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
            let next_node = scene.add_node(
                code_col,
                Style::default(),
                NodeKind::Text(Box::new(TextNodeData::new(
                    next.clone(),
                    TextStyle {
                        font_family: "mono".to_string(),
                        font_size: 10.5,
                        color: theme.faint,
                        ..TextStyle::default()
                    },
                ))),
            );
            let code_node = scene.add_node(
                code_col,
                Style::default(),
                NodeKind::Text(Box::new(TextNodeData::new(
                    formatted.clone(),
                    TextStyle {
                        font_family: font.clone(),
                        font_size: 17.0,
                        weight: 600,
                        color: if urgent { theme.red } else { look.ink },
                        ..TextStyle::default()
                    },
                ))),
            );

            let remaining_node = scene.add_node(
                row,
                Style {
                    size: Size {
                        width: length(32.0),
                        height: auto(),
                    },
                    margin: taffy::Rect {
                        left: length(0.0),
                        top: length(0.0),
                        right: length(8.0),
                        bottom: length(0.0),
                    },
                    flex_shrink: 0.0,
                    ..Default::default()
                },
                NodeKind::Text(Box::new(TextNodeData::new(
                    format!("{}s", gen_res.remaining),
                    TextStyle {
                        font_family: font.clone(),
                        font_size: 12.0,
                        color: if urgent { theme.red } else { theme.dim },
                        ..TextStyle::default()
                    },
                ))),
            );

            let is_copied = self
                .copied_id
                .as_ref()
                .is_some_and(|(id, until)| id == &entry.id && now_ms < *until);
            let ev_copy = Arc::clone(&self.events);
            let id_copy = entry.id.clone();
            let (_, copy_label) = make_button_with_label(
                scene,
                row,
                theme,
                if is_copied { tr("Copied") } else { tr("Copy") },
                false,
                Arc::new(move || {
                    ev_copy
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .push(TotpSettingsEvent::CopyEntry(id_copy.clone()));
                }),
            );

            let del_spacer = scene.add_node(
                row,
                Style {
                    size: Size {
                        width: length(6.0),
                        height: length(1.0),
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
            let _ = del_spacer;
            let ev_del = Arc::clone(&self.events);
            let id_del = entry.id.clone();
            let _del_btn = make_button(
                scene,
                row,
                theme,
                tr("Delete"),
                false,
                Arc::new(move || {
                    ev_del
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .push(TotpSettingsEvent::DeleteEntry(id_del.clone()));
                }),
            );

            self.rows.push(TotpRowNodes {
                entry: entry.clone(),
                last_code: formatted,
                last_urgent: urgent,
                code_node,
                next_node,
                last_next: next,
                remaining_node,
                copy_label,
            });
        }
    }

    pub fn tick_codes(&mut self, scene: &mut Scene, theme: &HubTheme, unix_s: i64, now_ms: i64) {
        if let Some((_, until)) = self.copied_id
            && now_ms >= until
        {
            self.copied_id = None;
        }
        let copied_target = self.copied_id.as_ref().map(|(id, _)| id.as_str());
        for row in &mut self.rows {
            let gen_res = TotpCode::generate(&row.entry, Some(unix_s));
            let formatted = TotpCode::format(&gen_res.code);
            let urgent = gen_res.remaining <= 5;
            if formatted != row.last_code {
                scene.set_text(row.code_node, formatted.clone());
                row.last_code = formatted;
            }
            let next = next_label(&gen_res.next_code);
            if next != row.last_next {
                scene.set_text(row.next_node, next.clone());
                row.last_next = next;
            }
            if urgent != row.last_urgent {
                if let Some(n) = scene.nodes.get_mut(row.code_node)
                    && let NodeKind::Text(ref mut t) = n.kind
                {
                    t.style.color = if urgent { theme.red } else { theme.look.ink };
                    scene.mark_dirty(row.code_node, DirtyFlags::PAINT);
                }
                if let Some(n) = scene.nodes.get_mut(row.remaining_node)
                    && let NodeKind::Text(ref mut t) = n.kind
                {
                    t.style.color = if urgent { theme.red } else { theme.dim };
                    scene.mark_dirty(row.remaining_node, DirtyFlags::PAINT);
                }
                row.last_urgent = urgent;
            }
            scene.set_text(row.remaining_node, format!("{}s", gen_res.remaining));
            let wanted = if copied_target == Some(row.entry.id.as_str()) {
                tr("Copied")
            } else {
                tr("Copy")
            };
            scene.set_text(row.copy_label, wanted);
        }
    }

    pub fn add_manual(
        &mut self,
        scene: &mut Scene,
        theme: &HubTheme,
        unix_s: i64,
        now_ms: i64,
    ) -> bool {
        let title_raw = read_input_text(scene, self.title_input);
        let secret_raw = read_input_text(scene, self.secret_input);
        let parsed = TotpParser::parse_any(
            Some(secret_raw.as_str()),
            Some(title_raw.trim()).filter(|s| !s.is_empty()),
        );
        if parsed.is_empty() {
            self.set_feedback(
                scene,
                theme,
                tr("Couldn't read that secret key or link. Paste a Base32 setup key or otpauth:// link."),
                true,
            );
            return false;
        }
        let added = self.add_parsed_entries(scene, theme, parsed, unix_s, now_ms);
        if added {
            clear_input_text(scene, self.title_input);
            clear_input_text(scene, self.secret_input);
        }
        added
    }

    pub fn import_from_path(
        &mut self,
        scene: &mut Scene,
        theme: &HubTheme,
        path: &Path,
        unix_s: i64,
        now_ms: i64,
    ) -> Result<usize, String> {
        let meta = fs::metadata(path).map_err(|e| crate::l10n::L10n::format_str("Couldn't read file: {0}", &[&e.to_string()]))?;
        if meta.len() > MAX_BACKUP_FILE_BYTES {
            let msg = tr("That backup file is too large (max 4 MB).").to_string();
            self.set_feedback(scene, theme, &msg, true);
            return Err(msg);
        }
        let raw = fs::read_to_string(path).map_err(|e| crate::l10n::L10n::format_str("Couldn't read file: {0}", &[&e.to_string()]))?;
        let cleaned = raw.trim_start_matches('\u{FEFF}');
        let parsed = TotpParser::parse_any(Some(cleaned), None);
        if parsed.is_empty() {
            let msg = tr("No authenticator codes found in that file.").to_string();
            self.set_feedback(scene, theme, &msg, true);
            return Err(msg);
        }
        let count_added = self.insert_entries_feedback(scene, theme, parsed, unix_s, now_ms);
        Ok(count_added)
    }

    pub fn apply_qr_snip_result(
        &mut self,
        scene: &mut Scene,
        theme: &HubTheme,
        res: QrSnipResult,
        unix_s: i64,
        now_ms: i64,
    ) -> bool {
        match res {
            QrSnipResult::Cancelled => false,
            QrSnipResult::NoQrFound => {
                self.set_feedback(
                    scene,
                    theme,
                    tr("No QR code found in the selected area."),
                    true,
                );
                false
            }
            QrSnipResult::InvalidQr { .. } => {
                self.set_feedback(
                    scene,
                    theme,
                    tr("That QR code is not a 2FA authenticator link."),
                    true,
                );
                false
            }
            QrSnipResult::Decoded { entries, .. } => {
                self.add_parsed_entries(scene, theme, entries, unix_s, now_ms)
            }
        }
    }

    fn add_parsed_entries(
        &mut self,
        scene: &mut Scene,
        theme: &HubTheme,
        parsed: Vec<TotpEntry>,
        unix_s: i64,
        now_ms: i64,
    ) -> bool {
        self.insert_entries_feedback(scene, theme, parsed, unix_s, now_ms) > 0
    }

    fn insert_entries_feedback(
        &mut self,
        scene: &mut Scene,
        theme: &HubTheme,
        parsed: Vec<TotpEntry>,
        unix_s: i64,
        now_ms: i64,
    ) -> usize {
        let count_changed = if parsed.len() == 1 {
            let existed = self.store.has_secret(&parsed[0].secret);
            match self.store.add(&parsed[0]) {
                Some(saved) => {
                    let msg = if existed {
                        format!("Updated \"{}\".", saved.display_title())
                    } else {
                        crate::l10n::L10n::format_str("Added {0}.", &[&saved.display_title()])
                    };
                    self.set_feedback(scene, theme, &msg, false);
                    1
                }
                None => {
                    let err_msg = match self.store.last_error().as_deref() {
                        Some("full") => tr("Limit of 500 authenticator entries reached."),
                        _ => tr("Couldn't encrypt and save the authenticator entries."),
                    };
                    self.set_feedback(scene, theme, err_msg, true);
                    0
                }
            }
        } else {
            let added = self.store.add_many(&parsed);
            if added.is_empty() {
                let err_msg = match self.store.last_error().as_deref() {
                    Some("full") => tr("Limit of 500 authenticator entries reached."),
                    Some(_) => tr("Couldn't encrypt and save the authenticator entries."),
                    None => tr("All codes in that export are already in Holm."),
                };
                self.set_feedback(
                    scene,
                    theme,
                    err_msg,
                    self.store.last_error().is_some(),
                );
                0
            } else {
                let msg = crate::l10n::L10n::format_str("Imported {0} authenticator codes.", &[&added.len().to_string()]);
                self.set_feedback(scene, theme, &msg, false);
                added.len()
            }
        };
        self.refresh_list(scene, theme, unix_s, now_ms);
        count_changed
    }

    pub fn set_feedback(&self, scene: &mut Scene, theme: &HubTheme, msg: &str, is_error: bool) {
        if let Some(n) = scene.nodes.get_mut(self.feedback_node)
            && let NodeKind::Text(ref mut t) = n.kind
        {
            t.style.color = if is_error { theme.red } else { theme.green };
        }
        scene.set_text(self.feedback_node, msg);
        scene.set_visible(self.feedback_node, !msg.is_empty());
    }

    pub fn drain_and_apply(
        &mut self,
        scene: &mut Scene,
        theme: &HubTheme,
        clipboard: Option<&dyn HostClipboard>,
        unix_s: i64,
        now_ms: i64,
    ) -> (bool, Vec<TotpSettingsAction>) {
        let evs: Vec<TotpSettingsEvent> = {
            let mut g = self.events.lock().unwrap_or_else(|e| e.into_inner());
            std::mem::take(&mut *g)
        };
        let mut store_changed = false;
        let mut actions = Vec::new();
        for ev in evs {
            match ev {
                TotpSettingsEvent::ScanQrClicked => actions.push(TotpSettingsAction::StartQrSnip),
                TotpSettingsEvent::ImportFileClicked => {
                    actions.push(TotpSettingsAction::PickBackupFile)
                }
                TotpSettingsEvent::AddManualSubmitted => {
                    if self.add_manual(scene, theme, unix_s, now_ms) {
                        store_changed = true;
                    }
                }
                TotpSettingsEvent::CopyEntry(id) => {
                    if let Some(entry) = self.store.active().into_iter().find(|e| e.id == id) {
                        let code = TotpCode::generate(&entry, Some(unix_s)).code;
                        if clipboard.is_some_and(|c| c.set_text(&code)) {
                            self.copied_id = Some((id, now_ms + COPIED_FLASH_MS));
                            self.tick_codes(scene, theme, unix_s, now_ms);
                        }
                    }
                }
                TotpSettingsEvent::DeleteEntry(id) => {
                    if self.store.delete(&id) {
                        self.set_feedback(scene, theme, tr("Removed entry."), false);
                        self.refresh_list(scene, theme, unix_s, now_ms);
                        store_changed = true;
                    }
                }
            }
        }
        (store_changed, actions)
    }
}

/// "Next 123 456": the code after this one (C# `UpdateCodes`).
fn next_label(next_code: &str) -> String {
    crate::l10n::L10n::format_str("Next {0}", &[&TotpCode::format(next_code)])
}

fn read_input_text(scene: &Scene, id: NodeId) -> String {
    scene
        .nodes
        .get(id)
        .and_then(|n| match &n.kind {
            NodeKind::TextInput(inp) => Some(inp.text.clone()),
            _ => None,
        })
        .unwrap_or_default()
}

fn clear_input_text(scene: &mut Scene, id: NodeId) {
    if let Some(n) = scene.nodes.get_mut(id)
        && let NodeKind::TextInput(ref mut inp) = n.kind
    {
        inp.text.clear();
        inp.caret_index = 0;
        inp.selection_anchor = None;
        inp.cached_layout = None;
        scene.mark_dirty(id, DirtyFlags::LAYOUT | DirtyFlags::PAINT);
    }
}

fn make_card(scene: &mut Scene, parent: NodeId, theme: &HubTheme, bottom_margin: f32) -> NodeId {
    let look = &theme.look;
    scene.add_node(
        parent,
        Style {
            flex_direction: FlexDirection::Column,
            size: Size {
                width: percent(1.0),
                height: auto(),
            },
            padding: taffy::Rect {
                left: length(16.0),
                top: length(14.0),
                right: length(16.0),
                bottom: length(14.0),
            },
            margin: taffy::Rect {
                left: length(0.0),
                top: length(0.0),
                right: length(0.0),
                bottom: length(bottom_margin),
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
    )
}

fn make_text_field(
    scene: &mut Scene,
    parent: NodeId,
    theme: &HubTheme,
    ft: &holm_ui::theme::FieldTokens,
    placeholder: &str,
    on_submit: Option<Arc<dyn Fn() + Send + Sync>>,
) -> NodeId {
    let wrapper = scene.add_node(
        parent,
        Style {
            size: Size {
                width: percent(1.0),
                height: length(34.0),
            },
            padding: taffy::Rect {
                left: length(ft.pad[0]),
                top: length(ft.pad[1]),
                right: length(ft.pad[0]),
                bottom: length(ft.pad[1]),
            },
            margin: taffy::Rect {
                left: length(0.0),
                top: length(0.0),
                right: length(0.0),
                bottom: length(8.0),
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
    let inp = scene.add_node(
        wrapper,
        Style {
            size: Size {
                width: percent(1.0),
                height: auto(),
            },
            ..Default::default()
        },
        NodeKind::TextInput(TextInputState {
            placeholder: placeholder.to_string(),
            multiline: false,
            submit_on_enter: true,
            style: TextStyle {
                font_family: theme.look.font_key().to_string(),
                font_size: ft.font_size,
                color: ft.fg,
                ..TextStyle::default()
            },
            caret_color: Some(theme.accent),
            selection_color: Some(ft.selection),
            ..Default::default()
        }),
    );
    if let Some(sub) = on_submit
        && let Some(n) = scene.nodes.get_mut(inp)
    {
        n.handlers.on_submit = Some(Arc::new(move |_, _| {
            sub();
        }));
    }
    inp
}

fn make_button(
    scene: &mut Scene,
    parent: NodeId,
    theme: &HubTheme,
    label: &str,
    primary: bool,
    on_click: Arc<dyn Fn() + Send + Sync>,
) -> NodeId {
    make_button_with_label(scene, parent, theme, label, primary, on_click).0
}

fn make_button_with_label(
    scene: &mut Scene,
    parent: NodeId,
    theme: &HubTheme,
    label: &str,
    primary: bool,
    on_click: Arc<dyn Fn() + Send + Sync>,
) -> (NodeId, NodeId) {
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
    (btn, lbl)
}

#[cfg(test)]
mod tests {
    use super::*;
    use holm_core::settings::AppSettings;
    use holm_platform::{ClipPrivacy, UnixIdentityPlatform};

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

    fn temp_dir(name: &str) -> std::path::PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!("{name}-{}-{nanos}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn totp_settings_page_imports_bom_rejects_oversized_copies_and_deletes() {
        let dir = temp_dir("holm-totp-settings");
        let store = crate::windows::notch::totp::open_totp_store(
            &dir,
            Arc::new(UnixIdentityPlatform::new(&dir)),
        );

        let mut scene = Scene::new();
        let theme = HubTheme::from_settings(&AppSettings::default());
        let root = scene.root;
        let mut page =
            TotpSettingsController::build(&mut scene, root, &theme, Arc::clone(&store), 1_700_000_000, 100);

        // QR snip decoded entry adds cleanly
        let ok = page.apply_qr_snip_result(
            &mut scene,
            &theme,
            QrSnipResult::Decoded {
                payload: "otpauth://totp/GitHub:alice?secret=JBSWY3DPEHPK3PXP&issuer=GitHub".into(),
                entries: vec![TotpEntry {
                    title: "GitHub".into(),
                    account: Some("alice".into()),
                    secret: "JBSWY3DPEHPK3PXP".into(),
                    ..Default::default()
                }],
            },
            1_700_000_000,
            100,
        );
        assert!(ok);
        assert_eq!(store.active().len(), 1);
        assert_eq!(page.rows.len(), 1);

        // Import UTF-8 BOM file
        let backup_path = dir.join("backup.txt");
        fs::write(
            &backup_path,
            "\u{FEFF}otpauth://totp/GitLab:bob?secret=KRSXG5CTMVRXEZLU&issuer=GitLab\n",
        )
        .unwrap();
        let imported = page
            .import_from_path(&mut scene, &theme, &backup_path, 1_700_000_000, 100)
            .unwrap();
        assert_eq!(imported, 1);
        assert_eq!(store.active().len(), 2);

        // Reject oversized backup > 4MB
        let big_path = dir.join("big.json");
        let f = fs::File::create(&big_path).unwrap();
        f.set_len(MAX_BACKUP_FILE_BYTES + 1).unwrap();
        assert!(
            page.import_from_path(&mut scene, &theme, &big_path, 1_700_000_000, 100)
                .is_err()
        );

        // Copy & delete
        let id = store.active()[0].id.clone();
        let clip = TestClipboard(Mutex::new(None));
        page.events
            .lock()
            .unwrap()
            .push(TotpSettingsEvent::CopyEntry(id.clone()));
        let (_, _) = page.drain_and_apply(&mut scene, &theme, Some(&clip), 1_700_000_000, 200);
        assert_eq!(clip.read_text().unwrap().len(), 6);

        page.events
            .lock()
            .unwrap()
            .push(TotpSettingsEvent::DeleteEntry(id));
        let (changed, _) = page.drain_and_apply(&mut scene, &theme, Some(&clip), 1_700_000_000, 300);
        assert!(changed);
        assert_eq!(store.active().len(), 1);

        let _ = fs::remove_dir_all(&dir);
    }
}

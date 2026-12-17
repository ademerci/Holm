//! Hub shells for `ProfilePage` (`ProfileEditor` + `AccountHooks::build_account_page`),
//! `ActivityPage`, `ChatPage`, `AchievementsPage`, `AddFriendPage` (routed through
//! `SharingHooks::build_hub_social_page`), and real `NetworkPage` (`SpeedTest` + `NetworkInfo`).

use std::collections::HashMap;
use std::io::Cursor;
use std::net::{IpAddr, Ipv4Addr};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use holm_core::settings::AppSettings;
use holm_core::sharing::{FriendProfile, LanInterfaceType, SharingSystem};
use holm_core::system::network_info::{NetworkDetails, NetworkInfo};
use holm_core::system::outage::Outage;
use holm_core::system::speed_test::{NetworkLink, SpeedPhase, SpeedProgress, SpeedTest};
use holm_core::system::vpn_names::{NetAdapter, NetworkInterfaceType, VpnNames};
use holm_core::tools::achievements::AchievementBook;
use holm_gif::{DecodeOptions, GifDecoder, PixelFormat};
use holm_platform::{ConnectivityPlatform, PlatformServices, Subscription, UiDispatcher};
use holm_ui::display_list::{Brush, Color32, Rect};
use holm_ui::text::TextStyle;
use holm_ui::{
    BorderStyle, CursorKind, DirtyFlags, HubTheme, ImageNodeData, Look, NodeId, NodeKind, Scene,
    TextureFilter, TextureId, TextureStore, TextInputState, TextNodeData,
};
use image::ImageReader;
use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;
use jiff::Timestamp;
use taffy::prelude::*;

use crate::host::HostClipboard;
use crate::social::system::PlatformSharingSystem;
use crate::state::{AccountHooks, SharingHooks};
use crate::windows::notch::home::clear_children;
use crate::windows::settings::start_page::{add_caption, make_action_button};

pub const AVATAR_COLORS: &[u32] = &[
    0xFFFF_7A59,
    0xFF34_C759,
    0xFF5E_5CE6,
    0xFFFF_2D55,
    0xFF32_ADE6,
    0xFFFF_9F0A,
];

const PROFILE_PICTURE_SIZE: u32 = 64;
const PROFILE_PICTURE_READ_CAP: usize = 16 * 1024 * 1024;
const PROFILE_PICTURE_ERROR: &str = "Holm can't read this picture. Try a JPEG or PNG.";
static NEXT_PROFILE_TEX_ID: AtomicU64 = AtomicU64::new(950_000);

pub(crate) fn alloc_profile_texture_id() -> TextureId {
    TextureId(NEXT_PROFILE_TEX_ID.fetch_add(1, Ordering::Relaxed))
}

/// Deterministic fallback avatar color matching C# `NotchWindow.AvatarColor` (UTF-16 `* 31` hash).
pub fn avatar_color(name: &str) -> u32 {
    let mut hash: i32 = 0;
    for unit in name.encode_utf16() {
        hash = hash.wrapping_mul(31).wrapping_add(i32::from(unit));
    }
    let idx = ((hash & 0x7FFF_FFFF) as usize) % AVATAR_COLORS.len();
    AVATAR_COLORS[idx]
}

pub fn avatar_color_hex(name: &str) -> String {
    format!("#{:06X}", avatar_color(name) & 0x00FF_FFFF)
}

/// Decodes PNG/JPEG/WebP or static GIF frame 0, center-crops to a square, resizes to `64x64`,
/// and JPEG-encodes within [`FriendProfile::MAX_PICTURE_BYTES`] (`1500` bytes).
pub fn encode_profile_picture(raw: &[u8]) -> Result<Vec<u8>, String> {
    if raw.is_empty() || raw.len() > PROFILE_PICTURE_READ_CAP {
        return Err(PROFILE_PICTURE_ERROR.to_string());
    }

    let img = if let Ok(reader) = ImageReader::new(Cursor::new(raw)).with_guessed_format()
        && let Ok(decoded) = reader.decode()
    {
        decoded
    } else if GifDecoder::is_gif(raw) {
        let anim = GifDecoder::decode_with_options(
            raw,
            DecodeOptions {
                max_side: 1024,
                max_frames: 1,
                format: PixelFormat::Rgba8Premul,
                cancel: None,
            },
        )
        .ok_or_else(|| PROFILE_PICTURE_ERROR.to_string())?;
        let frame = anim
            .frames
            .into_iter()
            .next()
            .ok_or_else(|| PROFILE_PICTURE_ERROR.to_string())?;
        let mut rgba = frame.pixels;
        // Un-premultiply over dark neutral backdrop for clean JPEG RGB output.
        for px in rgba.as_chunks_mut::<4>().0 {
            let a = px[3];
            if a == 0 {
                px[0] = 0x26;
                px[1] = 0x26;
                px[2] = 0x28;
                px[3] = 255;
            } else if a < 255 {
                let af = f32::from(a) / 255.0;
                px[0] = (f32::from(px[0]) + (1.0 - af) * 38.0).clamp(0.0, 255.0) as u8;
                px[1] = (f32::from(px[1]) + (1.0 - af) * 38.0).clamp(0.0, 255.0) as u8;
                px[2] = (f32::from(px[2]) + (1.0 - af) * 40.0).clamp(0.0, 255.0) as u8;
                px[3] = 255;
            }
        }
        let buf = image::RgbaImage::from_raw(frame.width, frame.height, rgba)
            .ok_or_else(|| PROFILE_PICTURE_ERROR.to_string())?;
        image::DynamicImage::ImageRgba8(buf)
    } else {
        return Err(PROFILE_PICTURE_ERROR.to_string());
    };

    let (w, h) = (img.width(), img.height());
    let side = w.min(h);
    if side == 0 {
        return Err(PROFILE_PICTURE_ERROR.to_string());
    }
    let cropped = img.crop_imm((w - side) / 2, (h - side) / 2, side, side);

    for &(target_side, qualities) in &[
        (PROFILE_PICTURE_SIZE, &[85u8, 75, 65, 55, 45, 35, 25, 15][..]),
        (48, &[65u8, 45, 25, 15][..]),
        (32, &[55u8, 35, 20, 10][..]),
    ] {
        let resized = cropped
            .resize_exact(target_side, target_side, FilterType::Lanczos3)
            .to_rgb8();
        for &q in qualities {
            let mut out = Vec::new();
            let mut enc = JpegEncoder::new_with_quality(&mut out, q);
            if enc.encode_image(&resized).is_ok() && FriendProfile::is_picture(Some(&out)) {
                return Ok(out);
            }
        }
    }

    Err(PROFILE_PICTURE_ERROR.to_string())
}

/// Decodes a base64 profile picture (JPEG/PNG) into straight RGBA8888 pixels for [`TextureStore`].
pub fn decode_profile_picture_rgba(b64: &str) -> Option<(u32, u32, Vec<u8>)> {
    let raw = STANDARD.decode(b64).ok()?;
    if !FriendProfile::is_picture(Some(&raw)) {
        return None;
    }
    let img = ImageReader::new(Cursor::new(&raw))
        .with_guessed_format()
        .ok()?
        .decode()
        .ok()?;
    let rgba = img.to_rgba8();
    Some((rgba.width(), rgba.height(), rgba.into_raw()))
}

#[derive(Debug, Clone)]
pub enum ProfileEvent {
    NameChanged(String),
    StatusChanged(String),
    PickColor(String),
    ChoosePicture,
    RemovePicture,
    Submit,
}

/// The profile editor's unapplied edits, kept while another hub page is shown: C# keeps one
/// editor for the hub's lifetime, so switching pages never loses them.
#[derive(Debug, Clone, PartialEq)]
pub struct ProfileDraft {
    name: String,
    status: String,
    color: Option<String>,
    picture: Option<String>,
    orig_name: String,
    orig_status: String,
    orig_color: Option<String>,
    orig_picture: Option<String>,
}

impl ProfileDraft {
    /// Writes only the fields the person changed, as `ProfilePageController::apply_to`.
    pub fn apply_to(&self, settings: &mut AppSettings) {
        let clean = |t: &str, max| FriendProfile::clean_text(Some(t), max);
        if clean(&self.name, FriendProfile::MAX_NAME) != clean(&self.orig_name, FriendProfile::MAX_NAME) {
            settings.profile_name = clean(&self.name, FriendProfile::MAX_NAME);
        }
        if clean(&self.status, FriendProfile::MAX_STATUS)
            != clean(&self.orig_status, FriendProfile::MAX_STATUS)
        {
            settings.profile_status = clean(&self.status, FriendProfile::MAX_STATUS);
        }
        let dc = FriendProfile::clean_color(self.color.as_deref());
        if dc != FriendProfile::clean_color(self.orig_color.as_deref()) {
            settings.profile_color = dc;
        }
        if self.picture != self.orig_picture {
            settings.profile_picture = self.picture.clone();
        }
    }
}

fn set_input_text(scene: &mut Scene, node: NodeId, text: &str) {
    if let Some(n) = scene.nodes.get_mut(node)
        && let NodeKind::TextInput(ref mut ti) = n.kind
        && ti.text != text
    {
        ti.text = text.to_string();
        ti.selection_anchor = None;
        ti.clamp_indices();
        ti.cached_layout = None;
        scene.mark_dirty(node, DirtyFlags::LAYOUT | DirtyFlags::PAINT);
    }
}

pub struct ProfilePageController {
    pub root: NodeId,
    pub draft_name: String,
    pub draft_status: String,
    pub draft_color: Option<String>,
    pub draft_picture: Option<String>,
    pub orig_name: String,
    pub orig_status: String,
    pub orig_color: Option<String>,
    pub orig_picture: Option<String>,
    avatar_node: NodeId,
    avatar_image_node: NodeId,
    avatar_text: NodeId,
    name_input: NodeId,
    status_input: NodeId,
    swatches_node: NodeId,
    remove_pic_btn: NodeId,
    problem_node: NodeId,
    problem_text: Option<String>,
    choose_picture_requested: bool,
    avatar_tex_id: Option<TextureId>,
    uploaded_picture_b64: Option<String>,
    events: Arc<Mutex<Vec<ProfileEvent>>>,
}

impl ProfilePageController {
    pub fn build(
        scene: &mut Scene,
        parent: NodeId,
        theme: &HubTheme,
        settings: &AppSettings,
        account: &mut dyn AccountHooks,
    ) -> Self {
        let events = Arc::new(Mutex::new(Vec::new()));
        let look = &theme.look;
        let orig_name = settings.profile_name.clone().unwrap_or_default();
        let orig_status = settings.profile_status.clone().unwrap_or_default();
        let orig_color = FriendProfile::clean_color(settings.profile_color.as_deref());
        let orig_picture = settings.profile_picture.clone().filter(|b64| {
            STANDARD
                .decode(b64)
                .ok()
                .is_some_and(|raw| FriendProfile::is_picture(Some(&raw)))
        });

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
                    height: length(14.0),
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
                gap: Size {
                    width: length(0.0),
                    height: length(10.0),
                },
                ..Default::default()
            },
            NodeKind::Container {
                bg: Some(theme.card.clone()),
                border: None,
                radii: [theme.round(10.0) as f32; 4],
                shadow: None,
            },
        );

        let top_row = scene.add_node(
            card,
            Style {
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::FLEX_START,
                gap: Size {
                    width: length(16.0),
                    height: length(0.0),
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

        let eff_name = FriendProfile::clean_text(Some(&orig_name), FriendProfile::MAX_NAME)
            .unwrap_or_else(|| "You".to_string());
        let fill_color = orig_color
            .as_deref()
            .and_then(holm_core::design::Designs::try_color)
            .unwrap_or_else(|| avatar_color(&eff_name));
        let initials = initials_of(&eff_name);
        let avatar_node = scene.add_node(
            top_row,
            Style {
                size: Size {
                    width: length(64.0),
                    height: length(64.0),
                },
                margin: taffy::Rect {
                    left: length(0.0),
                    top: length(4.0),
                    right: length(0.0),
                    bottom: length(0.0),
                },
                justify_content: JustifyContent::CENTER,
                align_items: AlignItems::CENTER,
                flex_shrink: 0.0,
                ..Default::default()
            },
            NodeKind::Container {
                bg: Some(Brush::Solid(Color32(fill_color))),
                border: None,
                radii: [32.0; 4],
                shadow: None,
            },
        );
        scene.set_tooltip(avatar_node, Some("Choose a picture"));
        if let Some(n) = scene.nodes.get_mut(avatar_node) {
            n.clip_to_bounds = true;
            n.cursor = CursorKind::Pointer;
            let ev_av = Arc::clone(&events);
            n.handlers.on_click = Some(Arc::new(move |_, ev| {
                ev.handled = true;
                ev_av
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push(ProfileEvent::ChoosePicture);
            }));
        }

        let placeholder_tex = alloc_profile_texture_id();
        let avatar_image_node = scene.add_node(
            avatar_node,
            Style {
                position: Position::Absolute,
                inset: taffy::Rect {
                    left: length(0.0),
                    top: length(0.0),
                    right: length(0.0),
                    bottom: length(0.0),
                },
                size: Size {
                    width: length(64.0),
                    height: length(64.0),
                },
                ..Default::default()
            },
            NodeKind::Image(ImageNodeData {
                texture: placeholder_tex,
                intrinsic_size: [64.0, 64.0],
                uv: Rect::new(0.0, 0.0, 1.0, 1.0),
                tint: Color32::WHITE,
                filter: TextureFilter::Linear,
                radii: [32.0; 4],
            }),
        );
        scene.set_visible(avatar_image_node, orig_picture.is_some());
        if let Some(n) = scene.nodes.get_mut(avatar_image_node) {
            n.handlers.transparent_to_hit = true;
        }

        let avatar_text = scene.add_node(
            avatar_node,
            Style::default(),
            NodeKind::Text(Box::new(TextNodeData::new(
                initials,
                TextStyle {
                    font_family: look.font_key().to_string(),
                    font_size: 22.0,
                    weight: 600,
                    color: Look::ink_on_color(Color32(fill_color)),
                    ..TextStyle::default()
                },
            ))),
        );
        scene.set_visible(avatar_text, orig_picture.is_none());
        if let Some(n) = scene.nodes.get_mut(avatar_text) {
            n.handlers.transparent_to_hit = true;
        }

        let right_col = scene.add_node(
            top_row,
            Style {
                flex_direction: FlexDirection::Column,
                flex_grow: 1.0,
                flex_shrink: 1.0,
                min_size: Size {
                    width: length(0.0),
                    height: auto(),
                },
                gap: Size {
                    width: length(0.0),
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

        let fields = scene.add_node(
            right_col,
            Style {
                flex_direction: FlexDirection::Row,
                size: Size {
                    width: percent(1.0),
                    height: auto(),
                },
                gap: Size {
                    width: length(12.0),
                    height: length(0.0),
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

        let ft = theme.field_tokens();
        let add_labeled_field = |sc: &mut Scene,
                                 label: &str,
                                 initial: &str,
                                 hint: &str,
                                 max_len: usize,
                                 on_change: Arc<dyn Fn(&str) + Send + Sync>,
                                 on_submit: Arc<dyn Fn() + Send + Sync>| {
            let col = sc.add_node(
                fields,
                Style {
                    flex_direction: FlexDirection::Column,
                    flex_grow: 1.0,
                    flex_shrink: 1.0,
                    min_size: Size {
                        width: length(0.0),
                        height: auto(),
                    },
                    gap: Size {
                        width: length(0.0),
                        height: length(4.0),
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
            sc.add_node(
                col,
                Style::default(),
                NodeKind::Text(Box::new(TextNodeData::new(
                    label,
                    TextStyle {
                        font_family: look.font_key().to_string(),
                        font_size: 11.0,
                        color: theme.dim,
                        ..TextStyle::default()
                    },
                ))),
            );
            let box_n = sc.add_node(
                col,
                Style {
                    size: Size {
                        width: percent(1.0),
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
            let inp = sc.add_node(
                box_n,
                Style {
                    size: Size {
                        width: percent(1.0),
                        height: percent(1.0),
                    },
                    ..Default::default()
                },
                NodeKind::TextInput(TextInputState {
                    text: initial.to_string(),
                    placeholder: hint.to_string(),
                    multiline: false,
                    submit_on_enter: true,
                    max_length: Some(max_len),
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
            if let Some(n) = sc.nodes.get_mut(inp) {
                n.handlers.on_change = Some(Arc::new(move |_, txt| on_change(txt)));
                n.handlers.on_submit = Some(Arc::new(move |_, _| on_submit()));
            }
            inp
        };

        let ev_n = Arc::clone(&events);
        let ev_ns = Arc::clone(&events);
        let name_input = add_labeled_field(
            scene,
            "Name",
            &orig_name,
            "Your name",
            FriendProfile::MAX_NAME,
            Arc::new(move |t| {
                ev_n.lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push(ProfileEvent::NameChanged(t.to_string()));
            }),
            Arc::new(move || {
                ev_ns
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push(ProfileEvent::Submit);
            }),
        );
        let ev_s = Arc::clone(&events);
        let ev_ss = Arc::clone(&events);
        let status_input = add_labeled_field(
            scene,
            "Status",
            &orig_status,
            "e.g. 🎧 in focus, back at 3",
            FriendProfile::MAX_STATUS * 2,
            Arc::new(move |t| {
                ev_s.lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push(ProfileEvent::StatusChanged(t.to_string()));
            }),
            Arc::new(move || {
                ev_ss
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push(ProfileEvent::Submit);
            }),
        );

        let swatch_row = scene.add_node(
            right_col,
            Style {
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::CENTER,
                justify_content: JustifyContent::SPACE_BETWEEN,
                gap: Size {
                    width: length(8.0),
                    height: length(0.0),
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
        let swatches_node = scene.add_node(
            swatch_row,
            Style {
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::CENTER,
                gap: Size {
                    width: length(8.0),
                    height: length(0.0),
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
        let pic_btns = scene.add_node(
            swatch_row,
            Style {
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::CENTER,
                gap: Size {
                    width: length(8.0),
                    height: length(0.0),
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
        let ev_choose = Arc::clone(&events);
        make_action_button(
            scene,
            pic_btns,
            theme,
            "Choose picture…",
            false,
            taffy::Rect::zero(),
            Arc::new(move || {
                ev_choose
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push(ProfileEvent::ChoosePicture);
            }),
        );
        let ev_rm = Arc::clone(&events);
        let remove_pic_btn = make_action_button(
            scene,
            pic_btns,
            theme,
            "Remove picture",
            false,
            taffy::Rect::zero(),
            Arc::new(move || {
                ev_rm
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push(ProfileEvent::RemovePicture);
            }),
        );
        scene.set_visible(remove_pic_btn, orig_picture.is_some());

        let problem_node = scene.add_node(
            right_col,
            Style::default(),
            NodeKind::Text(Box::new(TextNodeData::new(
                "",
                TextStyle {
                    font_family: look.font_key().to_string(),
                    font_size: 11.0,
                    color: theme.red,
                    ..TextStyle::default()
                },
            ))),
        );
        scene.set_visible(problem_node, false);

        scene.add_node(
            card,
            Style::default(),
            NodeKind::Text(Box::new(TextNodeData::new(
                "Your friends see your picture, name and status next to Beam. Only they get it, sealed like every friend note.",
                TextStyle {
                    font_family: look.font_key().to_string(),
                    font_size: 11.0,
                    color: theme.dim,
                    ..TextStyle::default()
                },
            ))),
        );

        // Account section below profile (M5b hook + clean fallback shell)
        let account_host = scene.add_node(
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
        account.build_account_page(scene, account_host);
        let hook_populated = scene
            .nodes
            .get(account_host)
            .is_some_and(|n| !n.children.is_empty());
        if !hook_populated {
            build_account_fallback_shell(scene, account_host, theme, settings, account.account_email());
        }

        let ctrl = Self {
            root,
            draft_name: orig_name.clone(),
            draft_status: orig_status.clone(),
            draft_color: orig_color.clone(),
            draft_picture: orig_picture.clone(),
            orig_name,
            orig_status,
            orig_color,
            orig_picture,
            avatar_node,
            avatar_image_node,
            avatar_text,
            name_input,
            status_input,
            swatches_node,
            remove_pic_btn,
            problem_node,
            problem_text: None,
            choose_picture_requested: false,
            avatar_tex_id: None,
            uploaded_picture_b64: None,
            events,
        };
        ctrl.fill_swatches(scene, theme);
        ctrl
    }

    pub fn effective_avatar_color(&self) -> u32 {
        let name = FriendProfile::clean_text(Some(&self.draft_name), FriendProfile::MAX_NAME)
            .unwrap_or_else(|| "You".to_string());
        self.draft_color
            .as_deref()
            .and_then(holm_core::design::Designs::try_color)
            .unwrap_or_else(|| avatar_color(&name))
    }

    pub fn has_changes(&self) -> bool {
        let dn = FriendProfile::clean_text(Some(&self.draft_name), FriendProfile::MAX_NAME);
        let on = FriendProfile::clean_text(Some(&self.orig_name), FriendProfile::MAX_NAME);
        let ds = FriendProfile::clean_text(Some(&self.draft_status), FriendProfile::MAX_STATUS);
        let os = FriendProfile::clean_text(Some(&self.orig_status), FriendProfile::MAX_STATUS);
        let dc = FriendProfile::clean_color(self.draft_color.as_deref());
        let oc = FriendProfile::clean_color(self.orig_color.as_deref());
        dn != on || ds != os || dc != oc || self.draft_picture != self.orig_picture
    }

    /// Selectively syncs untouched `ProfilePage` draft/orig fields and UI nodes from `settings`,
    /// while updating `orig_*` baselines for all fields so `Apply` preserves user-edited drafts
    /// without reverting incoming `SyncSettingsToUi` updates.
    pub fn sync_from_settings(
        &mut self,
        scene: &mut Scene,
        textures: &mut TextureStore,
        theme: &HubTheme,
        settings: &AppSettings,
    ) {
        let (pend_name, pend_status, pend_color, pend_pic) = {
            let g = self.events.lock().unwrap_or_else(|e| e.into_inner());
            (
                g.iter().any(|e| matches!(e, ProfileEvent::NameChanged(_))),
                g.iter().any(|e| matches!(e, ProfileEvent::StatusChanged(_))),
                g.iter().any(|e| matches!(e, ProfileEvent::PickColor(_))),
                g.iter().any(|e| matches!(e, ProfileEvent::RemovePicture)),
            )
        };

        let new_name = settings.profile_name.clone().unwrap_or_default();
        let new_status = settings.profile_status.clone().unwrap_or_default();
        let new_color = FriendProfile::clean_color(settings.profile_color.as_deref());
        let new_picture = settings.profile_picture.clone().filter(|b64| {
            STANDARD
                .decode(b64)
                .ok()
                .is_some_and(|raw| FriendProfile::is_picture(Some(&raw)))
        });

        let mut avatar_dirty = false;
        let mut swatches_dirty = false;
        let mut pic_dirty = false;

        if !pend_name && self.draft_name == self.orig_name && self.draft_name != new_name {
            self.draft_name = new_name.clone();
            if let Some(n) = scene.nodes.get_mut(self.name_input)
                && let NodeKind::TextInput(ref mut ti) = n.kind
                && ti.text != new_name
            {
                ti.text = new_name.clone();
                ti.selection_anchor = None;
                ti.clamp_indices();
                ti.cached_layout = None;
                scene.mark_dirty(self.name_input, DirtyFlags::LAYOUT | DirtyFlags::PAINT);
            }
            avatar_dirty = true;
        }
        self.orig_name = new_name;

        if !pend_status && self.draft_status == self.orig_status && self.draft_status != new_status {
            self.draft_status = new_status.clone();
            if let Some(n) = scene.nodes.get_mut(self.status_input)
                && let NodeKind::TextInput(ref mut ti) = n.kind
                && ti.text != new_status
            {
                ti.text = new_status.clone();
                ti.selection_anchor = None;
                ti.clamp_indices();
                ti.cached_layout = None;
                scene.mark_dirty(self.status_input, DirtyFlags::LAYOUT | DirtyFlags::PAINT);
            }
        }
        self.orig_status = new_status;

        if !pend_color
            && FriendProfile::clean_color(self.draft_color.as_deref())
                == FriendProfile::clean_color(self.orig_color.as_deref())
            && self.draft_color != new_color
        {
            self.draft_color = new_color.clone();
            avatar_dirty = true;
            swatches_dirty = true;
        }
        self.orig_color = new_color;

        if !pend_pic && self.draft_picture == self.orig_picture && self.draft_picture != new_picture {
            self.draft_picture = new_picture.clone();
            avatar_dirty = true;
            pic_dirty = true;
        }
        self.orig_picture = new_picture;

        if avatar_dirty {
            self.refresh_avatar(scene);
        }
        if swatches_dirty {
            self.fill_swatches(scene, theme);
        }
        if pic_dirty {
            let _ = self.sync_avatar_texture(scene, textures);
        }
    }

    /// Drops the uploaded picture when the page goes away.
    pub fn release_texture(&mut self, textures: &mut TextureStore) {
        if let Some(id) = self.avatar_tex_id.take() {
            textures.remove(id);
        }
    }

    /// The unapplied edits, if any, to keep while the person visits another page.
    pub fn take_draft(&self) -> Option<ProfileDraft> {
        self.has_changes().then(|| ProfileDraft {
            name: self.draft_name.clone(),
            status: self.draft_status.clone(),
            color: self.draft_color.clone(),
            picture: self.draft_picture.clone(),
            orig_name: self.orig_name.clone(),
            orig_status: self.orig_status.clone(),
            orig_color: self.orig_color.clone(),
            orig_picture: self.orig_picture.clone(),
        })
    }

    /// Puts kept edits back into a freshly built editor.
    pub fn restore_draft(&mut self, scene: &mut Scene, theme: &HubTheme, draft: ProfileDraft) {
        set_input_text(scene, self.name_input, &draft.name);
        set_input_text(scene, self.status_input, &draft.status);
        self.draft_name = draft.name;
        self.draft_status = draft.status;
        self.draft_color = draft.color;
        self.draft_picture = draft.picture;
        self.refresh_avatar(scene);
        self.fill_swatches(scene, theme);
    }

    pub fn apply_to(&mut self, settings: &mut AppSettings) {
        let dn = FriendProfile::clean_text(Some(&self.draft_name), FriendProfile::MAX_NAME);
        let on = FriendProfile::clean_text(Some(&self.orig_name), FriendProfile::MAX_NAME);
        if dn != on {
            settings.profile_name = dn;
        }
        let next_name = settings.profile_name.clone().unwrap_or_default();
        self.draft_name = next_name.clone();
        self.orig_name = next_name;

        let ds = FriendProfile::clean_text(Some(&self.draft_status), FriendProfile::MAX_STATUS);
        let os = FriendProfile::clean_text(Some(&self.orig_status), FriendProfile::MAX_STATUS);
        if ds != os {
            settings.profile_status = ds;
        }
        let next_status = settings.profile_status.clone().unwrap_or_default();
        self.draft_status = next_status.clone();
        self.orig_status = next_status;

        let dc = FriendProfile::clean_color(self.draft_color.as_deref());
        let oc = FriendProfile::clean_color(self.orig_color.as_deref());
        if dc != oc {
            settings.profile_color = dc;
        }
        let next_color = FriendProfile::clean_color(settings.profile_color.as_deref());
        self.draft_color = next_color.clone();
        self.orig_color = next_color;

        if self.draft_picture != self.orig_picture {
            settings.profile_picture = self.draft_picture.clone();
        }
        let next_pic = settings.profile_picture.clone().filter(|b64| {
            STANDARD
                .decode(b64)
                .ok()
                .is_some_and(|raw| FriendProfile::is_picture(Some(&raw)))
        });
        self.draft_picture = next_pic.clone();
        self.orig_picture = next_pic;
    }

    /// Unlocks [`AchievementBook::PROFILE_PICTURE`] when a profile picture is present.
    pub fn award_profile_picture_achievement(
        settings: &AppSettings,
        achievements: &mut AchievementBook,
    ) -> bool {
        if settings.profile_picture.is_some() {
            !achievements
                .set(AchievementBook::PROFILE_PICTURE, 1)
                .is_empty()
        } else {
            false
        }
    }

    pub fn take_choose_picture_requested(&mut self) -> bool {
        std::mem::take(&mut self.choose_picture_requested)
    }

    pub fn problem_text(&self) -> Option<&str> {
        self.problem_text.as_deref()
    }

    pub fn clear_problem(&mut self, scene: &mut Scene) {
        self.problem_text = None;
        scene.set_text(self.problem_node, "");
        scene.set_visible(self.problem_node, false);
    }

    fn set_problem(&mut self, scene: &mut Scene, msg: String) {
        self.problem_text = Some(msg.clone());
        scene.set_text(self.problem_node, msg);
        scene.set_visible(self.problem_node, true);
    }

    pub fn set_picture_from_bytes(
        &mut self,
        scene: &mut Scene,
        bytes: &[u8],
    ) -> Result<(), String> {
        match encode_profile_picture(bytes) {
            Ok(encoded) => {
                self.draft_picture = Some(STANDARD.encode(&encoded));
                self.clear_problem(scene);
                self.refresh_avatar(scene);
                Ok(())
            }
            Err(err) => {
                self.set_problem(scene, err.clone());
                Err(err)
            }
        }
    }

    pub fn set_picture_from_path(
        &mut self,
        scene: &mut Scene,
        path: &Path,
    ) -> Result<(), String> {
        let Ok(meta) = std::fs::metadata(path) else {
            let err = PROFILE_PICTURE_ERROR.to_string();
            self.set_problem(scene, err.clone());
            return Err(err);
        };
        if meta.len() > PROFILE_PICTURE_READ_CAP as u64 {
            let err = PROFILE_PICTURE_ERROR.to_string();
            self.set_problem(scene, err.clone());
            return Err(err);
        }
        let Ok(raw) = std::fs::read(path) else {
            let err = PROFILE_PICTURE_ERROR.to_string();
            self.set_problem(scene, err.clone());
            return Err(err);
        };
        self.set_picture_from_bytes(scene, &raw)
    }

    /// Uploads or updates the decoded avatar JPEG/PNG in `textures` and binds `avatar_image_node`.
    pub fn sync_avatar_texture(&mut self, scene: &mut Scene, textures: &mut TextureStore) -> bool {
        if self.uploaded_picture_b64 == self.draft_picture {
            return false;
        }
        match self.draft_picture.as_deref() {
            None => {
                if let Some(old_id) = self.avatar_tex_id.take() {
                    textures.remove(old_id);
                }
                self.uploaded_picture_b64 = None;
                scene.set_visible(self.avatar_image_node, false);
                scene.set_visible(self.avatar_text, true);
                true
            }
            Some(b64) => {
                let Some((w, h, rgba)) = decode_profile_picture_rgba(b64) else {
                    self.uploaded_picture_b64 = None;
                    scene.set_visible(self.avatar_image_node, false);
                    scene.set_visible(self.avatar_text, true);
                    return false;
                };
                let tex_id = *self
                    .avatar_tex_id
                    .get_or_insert_with(alloc_profile_texture_id);
                textures.insert_rgba_straight(tex_id, w, h, &rgba);
                if let Some(n) = scene.nodes.get_mut(self.avatar_image_node)
                    && let NodeKind::Image(ref mut img) = n.kind
                {
                    img.texture = tex_id;
                    img.intrinsic_size = [w as f32, h as f32];
                    scene.mark_dirty(self.avatar_image_node, DirtyFlags::PAINT);
                }
                scene.set_visible(self.avatar_image_node, true);
                scene.set_visible(self.avatar_text, false);
                self.uploaded_picture_b64 = Some(b64.to_string());
                true
            }
        }
    }

    fn fill_swatches(&self, scene: &mut Scene, theme: &HubTheme) {
        clear_children(scene, self.swatches_node);
        for &c in AVATAR_COLORS {
            let hex = format!("#{:06X}", c & 0x00FF_FFFF);
            let on = self
                .draft_color
                .as_deref()
                .is_some_and(|dc| dc.eq_ignore_ascii_case(&hex));
            let sw = scene.add_node(
                self.swatches_node,
                Style {
                    size: Size {
                        width: length(22.0),
                        height: length(22.0),
                    },
                    ..Default::default()
                },
                NodeKind::Container {
                    bg: Some(Brush::Solid(Color32(c))),
                    border: Some(BorderStyle {
                        brush: Brush::Solid(if on {
                            theme.look.ink
                        } else {
                            Color32::TRANSPARENT
                        }),
                        width: 2.0,
                    }),
                    radii: [11.0; 4],
                    shadow: None,
                },
            );
            scene.set_tooltip(
                sw,
                Some("The color behind your initials (click again for the one your name gives)"),
            );
            let ev_c = Arc::clone(&self.events);
            if let Some(n) = scene.nodes.get_mut(sw) {
                n.cursor = CursorKind::Pointer;
                n.handlers.on_click = Some(Arc::new(move |_, ev| {
                    ev.handled = true;
                    ev_c.lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .push(ProfileEvent::PickColor(hex.clone()));
                }));
            }
        }
    }

    fn refresh_avatar(&self, scene: &mut Scene) {
        let c = self.effective_avatar_color();
        if let Some(n) = scene.nodes.get_mut(self.avatar_node)
            && let NodeKind::Container { ref mut bg, .. } = n.kind
        {
            *bg = Some(Brush::Solid(Color32(c)));
            scene.mark_dirty(self.avatar_node, DirtyFlags::PAINT);
        }
        let ini = initials_of(if self.draft_name.trim().is_empty() {
            "You"
        } else {
            &self.draft_name
        });
        scene.set_text(self.avatar_text, ini);
        if let Some(n) = scene.nodes.get_mut(self.avatar_text)
            && let NodeKind::Text(ref mut td) = n.kind
        {
            td.style.color = Look::ink_on_color(Color32(c));
            td.cached_layout = None;
            scene.mark_dirty(self.avatar_text, DirtyFlags::PAINT);
        }
        let has_pic = self.draft_picture.is_some();
        scene.set_visible(self.avatar_image_node, has_pic);
        scene.set_visible(self.avatar_text, !has_pic);
        scene.set_visible(self.remove_pic_btn, has_pic);
    }

    /// Drains events; returns `(changed, submit_requested)`.
    pub fn drain_events(&mut self, scene: &mut Scene, theme: &HubTheme) -> (bool, bool) {
        let evs: Vec<ProfileEvent> = {
            let mut g = self.events.lock().unwrap_or_else(|e| e.into_inner());
            std::mem::take(&mut *g)
        };
        if evs.is_empty() {
            return (false, false);
        }
        let mut changed = false;
        let mut submit = false;
        for ev in evs {
            match ev {
                ProfileEvent::NameChanged(s) => {
                    self.draft_name = s;
                    self.refresh_avatar(scene);
                    changed = true;
                }
                ProfileEvent::StatusChanged(s) => {
                    self.draft_status = s;
                    changed = true;
                }
                ProfileEvent::PickColor(c) => {
                    // Clicking an already-selected swatch toggles back to the name-hash color (`None`).
                    if self
                        .draft_color
                        .as_deref()
                        .is_some_and(|cur| cur.eq_ignore_ascii_case(&c))
                    {
                        self.draft_color = None;
                    } else {
                        self.draft_color = FriendProfile::clean_color(Some(&c));
                    }
                    self.refresh_avatar(scene);
                    self.fill_swatches(scene, theme);
                    changed = true;
                }
                ProfileEvent::ChoosePicture => {
                    self.choose_picture_requested = true;
                }
                ProfileEvent::RemovePicture => {
                    self.draft_picture = None;
                    self.clear_problem(scene);
                    self.refresh_avatar(scene);
                    changed = true;
                }
                ProfileEvent::Submit => {
                    submit = true;
                }
            }
        }
        (changed, submit)
    }
}

fn build_account_fallback_shell(
    scene: &mut Scene,
    parent: NodeId,
    theme: &HubTheme,
    settings: &AppSettings,
    email: Option<String>,
) {
    let look = &theme.look;
    let card_bg = if look.current.glass && look.current.is_dark() {
        Brush::Solid(theme.raised)
    } else {
        theme.card.clone()
    };
    let card = scene.add_node(
        parent,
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
            gap: Size {
                width: length(0.0),
                height: length(8.0),
            },
            ..Default::default()
        },
        NodeKind::Container {
            bg: Some(card_bg),
            border: None,
            radii: [theme.round(12.0) as f32; 4],
            shadow: None,
        },
    );
    scene.add_node(
        card,
        Style::default(),
        NodeKind::Text(Box::new(TextNodeData::new(
            "Holm Account",
            TextStyle {
                font_family: look.font_key().to_string(),
                font_size: 15.0,
                weight: 600,
                color: look.ink,
                ..TextStyle::default()
            },
        ))),
    );
    let msg = match email {
        Some(em) => format!("Signed in as {em}"),
        None if settings.account_hidden => "Sync your friends, chat keys and achievements across computers.".to_string(),
        None => "Sign in or create an account to back up friends, achievements and encrypted profile keys.".to_string(),
    };
    scene.add_node(
        card,
        Style::default(),
        NodeKind::Text(Box::new(TextNodeData::new(
            msg,
            TextStyle {
                font_family: look.font_key().to_string(),
                font_size: 13.0,
                color: theme.dim,
                ..TextStyle::default()
            },
        ))),
    );
}

/// Builds one of the 4 social Hub pages (`activity`, `chat`, `achievements`, `add`),
/// delegating to `SharingHooks::build_hub_social_page` first and rendering a clean
/// `HubTheme` shell if `SharingHooks` returns `false`.
pub fn build_social_page(
    key: &str,
    scene: &mut Scene,
    parent: NodeId,
    theme: &HubTheme,
    sharing: &mut dyn SharingHooks,
) {
    let host = scene.add_node(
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
    if sharing.build_hub_social_page(key, scene, host) {
        return;
    }

    let (glyph, title, desc) = match key {
        "activity" => (
            '\u{E716}',
            "No friends yet",
            "Add a friend with an invite code to see what they are listening to or working on.",
        ),
        "chat" => (
            '\u{E8BD}',
            "Sealed friend chat",
            "End-to-end encrypted messages, reactions, and GIFs with your friends live here.",
        ),
        "achievements" => (
            '\u{E734}',
            "Achievements",
            "Unlock milestones as you use timers, notes, color picker, and Beam.",
        ),
        "add" => (
            '\u{E8FA}',
            "Add a friend",
            "Share your HOLM-XXXX invite code or enter a friend's code to connect.",
        ),
        _ => ('\u{E716}', "Friends", ""),
    };

    let card = scene.add_node(
        host,
        Style {
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::CENTER,
            justify_content: JustifyContent::CENTER,
            size: Size {
                width: percent(1.0),
                height: auto(),
            },
            padding: taffy::Rect {
                left: length(28.0),
                top: length(36.0),
                right: length(28.0),
                bottom: length(36.0),
            },
            gap: Size {
                width: length(0.0),
                height: length(10.0),
            },
            ..Default::default()
        },
        NodeKind::Container {
            bg: Some(theme.card.clone()),
            border: None,
            radii: [theme.round(14.0) as f32; 4],
            shadow: None,
        },
    );
    scene.add_node(
        card,
        Style::default(),
        NodeKind::Icon {
            codepoint: glyph,
            size: 28.0,
            color: theme.dim,
        },
    );
    scene.add_node(
        card,
        Style::default(),
        NodeKind::Text(Box::new(TextNodeData::new(
            title,
            TextStyle {
                font_family: theme.look.font_key().to_string(),
                font_size: 16.0,
                weight: 600,
                color: theme.look.ink,
                ..TextStyle::default()
            },
        ))),
    );
    scene.add_node(
        card,
        Style::default(),
        NodeKind::Text(Box::new(TextNodeData::new(
            desc,
            TextStyle {
                font_family: theme.look.font_key().to_string(),
                font_size: 13.0,
                color: theme.dim,
                ..TextStyle::default()
            },
        ))),
    );
}

#[derive(Debug, Clone)]
enum NetworkEvent {
    ToggleSpeedTest,
    CopyRow(NodeId, String, String),
}

#[derive(Debug, Clone)]
enum SpeedTestMsg {
    Progress(SpeedProgress),
    Finished(Result<SpeedProgress, String>),
}

pub struct NetworkPageController {
    pub root: NodeId,
    pub running: bool,
    pub last_progress: Option<SpeedProgress>,
    pub copied_rows: Vec<(NodeId, String, f64)>,
    big_node: NodeId,
    phase_node: NodeId,
    ping_node: NodeId,
    down_node: NodeId,
    up_node: NodeId,
    via_node: NodeId,
    go_btn_label: NodeId,
    rows_node: NodeId,
    events: Arc<Mutex<Vec<NetworkEvent>>>,
    speed_msgs: Arc<Mutex<Vec<SpeedTestMsg>>>,
    cancel_flag: Option<Arc<AtomicBool>>,
    /// The running test: Stop aborts it (C# cancels its token) so a new run never overlaps.
    speed_task: Option<tokio::task::JoinHandle<()>>,
    connectivity: Arc<dyn ConnectivityPlatform>,
    conn_sub: Option<Subscription>,
    conn_changed_flag: Arc<AtomicBool>,
    conn_dispatcher: Arc<Mutex<Option<Arc<dyn UiDispatcher>>>>,
    settle_deadline_s: Option<f64>,
    /// Details are read on a worker (C# `Task.Run`): the probes can take a while.
    probe_pending: bool,
    probe_running: bool,
    probe_result: Arc<Mutex<Option<(u64, NetSnapshot)>>>,
    /// Bumped by a direct refresh so a probe still running then is dropped.
    probe_gen: u64,
    outage: Outage,
    last_outage_status: Option<String>,
    last_vpn_name: Option<String>,
    detached: bool,
}

impl NetworkPageController {
    pub fn build(
        scene: &mut Scene,
        parent: NodeId,
        theme: &HubTheme,
        platform: &PlatformServices,
    ) -> Self {
        let events = Arc::new(Mutex::new(Vec::new()));
        let look = &theme.look;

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

        let test_card = scene.add_node(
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
                border: None,
                radii: [theme.round(12.0) as f32; 4],
                shadow: None,
            },
        );

        let top = scene.add_node(
            test_card,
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
        let words = scene.add_node(
            top,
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
        let num_row = scene.add_node(
            words,
            Style {
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::FLEX_END,
                gap: Size {
                    width: length(8.0),
                    height: length(0.0),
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
        let big_node = scene.add_node(
            num_row,
            Style::default(),
            NodeKind::Text(Box::new(TextNodeData::new(
                "–",
                TextStyle {
                    font_family: look.font_key().to_string(),
                    font_size: 40.0,
                    weight: 600,
                    color: look.ink,
                    ..TextStyle::default()
                },
            ))),
        );
        scene.add_node(
            num_row,
            Style {
                margin: taffy::Rect {
                    left: length(0.0),
                    top: length(0.0),
                    right: length(0.0),
                    bottom: length(7.0),
                },
                ..Default::default()
            },
            NodeKind::Text(Box::new(TextNodeData::new(
                "Mbps",
                TextStyle {
                    font_family: look.font_key().to_string(),
                    font_size: 14.0,
                    color: theme.dim,
                    ..TextStyle::default()
                },
            ))),
        );
        let phase_node = scene.add_node(
            words,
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
                "Measures ping, download and upload in about 15 seconds.",
                TextStyle {
                    font_family: look.font_key().to_string(),
                    font_size: 12.0,
                    color: theme.dim,
                    ..TextStyle::default()
                },
            ))),
        );

        let ev_go = Arc::clone(&events);
        let go_btn = make_action_button(
            scene,
            top,
            theme,
            "Start",
            true,
            taffy::Rect::zero(),
            Arc::new(move || {
                ev_go
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push(NetworkEvent::ToggleSpeedTest);
            }),
        );
        let go_btn_label = scene
            .nodes
            .get(go_btn)
            .and_then(|n| n.children.first().copied())
            .unwrap_or(go_btn);

        let stats = scene.add_node(
            test_card,
            Style {
                flex_direction: FlexDirection::Row,
                size: Size {
                    width: percent(1.0),
                    height: auto(),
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
        let ping_node = add_stat(scene, stats, theme, "Ping");
        let down_node = add_stat(scene, stats, theme, "Download");
        let up_node = add_stat(scene, stats, theme, "Upload");

        let via_node = scene.add_node(
            test_card,
            Style {
                margin: taffy::Rect {
                    left: length(0.0),
                    top: length(14.0),
                    right: length(0.0),
                    bottom: length(0.0),
                },
                ..Default::default()
            },
            NodeKind::Text(Box::new(TextNodeData::new(
                "Runs against Cloudflare's public speed test. Uses up to ~600 MB on a very fast line.",
                TextStyle {
                    font_family: look.font_key().to_string(),
                    font_size: 11.0,
                    color: theme.faint,
                    ..TextStyle::default()
                },
            ))),
        );

        scene.add_node(
            root,
            Style {
                size: Size {
                    width: length(1.0),
                    height: length(22.0),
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
        add_caption(scene, root, theme, "Connection");
        let rows_card = scene.add_node(
            root,
            Style {
                flex_direction: FlexDirection::Column,
                size: Size {
                    width: percent(1.0),
                    height: auto(),
                },
                padding: taffy::Rect {
                    left: length(18.0),
                    top: length(6.0),
                    right: length(18.0),
                    bottom: length(6.0),
                },
                ..Default::default()
            },
            NodeKind::Container {
                bg: Some(theme.card.clone()),
                border: None,
                radii: [theme.round(12.0) as f32; 4],
                shadow: None,
            },
        );
        let rows_node = scene.add_node(
            rows_card,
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
                    left: length(4.0),
                    top: length(8.0),
                    right: length(0.0),
                    bottom: length(0.0),
                },
                ..Default::default()
            },
            NodeKind::Text(Box::new(TextNodeData::new(
                "Read from this computer. Click a value to copy it.",
                TextStyle {
                    font_family: look.font_key().to_string(),
                    font_size: 11.0,
                    color: theme.faint,
                    ..TextStyle::default()
                },
            ))),
        );

        let conn_changed_flag = Arc::new(AtomicBool::new(false));
        let conn_dispatcher: Arc<Mutex<Option<Arc<dyn UiDispatcher>>>> =
            Arc::new(Mutex::new(None));
        let flag_cb = Arc::clone(&conn_changed_flag);
        let disp_cb = Arc::clone(&conn_dispatcher);
        let conn_sub = platform.connectivity.subscribe_changed(Arc::new(move |_| {
            flag_cb.store(true, Ordering::Release);
            if let Some(d) = disp_cb.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
                d.post(Box::new(|| {}));
            }
        }));

        Self {
            root,
            running: false,
            last_progress: None,
            copied_rows: Vec::new(),
            big_node,
            phase_node,
            ping_node,
            down_node,
            up_node,
            via_node,
            go_btn_label,
            rows_node,
            events,
            speed_msgs: Arc::new(Mutex::new(Vec::new())),
            cancel_flag: None,
            speed_task: None,
            connectivity: Arc::clone(&platform.connectivity),
            conn_sub: Some(conn_sub),
            conn_changed_flag,
            conn_dispatcher,
            settle_deadline_s: None,
            probe_pending: true,
            probe_running: false,
            probe_result: Arc::new(Mutex::new(None)),
            probe_gen: 0,
            outage: Outage::new(),
            last_outage_status: None,
            last_vpn_name: None,
            detached: false,
        }
    }

    pub fn detach(&mut self) {
        self.detached = true;
        self.conn_sub.take();
        self.settle_deadline_s = None;
        self.stop_speed_test();
    }

    fn stop_speed_test(&mut self) {
        if let Some(ref flag) = self.cancel_flag {
            flag.store(true, Ordering::Release);
        }
        if let Some(task) = self.speed_task.take() {
            task.abort();
        }
        self.running = false;
    }

    pub fn is_detached(&self) -> bool {
        self.detached
    }

    pub fn outage_status(&self) -> Option<&str> {
        self.last_outage_status.as_deref()
    }

    pub fn vpn_status(&self) -> Option<&str> {
        self.last_vpn_name.as_deref()
    }

    pub fn notify_connectivity_changed(&mut self, now_s: f64) {
        if self.detached {
            return;
        }
        self.settle_deadline_s = Some(now_s + 1.0);
    }

    /// Reads the connection now, on the calling thread (tests and the no-runtime fallback).
    pub fn refresh_network_info(&mut self, scene: &mut Scene, theme: &HubTheme, now: Timestamp) {
        if self.detached {
            return;
        }
        self.probe_pending = false;
        self.probe_running = false;
        self.probe_gen += 1;
        let snap = probe_network_snapshot(&*self.connectivity);
        self.apply_snapshot(scene, theme, snap, now);
    }

    fn apply_snapshot(&mut self, scene: &mut Scene, theme: &HubTheme, snap: NetSnapshot, now: Timestamp) {
        let (link, details, adapters, online) = snap;
        self.refresh_with_snapshot(
            scene,
            theme,
            link.as_ref(),
            details.as_ref(),
            &adapters,
            online,
            now,
        );
    }

    #[allow(clippy::too_many_arguments)]
    pub fn refresh_with_snapshot(
        &mut self,
        scene: &mut Scene,
        theme: &HubTheme,
        link: Option<&NetworkLink>,
        details: Option<&NetworkDetails>,
        adapters: &[NetAdapter],
        online: Option<bool>,
        now: Timestamp,
    ) {
        if self.detached {
            return;
        }
        let vpn = VpnNames::find(adapters)
            .or_else(|| (!cfg!(windows)).then(|| VpnNames::unix_tunnel(adapters)).flatten());
        self.last_vpn_name = vpn.clone();

        let outage_status = match online {
            Some(false) => {
                self.outage.lost(now);
                let _ = self.outage.still_lost(now);
                Some("Offline".to_string())
            }
            Some(true) => {
                if let Some(dur) = self.outage.back(now) {
                    Some(format!("Online (back after {})", Outage::describe(dur)))
                } else {
                    Some("Online".to_string())
                }
            }
            None => None,
        };
        self.last_outage_status = outage_status.clone();

        let rows = compose_connection_rows(
            link,
            details,
            vpn.as_deref(),
            outage_status.as_deref(),
        );
        self.set_connection_rows(scene, theme, &rows);
    }

    pub fn populate_details(
        &self,
        scene: &mut Scene,
        theme: &HubTheme,
        link: Option<&NetworkLink>,
        details: Option<&NetworkDetails>,
    ) {
        let rows = NetworkInfo::rows(link, details);
        self.set_connection_rows(scene, theme, &rows);
    }

    pub fn set_connection_rows(
        &self,
        scene: &mut Scene,
        theme: &HubTheme,
        rows: &[(String, String)],
    ) {
        clear_children(scene, self.rows_node);
        let look = &theme.look;
        if rows.is_empty() {
            scene.add_node(
                self.rows_node,
                Style {
                    margin: taffy::Rect {
                        left: length(0.0),
                        top: length(10.0),
                        right: length(0.0),
                        bottom: length(10.0),
                    },
                    ..Default::default()
                },
                NodeKind::Text(Box::new(TextNodeData::new(
                    "Not connected to a network.",
                    TextStyle {
                        font_family: look.font_key().to_string(),
                        font_size: 13.0,
                        color: theme.dim,
                        ..TextStyle::default()
                    },
                ))),
            );
            return;
        }
        for (i, (label, value)) in rows.iter().enumerate() {
            if i > 0 {
                scene.add_node(
                    self.rows_node,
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
                self.rows_node,
                Style {
                    flex_direction: FlexDirection::Row,
                    align_items: AlignItems::CENTER,
                    padding: taffy::Rect {
                        left: length(0.0),
                        top: length(9.0),
                        right: length(0.0),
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
            let name_node = scene.add_node(
                row,
                Style {
                    size: Size {
                        width: length(150.0),
                        height: auto(),
                    },
                    flex_shrink: 0.0,
                    ..Default::default()
                },
                NodeKind::Text(Box::new(TextNodeData::new(
                    label.clone(),
                    TextStyle {
                        font_family: look.font_key().to_string(),
                        font_size: 13.0,
                        color: theme.dim,
                        ..TextStyle::default()
                    },
                ))),
            );
            let val_node = scene.add_node(
                row,
                Style {
                    flex_grow: 1.0,
                    flex_shrink: 1.0,
                    min_size: Size {
                        width: length(0.0),
                        height: auto(),
                    },
                    ..Default::default()
                },
                // Values (adapter names, addresses) show as the system gives them.
                NodeKind::Text(Box::new(TextNodeData::verbatim(
                    value.clone(),
                    TextStyle {
                        font_family: look.font_key().to_string(),
                        font_size: 13.0,
                        color: look.ink,
                        ..TextStyle::default()
                    },
                ))),
            );
            if let Some(n) = scene.nodes.get_mut(name_node) {
                n.handlers.transparent_to_hit = true;
            }
            if let Some(n) = scene.nodes.get_mut(val_node) {
                n.handlers.transparent_to_hit = true;
            }
            let ev_cp = Arc::clone(&self.events);
            let lbl = label.clone();
            let val = value.clone();
            scene.set_tooltip(row, Some("Click to copy"));
            if let Some(n) = scene.nodes.get_mut(row) {
                n.cursor = CursorKind::Pointer;
                n.handlers.on_click = Some(Arc::new(move |_, ev| {
                    ev.handled = true;
                    ev_cp
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .push(NetworkEvent::CopyRow(name_node, lbl.clone(), val.clone()));
                }));
            }
        }
    }

    pub fn show_progress(&self, scene: &mut Scene, p: Option<&SpeedProgress>, note: Option<&str>) {
        let ping_s = p
            .and_then(|x| x.ping_ms)
            .map(|v| format!("{} ms", SpeedTest::format_ping(v)))
            .unwrap_or_else(|| "–".to_string());
        let down_s = p
            .and_then(|x| {
                if x.phase != SpeedPhase::Download {
                    x.down_mbps
                } else {
                    None
                }
            })
            .map(|v| format!("{} Mbps", SpeedTest::format_mbps(v)))
            .unwrap_or_else(|| "–".to_string());
        let up_s = p
            .and_then(|x| {
                if x.phase == SpeedPhase::Done {
                    x.up_mbps
                } else {
                    None
                }
            })
            .map(|v| format!("{} Mbps", SpeedTest::format_mbps(v)))
            .unwrap_or_else(|| "–".to_string());
        scene.set_text(self.ping_node, ping_s);
        scene.set_text(self.down_node, down_s);
        scene.set_text(self.up_node, up_s);

        let big = p.and_then(|x| match x.phase {
            SpeedPhase::Download | SpeedPhase::Done => x.down_mbps,
            SpeedPhase::Upload => x.up_mbps,
            SpeedPhase::Ping => None,
        });
        scene.set_text(
            self.big_node,
            big.map(SpeedTest::format_mbps)
                .unwrap_or_else(|| "–".to_string()),
        );
        let phase_txt = match note {
            Some(n) => n,
            None => match p.map(|x| x.phase) {
                Some(SpeedPhase::Ping) => "Measuring ping…",
                Some(SpeedPhase::Download) => "Measuring download…",
                Some(SpeedPhase::Upload) => "Measuring upload…",
                Some(SpeedPhase::Done) => "Download",
                None => "",
            },
        };
        scene.set_text(self.phase_node, phase_txt);
        let via_txt = match p {
            Some(x) if x.public_ip.is_some() || x.server.is_some() => {
                let mut s = "Via Cloudflare".to_string();
                if let Some(ref srv) = x.server {
                    s.push_str(&format!(" ({srv})"));
                }
                if let Some(ref ip) = x.public_ip {
                    s.push_str(&format!(" · public IP {ip}"));
                }
                s
            }
            _ => "Runs against Cloudflare's public speed test. Uses up to ~600 MB on a very fast line.".to_string(),
        };
        scene.set_text(self.via_node, via_txt);
    }

    pub fn drain_and_step(
        &mut self,
        scene: &mut Scene,
        theme: &HubTheme,
        clipboard: Option<&dyn HostClipboard>,
        rt: Option<&tokio::runtime::Handle>,
        dispatcher: Arc<dyn UiDispatcher>,
        now_s: f64,
    ) -> bool {
        let mut dirty = false;

        if !self.detached {
            {
                let mut g = self
                    .conn_dispatcher
                    .lock()
                    .unwrap_or_else(|e| e.into_inner());
                if g.is_none() {
                    *g = Some(Arc::clone(&dispatcher));
                }
            }
            if self.conn_changed_flag.swap(false, Ordering::AcqRel) {
                self.notify_connectivity_changed(now_s);
            }
            if let Some(deadline) = self.settle_deadline_s
                && now_s >= deadline
            {
                self.settle_deadline_s = None;
                self.probe_pending = true;
            }
            if self.probe_pending && !self.probe_running {
                self.probe_pending = false;
                if let Some(handle) = rt {
                    self.probe_running = true;
                    let conn = Arc::clone(&self.connectivity);
                    let slot = Arc::clone(&self.probe_result);
                    let disp = Arc::clone(&dispatcher);
                    let generation = self.probe_gen;
                    handle.spawn_blocking(move || {
                        let snap = probe_network_snapshot(&*conn);
                        *slot.lock().unwrap_or_else(|e| e.into_inner()) = Some((generation, snap));
                        disp.post(Box::new(|| {}));
                    });
                } else {
                    self.refresh_network_info(scene, theme, Timestamp::now());
                    dirty = true;
                }
            }
            let done = self.probe_result.lock().unwrap_or_else(|e| e.into_inner()).take();
            if let Some((generation, snap)) = done
                && generation == self.probe_gen
            {
                self.probe_running = false;
                self.apply_snapshot(scene, theme, snap, Timestamp::now());
                dirty = true;
            }
        }

        // Restore expired "Copied" row labels after 1.5s
        let mut i = 0;
        while i < self.copied_rows.len() {
            if now_s >= self.copied_rows[i].2 {
                let (nid, orig, _) = self.copied_rows.remove(i);
                scene.set_text(nid, orig);
                if let Some(n) = scene.nodes.get_mut(nid)
                    && let NodeKind::Text(ref mut td) = n.kind
                {
                    td.style.color = theme.dim;
                    td.cached_layout = None;
                    scene.mark_dirty(nid, DirtyFlags::PAINT);
                }
                dirty = true;
            } else {
                i += 1;
            }
        }

        let evs: Vec<NetworkEvent> = {
            let mut g = self.events.lock().unwrap_or_else(|e| e.into_inner());
            std::mem::take(&mut *g)
        };
        for ev in evs {
            dirty = true;
            match ev {
                NetworkEvent::CopyRow(nid, label, value) => {
                    if clipboard.is_some_and(|c| c.set_text(&value)) {
                        scene.set_text(nid, "Copied");
                        if let Some(n) = scene.nodes.get_mut(nid)
                            && let NodeKind::Text(ref mut td) = n.kind
                        {
                            td.style.color = theme.green;
                            td.cached_layout = None;
                            scene.mark_dirty(nid, DirtyFlags::PAINT);
                        }
                        self.copied_rows.retain(|x| x.0 != nid);
                        self.copied_rows.push((nid, label, now_s + 1.5));
                    }
                }
                NetworkEvent::ToggleSpeedTest => {
                    if self.running {
                        self.stop_speed_test();
                        scene.set_text(
                            self.go_btn_label,
                            if self.last_progress.is_some() {
                                "Again"
                            } else {
                                "Start"
                            },
                        );
                        self.show_progress(scene, self.last_progress.as_ref(), Some("Stopped."));
                    } else {
                        self.running = true;
                        scene.set_text(self.go_btn_label, "Stop");
                        let cancel = Arc::new(AtomicBool::new(false));
                        self.cancel_flag = Some(Arc::clone(&cancel));
                        // Progress the stopped run posted before it was aborted.
                        self.speed_msgs.lock().unwrap_or_else(|e| e.into_inner()).clear();
                        if let Some(handle) = rt {
                            let msgs = Arc::clone(&self.speed_msgs);
                            let disp = Arc::clone(&dispatcher);
                            self.speed_task = Some(handle.spawn(async move {
                                let msgs_p = Arc::clone(&msgs);
                                let disp_p = Arc::clone(&disp);
                                let c_p = Arc::clone(&cancel);
                                let mut cb = move |p: &SpeedProgress| {
                                    if !c_p.load(Ordering::Acquire) {
                                        msgs_p
                                            .lock()
                                            .unwrap_or_else(|e| e.into_inner())
                                            .push(SpeedTestMsg::Progress(p.clone()));
                                        disp_p.post(Box::new(|| {}));
                                    }
                                };
                                let res = SpeedTest::run_async(Some(&mut cb))
                                    .await
                                    .map_err(|e| e.to_string());
                                if !cancel.load(Ordering::Acquire) {
                                    msgs.lock()
                                        .unwrap_or_else(|e| e.into_inner())
                                        .push(SpeedTestMsg::Finished(res));
                                    disp.post(Box::new(|| {}));
                                }
                            }));
                        }
                    }
                }
            }
        }

        let msgs: Vec<SpeedTestMsg> = {
            let mut g = self.speed_msgs.lock().unwrap_or_else(|e| e.into_inner());
            std::mem::take(&mut *g)
        };
        for m in msgs {
            dirty = true;
            match m {
                SpeedTestMsg::Progress(p) => {
                    if self.running {
                        self.last_progress = Some(p.clone());
                        self.show_progress(scene, Some(&p), None);
                    }
                }
                SpeedTestMsg::Finished(res) => {
                    self.running = false;
                    self.speed_task = None;
                    match res {
                        Ok(p) => {
                            self.last_progress = Some(p.clone());
                            self.show_progress(scene, Some(&p), None);
                        }
                        Err(_) => {
                            self.show_progress(
                                scene,
                                self.last_progress.as_ref(),
                                Some("The test server couldn't be reached. Check the connection and try again."),
                            );
                        }
                    }
                    scene.set_text(
                        self.go_btn_label,
                        if self.last_progress.is_some() {
                            "Again"
                        } else {
                            "Start"
                        },
                    );
                }
            }
        }
        dirty
    }
}

pub fn map_lan_kind(kind: LanInterfaceType) -> NetworkInterfaceType {
    match kind {
        LanInterfaceType::Unknown => NetworkInterfaceType::Unknown,
        LanInterfaceType::Ethernet
        | LanInterfaceType::GigabitEthernet
        | LanInterfaceType::FastEthernetT
        | LanInterfaceType::FastEthernetFx
        | LanInterfaceType::Ethernet3Megabit => NetworkInterfaceType::Ethernet,
        LanInterfaceType::Wireless80211 => NetworkInterfaceType::Wireless80211,
        LanInterfaceType::Ppp => NetworkInterfaceType::Ppp,
        LanInterfaceType::Tunnel => NetworkInterfaceType::Tunnel,
        LanInterfaceType::Loopback => NetworkInterfaceType::Loopback,
        LanInterfaceType::Other(v) => NetworkInterfaceType::Other(v),
    }
}

pub fn compose_connection_rows(
    link: Option<&NetworkLink>,
    details: Option<&NetworkDetails>,
    vpn_name: Option<&str>,
    outage_status: Option<&str>,
) -> Vec<(String, String)> {
    let mut rows = Vec::new();
    if let Some(status) = outage_status
        && !status.trim().is_empty()
    {
        rows.push(("Internet".to_string(), status.to_string()));
    }
    rows.extend(NetworkInfo::rows(link, details));
    if let Some(vpn) = vpn_name
        && !vpn.trim().is_empty()
    {
        rows.push(("VPN".to_string(), vpn.to_string()));
    }
    rows
}

pub fn parse_mac_colon_hex(text: &str) -> Option<String> {
    let bytes: Vec<u8> = text
        .trim()
        .split(':')
        .filter(|part| !part.is_empty())
        .map(|part| u8::from_str_radix(part, 16))
        .collect::<Result<Vec<_>, _>>()
        .ok()?;
    if bytes.len() != 6 {
        return None;
    }
    NetworkInfo::format_mac(&bytes)
}

pub fn parse_linux_route_gateways(proc_net_route: &str, iface: &str) -> Vec<IpAddr> {
    let mut out = Vec::new();
    for (idx, line) in proc_net_route.lines().enumerate() {
        let trimmed = line.trim();
        if trimmed.is_empty() || (idx == 0 && trimmed.starts_with("Iface")) {
            continue;
        }
        let mut cols = trimmed.split_whitespace();
        let Some(row_iface) = cols.next() else {
            continue;
        };
        let Some(_dest) = cols.next() else {
            continue;
        };
        let Some(gw_hex) = cols.next() else {
            continue;
        };
        let Some(flags_hex) = cols.next() else {
            continue;
        };
        if row_iface != iface {
            continue;
        }
        let flags = u32::from_str_radix(flags_hex, 16).unwrap_or(0);
        if (flags & 0x1) == 0 || (flags & 0x2) == 0 {
            continue;
        }
        if let Ok(raw) = u32::from_str_radix(gw_hex, 16)
            && raw != 0
        {
            let ip = IpAddr::V4(Ipv4Addr::from(raw.to_ne_bytes()));
            if !out.contains(&ip) {
                out.push(ip);
            }
        }
    }
    NetworkInfo::filter_gateways(out)
}

pub fn parse_linux_resolv_conf(resolv_conf: &str) -> (Vec<IpAddr>, Option<String>) {
    let mut dns = Vec::new();
    let mut suffix = None;
    for raw_line in resolv_conf.lines() {
        let line = raw_line.split(['#', ';']).next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        let mut parts = line.split_whitespace();
        let Some(key) = parts.next() else {
            continue;
        };
        match key {
            "nameserver" => {
                if let Some(ip_str) = parts.next() {
                    let clean = NetworkInfo::show_str(ip_str);
                    if let Ok(ip) = clean.parse::<IpAddr>()
                        && !dns.contains(&ip)
                    {
                        dns.push(ip);
                    }
                }
            }
            "search" | "domain" if suffix.is_none() => {
                if let Some(dom) = parts.next()
                    && !dom.trim().is_empty()
                {
                    suffix = Some(dom.trim().to_string());
                }
            }
            _ => {}
        }
    }
    (NetworkInfo::filter_dns(dns), suffix)
}

type NetSnapshot = (Option<NetworkLink>, Option<NetworkDetails>, Vec<NetAdapter>, Option<bool>);

/// Everything the Connection card shows; blocking, so the hub runs it on a worker.
fn probe_network_snapshot(connectivity: &dyn ConnectivityPlatform) -> NetSnapshot {
    let link = connectivity.current_link().map(|l| NetworkLink {
        is_wifi: l.is_wifi,
        ssid: l.ssid,
        signal_bars: l.signal_bars,
        link_bits_per_second: l.link_bits_per_second,
        adapter_id: l.adapter_id,
    });
    let online = connectivity.online();
    let (details, adapters) =
        probe_network_details_and_adapters(link.as_ref().and_then(|l| l.adapter_id.as_deref()));
    (link, details, adapters, online)
}

/// Probes local adapters (`Vec<NetAdapter>`) and active interface [`NetworkDetails`].
pub fn probe_network_details_and_adapters(
    adapter_id: Option<&str>,
) -> (Option<NetworkDetails>, Vec<NetAdapter>) {
    let candidates = PlatformSharingSystem::new().lan_candidates();
    let mut grouped: Vec<(String, String, NetworkInterfaceType, bool, Vec<IpAddr>, bool)> =
        Vec::new();
    let mut index_by_name: HashMap<String, usize> = HashMap::new();

    for cand in candidates {
        if let Some(&idx) = index_by_name.get(&cand.name) {
            grouped[idx].4.push(cand.address);
            grouped[idx].5 |= cand.has_gateway;
            grouped[idx].3 |= cand.up;
        } else {
            let idx = grouped.len();
            index_by_name.insert(cand.name.clone(), idx);
            grouped.push((
                cand.name,
                cand.description,
                map_lan_kind(cand.kind),
                cand.up,
                vec![cand.address],
                cand.has_gateway,
            ));
        }
    }

    let adapters: Vec<NetAdapter> = grouped
        .iter()
        .map(|(name, desc, kind, up, addrs, gw)| {
            NetAdapter::new(name, desc, *kind, *up)
                .with_addresses(addrs.clone())
                .with_carries_internet(*gw)
        })
        .collect();

    let picked = adapter_id
        .and_then(|id| {
            grouped
                .iter()
                .find(|(n, d, _, up, _, _)| *up && (n == id || d == id))
        })
        .or_else(|| {
            grouped.iter().find(|(_, _, kind, up, addrs, gw)| {
                *up && *kind != NetworkInterfaceType::Loopback
                    && *gw
                    && !NetworkInfo::filter_unicast_addresses(addrs.iter().copied()).is_empty()
            })
        })
        .or_else(|| {
            grouped.iter().find(|(_, _, kind, up, addrs, _)| {
                *up && *kind != NetworkInterfaceType::Loopback
                    && !NetworkInfo::filter_unicast_addresses(addrs.iter().copied()).is_empty()
            })
        });

    let details = picked.map(|(name, desc, _, _, addrs, _)| {
        let filtered_addrs = NetworkInfo::filter_unicast_addresses(addrs.iter().copied());
        #[cfg(target_os = "linux")]
        let (mac, gateways, dns, dns_suffix) = {
            let mac = std::fs::read_to_string(format!("/sys/class/net/{name}/address"))
                .ok()
                .and_then(|s| parse_mac_colon_hex(&s));
            let gateways = std::fs::read_to_string("/proc/net/route")
                .map(|txt| parse_linux_route_gateways(&txt, name))
                .unwrap_or_default();
            let (dns, dns_suffix) = std::fs::read_to_string("/etc/resolv.conf")
                .map(|txt| parse_linux_resolv_conf(&txt))
                .unwrap_or_default();
            (mac, gateways, dns, dns_suffix)
        };
        #[cfg(target_os = "windows")]
        let (mac, gateways, dns, dns_suffix, dhcp) = {
            let d = crate::social::system::adapter_details(name)
                .or_else(|| crate::social::system::adapter_details(desc));
            match d {
                Some(d) => (
                    NetworkInfo::format_mac(&d.mac),
                    d.gateways.into_iter().filter(|g| !g.is_unspecified()).collect(),
                    NetworkInfo::filter_dns(d.dns),
                    d.dns_suffix,
                    d.dhcp,
                ),
                None => (None, Vec::new(), Vec::new(), None, None),
            }
        };
        #[cfg(target_os = "linux")]
        let dhcp = None;
        #[cfg(not(any(target_os = "linux", target_os = "windows")))]
        let (mac, gateways, dns, dns_suffix, dhcp) = (None, Vec::new(), Vec::new(), None, None);

        NetworkDetails {
            adapter: Some(if desc.is_empty() {
                name.clone()
            } else {
                desc.clone()
            }),
            mac,
            addresses: filtered_addrs,
            gateways,
            dns,
            dhcp,
            dns_suffix,
        }
    });

    (details, adapters)
}

fn add_stat(scene: &mut Scene, parent: NodeId, theme: &HubTheme, label: &str) -> NodeId {
    let col = scene.add_node(
        parent,
        Style {
            flex_direction: FlexDirection::Column,
            flex_grow: 1.0,
            flex_shrink: 1.0,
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
        col,
        Style::default(),
        NodeKind::Text(Box::new(TextNodeData::new(
            label,
            TextStyle {
                font_family: theme.look.font_key().to_string(),
                font_size: 12.0,
                color: theme.dim,
                ..TextStyle::default()
            },
        ))),
    );
    scene.add_node(
        col,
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
            "–",
            TextStyle {
                font_family: theme.look.font_key().to_string(),
                font_size: 17.0,
                weight: 600,
                color: theme.look.ink,
                ..TextStyle::default()
            },
        ))),
    )
}

pub fn initials_of(name: &str) -> String {
    let parts: Vec<&str> = name.split_whitespace().filter(|s| !s.is_empty()).collect();
    match parts.len() {
        0 => "?".to_string(),
        1 => parts[0]
            .chars()
            .take(2)
            .collect::<String>()
            .to_uppercase(),
        _ => {
            let a = parts[0].chars().next().unwrap_or('?');
            let b = parts[parts.len() - 1].chars().next().unwrap_or('?');
            format!("{a}{b}").to_uppercase()
        }
    }
}

//! Overlay windows: `ColorPickerWindow`, `StreamViewerWindow`, `StreamBadgeWindow`,
//! bounded JPEG frame decoding (`MAX_SIDE = 2560`, `DEFAULT_MAX_PIXELS = 4_194_304`),
//! and under-notch `StreamBadge` positioning (`ColorPickerWindow.cs`, `StreamWindows.cs`).

use std::io::Cursor;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use holm_core::tools::color_pick::{Area, ColorPick};
use holm_platform::{ScreenImage, UiDispatcher};
use holm_ui::display_list::{Affine2D, Brush, Color32, DisplayCommand, DisplayList, Rect};
use holm_ui::text::{TextEngine, TextStyle};
use holm_ui::{
    BorderStyle, CursorKind, CustomControl, DirtyFlags, HubTheme, ImageNodeData, KeyCode, Look,
    Modifiers, NodeId, NodeKind, NodeTransform, PointerButton, Scene, SurfaceRole, TextureFilter,
    TextureId, TextureStore, TextNodeData, UiEngine,
};
use image::ImageReader;
use taffy::prelude::*;

use crate::host::ScreenMonitorInfo;
use crate::windows::notch::home::clear_children;
use crate::windows::settings::social_shell::initials_of;

static NEXT_OVERLAY_TEX_ID: AtomicU64 = AtomicU64::new(900_000);

fn alloc_texture_id() -> TextureId {
    TextureId(NEXT_OVERLAY_TEX_ID.fetch_add(1, Ordering::Relaxed))
}

// ─── ColorPickerWindow ───────────────────────────────────────────────────────

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ColorPickerAction {
    Picked {
        hex: String,
        r: u8,
        g: u8,
        b: u8,
        for_design_page: bool,
    },
    Cancelled {
        for_design_page: bool,
    },
}

pub struct ColorPickerWindow {
    pub shot: ScreenImage,
    pub bg_tex: TextureId,
    pub zoom_tex: TextureId,
    pub x: i32,
    pub y: i32,
    pub width_dip: f32,
    pub height_dip: f32,
    pub scale: f64,
    pub done: bool,
    pub activated: bool,
    pub for_design_page: bool,
    loupe_node: NodeId,
    swatch_node: NodeId,
    hex_node: NodeId,
    events: Arc<Mutex<Vec<ColorPickerAction>>>,
}

impl ColorPickerWindow {
    pub const ZOOM: i32 = 10;

    #[allow(clippy::too_many_arguments)]
    pub fn build(
        engine: &mut UiEngine,
        shot: ScreenImage,
        width_dip: u32,
        height_dip: u32,
        scale: f64,
        for_design_page: bool,
    ) -> Self {
        let w = width_dip.max(1) as f32;
        let h = height_dip.max(1) as f32;
        let bg_tex = alloc_texture_id();
        let zoom_tex = alloc_texture_id();

        let rgba_bg = bgra_to_opaque_rgba(&shot.bgra);
        engine.textures.insert_rgba_premul(
            bg_tex,
            shot.width.max(1) as u32,
            shot.height.max(1) as u32,
            rgba_bg,
        );
        let span_u = ColorPick::SPAN as u32;
        engine.textures.insert_rgba_premul(
            zoom_tex,
            span_u,
            span_u,
            vec![0xFF; (span_u * span_u * 4) as usize],
        );

        let start_x = shot.width / 2;
        let start_y = shot.height / 2;

        let (loupe_node, swatch_node, hex_node) = {
            let surf = engine
                .surfaces
                .get_mut(&SurfaceRole::ColorPickerOverlay)
                .expect("ColorPickerOverlay surface must exist");
            let scene = &mut surf.scene;
            let root = scene.root;
            clear_children(scene, root);
            if let Some(rn) = scene.nodes.get_mut(root) {
                rn.cursor = CursorKind::Crosshair;
            }
            if let Some(mut st) = scene.nodes.get(root).map(|rn| rn.style.clone()) {
                st.size = Size {
                    width: length(w),
                    height: length(h),
                };
                scene.set_style(root, st);
            }

            let bg_img = scene.add_node(
                root,
                Style {
                    size: Size {
                        width: percent(1.0),
                        height: percent(1.0),
                    },
                    ..Default::default()
                },
                NodeKind::Image(ImageNodeData {
                    texture: bg_tex,
                    intrinsic_size: [shot.width.max(1) as f32, shot.height.max(1) as f32],
                    uv: Rect::new(0.0, 0.0, 1.0, 1.0),
                    tint: Color32::WHITE,
                    filter: TextureFilter::Nearest,
                    radii: [0.0; 4],
                }),
            );
            if let Some(n) = scene.nodes.get_mut(bg_img) {
                n.handlers.transparent_to_hit = true;
            }

            let zoom_px = (ColorPick::SPAN * Self::ZOOM) as f32;
            let loupe_node = scene.add_node(
                root,
                Style {
                    position: Position::Absolute,
                    inset: taffy::Rect {
                        left: length(24.0),
                        top: length(24.0),
                        right: auto(),
                        bottom: auto(),
                    },
                    flex_direction: FlexDirection::Column,
                    padding: taffy::Rect {
                        left: length(8.0),
                        top: length(8.0),
                        right: length(8.0),
                        bottom: length(8.0),
                    },
                    ..Default::default()
                },
                NodeKind::Container {
                    bg: Some(Brush::Solid(Color32(0xF010_1012))),
                    border: None,
                    radii: [16.0; 4],
                    shadow: None,
                },
            );
            if let Some(n) = scene.nodes.get_mut(loupe_node) {
                n.handlers.transparent_to_hit = true;
            }

            let zoom_box = scene.add_node(
                loupe_node,
                Style {
                    size: Size {
                        width: length(zoom_px),
                        height: length(zoom_px),
                    },
                    justify_content: JustifyContent::CENTER,
                    align_items: AlignItems::CENTER,
                    ..Default::default()
                },
                NodeKind::Container {
                    bg: None,
                    border: None,
                    radii: [10.0; 4],
                    shadow: None,
                },
            );
            if let Some(n) = scene.nodes.get_mut(zoom_box) {
                n.clip_to_bounds = true;
                n.handlers.transparent_to_hit = true;
            }
            let zoom_img = scene.add_node(
                zoom_box,
                Style {
                    position: Position::Absolute,
                    inset: taffy::Rect {
                        left: length(0.0),
                        top: length(0.0),
                        right: length(0.0),
                        bottom: length(0.0),
                    },
                    size: Size {
                        width: length(zoom_px),
                        height: length(zoom_px),
                    },
                    ..Default::default()
                },
                NodeKind::Image(ImageNodeData {
                    texture: zoom_tex,
                    intrinsic_size: [ColorPick::SPAN as f32, ColorPick::SPAN as f32],
                    uv: Rect::new(0.0, 0.0, 1.0, 1.0),
                    tint: Color32::WHITE,
                    filter: TextureFilter::Nearest,
                    radii: [0.0; 4],
                }),
            );
            let reticle_sz = (Self::ZOOM + 2) as f32;
            let reticle = scene.add_node(
                zoom_box,
                Style {
                    size: Size {
                        width: length(reticle_sz),
                        height: length(reticle_sz),
                    },
                    ..Default::default()
                },
                NodeKind::Container {
                    bg: None,
                    border: Some(BorderStyle {
                        brush: Brush::Solid(Color32::WHITE),
                        width: 1.5,
                    }),
                    radii: [0.0; 4],
                    shadow: None,
                },
            );

            let label = scene.add_node(
                loupe_node,
                Style {
                    flex_direction: FlexDirection::Row,
                    align_items: AlignItems::CENTER,
                    margin: taffy::Rect {
                        left: length(4.0),
                        top: length(8.0),
                        right: length(4.0),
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
            let swatch_node = scene.add_node(
                label,
                Style {
                    size: Size {
                        width: length(14.0),
                        height: length(14.0),
                    },
                    ..Default::default()
                },
                NodeKind::Container {
                    bg: Some(Brush::Solid(Color32::BLACK)),
                    border: Some(BorderStyle {
                        brush: Brush::Solid(Color32(0x66FF_FFFF)),
                        width: 1.0,
                    }),
                    radii: [7.0; 4],
                    shadow: None,
                },
            );
            let hex_node = scene.add_node(
                label,
                Style {
                    margin: taffy::Rect {
                        left: length(8.0),
                        top: length(0.0),
                        right: length(0.0),
                        bottom: length(0.0),
                    },
                    ..Default::default()
                },
                NodeKind::Text(Box::new(TextNodeData::new(
                    "#000000",
                    TextStyle {
                        font_family: "sans".to_string(),
                        font_size: 13.0,
                        weight: 600,
                        color: Color32::WHITE,
                        ..TextStyle::default()
                    },
                ))),
            );
            for nid in [zoom_img, reticle, label, swatch_node, hex_node] {
                if let Some(n) = scene.nodes.get_mut(nid) {
                    n.handlers.transparent_to_hit = true;
                }
            }

            (loupe_node, swatch_node, hex_node)
        };

        let win = Self {
            shot,
            bg_tex,
            zoom_tex,
            x: start_x,
            y: start_y,
            width_dip: w,
            height_dip: h,
            scale,
            done: false,
            activated: false,
            for_design_page,
            loupe_node,
            swatch_node,
            hex_node,
            events: Arc::new(Mutex::new(Vec::new())),
        };
        win.redraw(engine);
        win
    }

    pub fn current_pixel(&self) -> (u8, u8, u8) {
        if self.shot.width <= 0 || self.shot.height <= 0 || self.shot.bgra.is_empty() {
            return (0, 0, 0);
        }
        let px = self.x.clamp(0, self.shot.width - 1) as usize;
        let py = self.y.clamp(0, self.shot.height - 1) as usize;
        ColorPick::try_at(&self.shot.bgra, self.shot.width as usize * 4, px, py)
            .unwrap_or((0, 0, 0))
    }

    pub fn move_to(&mut self, engine: &mut UiEngine, pos_x: f64, pos_y: f64) {
        if self.done || self.width_dip <= 0.0 || self.height_dip <= 0.0 {
            return;
        }
        if self.shot.width <= 0 || self.shot.height <= 0 {
            return;
        }
        self.x = ((pos_x / f64::from(self.width_dip)) * f64::from(self.shot.width))
            .floor()
            .clamp(0.0, (self.shot.width - 1) as f64) as i32;
        self.y = ((pos_y / f64::from(self.height_dip)) * f64::from(self.shot.height))
            .floor()
            .clamp(0.0, (self.shot.height - 1) as f64) as i32;
        self.redraw(engine);
    }

    pub fn on_pointer_down(
        &mut self,
        engine: &mut UiEngine,
        pos_x: f64,
        pos_y: f64,
        button: PointerButton,
    ) {
        match button {
            PointerButton::Right => self.finish(false),
            PointerButton::Left => {
                self.move_to(engine, pos_x, pos_y);
                self.finish(true);
            }
            PointerButton::Middle | PointerButton::Back => {}
        }
    }

    pub fn on_key_down(&mut self, engine: &mut UiEngine, key: KeyCode, modifiers: Modifiers) {
        if self.done {
            return;
        }
        match key {
            KeyCode::Escape => {
                self.finish(false);
            }
            KeyCode::Enter => {
                self.finish(true);
            }
            KeyCode::Left | KeyCode::Right | KeyCode::Up | KeyCode::Down => {
                let vk = match key {
                    KeyCode::Left => 0x25,
                    KeyCode::Up => 0x26,
                    KeyCode::Right => 0x27,
                    KeyCode::Down => 0x28,
                    _ => 0,
                };
                let (dx, dy) = ColorPick::step(vk, modifiers.contains(Modifiers::SHIFT));
                if (dx != 0 || dy != 0) && self.shot.width > 0 && self.shot.height > 0 {
                    self.x = (self.x + dx).clamp(0, self.shot.width - 1);
                    self.y = (self.y + dy).clamp(0, self.shot.height - 1);
                    self.redraw(engine);
                }
            }
            _ => {}
        }
    }

    pub fn on_focus(&mut self, focused: bool) {
        if focused {
            self.activated = true;
        } else if self.activated {
            self.finish(false);
        }
    }

    pub fn on_resized(&mut self, engine: &mut UiEngine, width: u32, height: u32, scale: f64) {
        self.width_dip = width.max(1) as f32;
        self.height_dip = height.max(1) as f32;
        self.scale = scale;
        if let Some(scene) = engine.scene_mut(SurfaceRole::ColorPickerOverlay) {
            let root = scene.root;
            if let Some(mut st) = scene.nodes.get(root).map(|rn| rn.style.clone()) {
                st.size = Size {
                    width: length(self.width_dip),
                    height: length(self.height_dip),
                };
                scene.set_style(root, st);
            }
        }
        self.redraw(engine);
    }

    pub fn finish(&mut self, pick: bool) {
        if self.done {
            return;
        }
        self.done = true;
        let action = if pick {
            let (r, g, b) = self.current_pixel();
            ColorPickerAction::Picked {
                hex: ColorPick::hex(r, g, b),
                r,
                g,
                b,
                for_design_page: self.for_design_page,
            }
        } else {
            ColorPickerAction::Cancelled {
                for_design_page: self.for_design_page,
            }
        };
        self.events
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(action);
    }

    pub fn take_actions(&self) -> Vec<ColorPickerAction> {
        let mut g = self.events.lock().unwrap_or_else(|e| e.into_inner());
        std::mem::take(&mut *g)
    }

    pub fn loupe_position(&self) -> (i32, i32) {
        let sw = self.shot.width.max(1) as f64;
        let sh = self.shot.height.max(1) as f64;
        let px = ((self.x as f64 + 0.5) / sw * f64::from(self.width_dip)) as i32;
        let py = ((self.y as f64 + 0.5) / sh * f64::from(self.height_dip)) as i32;
        let loupe_w = ColorPick::SPAN * Self::ZOOM + 16;
        let loupe_h = ColorPick::SPAN * Self::ZOOM + 16 + 26;
        let area = Area::new(0, 0, self.width_dip as i32, self.height_dip as i32);
        ColorPick::loupe_at_default(px, py, loupe_w, loupe_h, area)
    }

    pub fn redraw(&self, engine: &mut UiEngine) {
        if self.done {
            return;
        }
        let span = ColorPick::SPAN;
        let mut rgba = vec![0u8; (span * span * 4) as usize];
        let stride = self.shot.width.max(0) as usize * 4;
        for dy in 0..span {
            for dx in 0..span {
                let sx = self.x - ColorPick::REACH + dx;
                let sy = self.y - ColorPick::REACH + dy;
                let out_i = ((dy * span + dx) * 4) as usize;
                if sx >= 0
                    && sy >= 0
                    && sx < self.shot.width
                    && sy < self.shot.height
                    && let Some((r, g, b)) =
                        ColorPick::try_at(&self.shot.bgra, stride, sx as usize, sy as usize)
                {
                    rgba[out_i] = r;
                    rgba[out_i + 1] = g;
                    rgba[out_i + 2] = b;
                    rgba[out_i + 3] = 0xFF;
                } else {
                    rgba[out_i] = 0;
                    rgba[out_i + 1] = 0;
                    rgba[out_i + 2] = 0;
                    rgba[out_i + 3] = 0xFF;
                }
            }
        }
        engine
            .textures
            .insert_rgba_premul(self.zoom_tex, span as u32, span as u32, rgba);

        let (r, g, b) = self.current_pixel();
        let hex = ColorPick::hex(r, g, b);
        let (lx, ly) = self.loupe_position();

        if let Some(scene) = engine.scene_mut(SurfaceRole::ColorPickerOverlay) {
            if let Some(n) = scene.nodes.get_mut(self.swatch_node)
                && let NodeKind::Container { ref mut bg, .. } = n.kind
            {
                *bg = Some(Brush::Solid(Color32::from_argb(255, r, g, b)));
                scene.mark_dirty(self.swatch_node, DirtyFlags::PAINT);
            }
            scene.set_text(self.hex_node, hex);
            if let Some(n) = scene.nodes.get_mut(self.loupe_node) {
                let mut st = n.style.clone();
                st.inset.left = length(lx as f32);
                st.inset.top = length(ly as f32);
                scene.set_style(self.loupe_node, st);
            }
        }
    }

    pub fn release_textures(&self, textures: &mut TextureStore) {
        textures.remove(self.bg_tex);
        textures.remove(self.zoom_tex);
    }
}

fn bgra_to_opaque_rgba(bgra: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(bgra.len());
    for px in bgra.as_chunks::<4>().0 {
        out.push(px[2]);
        out.push(px[1]);
        out.push(px[0]);
        out.push(0xFF);
    }
    out
}

// ─── StreamViewerWindow ──────────────────────────────────────────────────────

/// A picture bigger than this on a side (or total pixel budget) isn't shown: prevents pixel-bomb OOMs.
pub const MAX_STREAM_SIDE: u32 = 2560;
/// 4.19 MP (~16 MB RGBA) cap per decoded frame.
pub const DEFAULT_MAX_STREAM_PIXELS: u64 = 4_194_304;

#[derive(Debug, Clone)]
pub struct DecodedStreamFrame {
    pub width: u32,
    pub height: u32,
    pub rgba_premul: Vec<u8>,
}

/// Validates dimensions before decoding, enforcing `MAX_STREAM_SIDE = 2560`
/// and `DEFAULT_MAX_STREAM_PIXELS = 4_194_304`.
pub fn decode_bounded_jpeg(bytes: &[u8]) -> Result<DecodedStreamFrame, String> {
    if bytes.is_empty() {
        return Err("empty frame".to_string());
    }
    let reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|e| format!("invalid image header: {e}"))?;
    let (w, h) = reader
        .into_dimensions()
        .map_err(|e| format!("unreadable image dimensions: {e}"))?;
    if w == 0 || h == 0 || w > MAX_STREAM_SIDE || h > MAX_STREAM_SIDE {
        return Err(format!("image dimensions {w}x{h} exceed max side {MAX_STREAM_SIDE}"));
    }
    let pixels = u64::from(w) * u64::from(h);
    if pixels > DEFAULT_MAX_STREAM_PIXELS {
        return Err(format!(
            "image pixel count {pixels} exceeds cap {DEFAULT_MAX_STREAM_PIXELS}"
        ));
    }

    let reader2 = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|e| format!("invalid image header: {e}"))?;
    let dyn_img = reader2
        .decode()
        .map_err(|e| format!("image decode failed: {e}"))?;
    let rgba = dyn_img.to_rgba8();
    let (dw, dh) = rgba.dimensions();
    if dw == 0
        || dh == 0
        || dw > MAX_STREAM_SIDE
        || dh > MAX_STREAM_SIDE
        || u64::from(dw) * u64::from(dh) > DEFAULT_MAX_STREAM_PIXELS
    {
        return Err("decoded dimensions exceed safety limits".to_string());
    }
    let raw = rgba.into_raw();
    let mut premul = Vec::with_capacity(raw.len());
    for px in raw.as_chunks::<4>().0 {
        let a = px[3] as u16;
        if a == 255 {
            premul.extend_from_slice(px);
        } else if a == 0 {
            premul.extend_from_slice(&[0, 0, 0, 0]);
        } else {
            premul.push(((px[0] as u16 * a + 127) / 255) as u8);
            premul.push(((px[1] as u16 * a + 127) / 255) as u8);
            premul.push(((px[2] as u16 * a + 127) / 255) as u8);
            premul.push(px[3]);
        }
    }
    Ok(DecodedStreamFrame {
        width: dw,
        height: dh,
        rgba_premul: premul,
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StreamViewerAction {
    ToggleFullscreen(bool),
    BeginMoveDrag,
    Close,
}

#[derive(Debug, Clone)]
enum StreamViewerInternal {
    FullscreenClick,
    CloseClick,
    BarDown(f64, f64),
    StageDown(f64, f64),
}

pub struct StreamViewerWindow {
    pub title: String,
    pub fullscreen: bool,
    pub got_frame: bool,
    pub frame_tex: Option<TextureId>,
    pub frame_size: Option<(u32, u32)>,
    pub window_size: (u32, u32),
    pub decoding: Arc<AtomicBool>,
    pub dropped_frames: usize,
    decoded_slot: Arc<Mutex<Option<DecodedStreamFrame>>>,
    ended: Arc<AtomicBool>,
    reconnecting: AtomicBool,
    bar_node: NodeId,
    state_banner: NodeId,
    state_node: NodeId,
    rate_node: NodeId,
    picture_node: NodeId,
    frames_in_window: u32,
    rate_since_s: f64,
    last_click_s: f64,
    last_click_pos: (f64, f64),
    internal_events: Arc<Mutex<Vec<StreamViewerInternal>>>,
    pending_actions: Vec<StreamViewerAction>,
}

#[derive(Clone)]
struct HoverPillBg {
    rest: Option<Brush>,
    hover: Option<Brush>,
    hover_opacity: f32,
    radii: [f32; 4],
    over: Arc<AtomicBool>,
}

impl CustomControl for HoverPillBg {
    fn measure(
        &self,
        known: taffy::Size<Option<f32>>,
        _available: taffy::Size<AvailableSpace>,
        _text: &mut TextEngine,
    ) -> taffy::Size<f32> {
        taffy::Size {
            width: known.width.unwrap_or(0.0),
            height: known.height.unwrap_or(0.0),
        }
    }

    fn paint(&self, bounds: Rect, list: &mut DisplayList, _text: &mut TextEngine) {
        let is_over = self.over.load(Ordering::Acquire);
        let brush = if is_over {
            self.hover.clone().or_else(|| self.rest.clone())
        } else {
            self.rest.clone()
        };
        let Some(b) = brush else {
            return;
        };
        let opacity = if is_over && self.hover_opacity < 0.999 {
            self.hover_opacity
        } else {
            1.0
        };
        if opacity < 0.999 {
            list.push(DisplayCommand::PushLayer {
                opacity,
                transform: Affine2D::IDENTITY,
            });
        }
        list.push(DisplayCommand::FillRoundedRect {
            rect: bounds,
            radii: self.radii,
            brush: b,
            shadow: None,
        });
        if opacity < 0.999 {
            list.push(DisplayCommand::PopLayer);
        }
    }
}

impl StreamViewerWindow {
    pub fn build(
        engine: &mut UiEngine,
        friend: &str,
        face_fill: Color32,
        now_s: f64,
    ) -> Self {
        let title = format!("{friend}'s screen");
        let internal_events = Arc::new(Mutex::new(Vec::new()));

        let (bar_node, state_banner, state_node, rate_node, picture_node) = {
            let surf = engine
                .surfaces
                .get_mut(&SurfaceRole::StreamViewer)
                .expect("StreamViewer surface must exist");
            let scene = &mut surf.scene;
            let root = scene.root;
            clear_children(scene, root);
            if let Some(mut st) = scene.nodes.get(root).map(|rn| rn.style.clone()) {
                st.flex_direction = FlexDirection::Column;
                st.size = Size {
                    width: percent(1.0),
                    height: percent(1.0),
                };
                scene.set_style(root, st);
            }
            if let Some(rn) = scene.nodes.get_mut(root) {
                rn.kind = NodeKind::Container {
                    bg: Some(Brush::Solid(Color32(0xFF10_1012))),
                    border: None,
                    radii: [0.0; 4],
                    shadow: None,
                };
            }

            let bar_node = scene.add_node(
                root,
                Style {
                    flex_direction: FlexDirection::Row,
                    align_items: AlignItems::CENTER,
                    justify_content: JustifyContent::SPACE_BETWEEN,
                    size: Size {
                        width: percent(1.0),
                        height: length(44.0),
                    },
                    flex_shrink: 0.0,
                    ..Default::default()
                },
                NodeKind::Container {
                    bg: Some(Brush::Solid(Color32(0xFF18_181A))),
                    border: None,
                    radii: [0.0; 4],
                    shadow: None,
                },
            );
            let ev_bar = Arc::clone(&internal_events);
            if let Some(n) = scene.nodes.get_mut(bar_node) {
                n.handlers.on_pointer_down = Some(Arc::new(move |_, ev| {
                    if ev.button == Some(PointerButton::Left) {
                        ev.handled = true;
                        ev_bar
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .push(StreamViewerInternal::BarDown(f64::from(ev.x), f64::from(ev.y)));
                    }
                }));
            }

            let who = scene.add_node(
                bar_node,
                Style {
                    flex_direction: FlexDirection::Row,
                    align_items: AlignItems::CENTER,
                    margin: taffy::Rect {
                        left: length(12.0),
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
            if let Some(n) = scene.nodes.get_mut(who) {
                n.handlers.transparent_to_hit = true;
            }
            let avatar = scene.add_node(
                who,
                Style {
                    size: Size {
                        width: length(26.0),
                        height: length(26.0),
                    },
                    justify_content: JustifyContent::CENTER,
                    align_items: AlignItems::CENTER,
                    ..Default::default()
                },
                NodeKind::Container {
                    bg: Some(Brush::Solid(face_fill)),
                    border: None,
                    radii: [13.0; 4],
                    shadow: None,
                },
            );
            let av_txt = scene.add_node(
                avatar,
                Style::default(),
                NodeKind::Text(Box::new(TextNodeData::new(
                    initials_of(friend),
                    TextStyle {
                        font_family: "sans".to_string(),
                        font_size: 9.9,
                        weight: 600,
                        color: Look::ink_on_color(face_fill),
                        ..TextStyle::default()
                    },
                ))),
            );
            let title_node = scene.add_node(
                who,
                Style {
                    margin: taffy::Rect {
                        left: length(10.0),
                        top: length(0.0),
                        right: length(10.0),
                        bottom: length(0.0),
                    },
                    ..Default::default()
                },
                NodeKind::Text(Box::new(TextNodeData::new(
                    title.clone(),
                    TextStyle {
                        font_family: "sans".to_string(),
                        font_size: 13.0,
                        weight: 600,
                        color: Color32::WHITE,
                        ..TextStyle::default()
                    },
                ))),
            );
            let live_pill = scene.add_node(
                who,
                Style {
                    padding: taffy::Rect {
                        left: length(6.0),
                        top: length(1.0),
                        right: length(6.0),
                        bottom: length(2.0),
                    },
                    justify_content: JustifyContent::CENTER,
                    align_items: AlignItems::CENTER,
                    ..Default::default()
                },
                NodeKind::Container {
                    bg: Some(Brush::Solid(Color32(0xFFFF_453A))),
                    border: None,
                    radii: [4.0; 4],
                    shadow: None,
                },
            );
            let live_txt = scene.add_node(
                live_pill,
                Style::default(),
                NodeKind::Text(Box::new(TextNodeData::new(
                    "LIVE",
                    TextStyle {
                        font_family: "sans".to_string(),
                        font_size: 11.0,
                        weight: 700,
                        color: Color32::WHITE,
                        ..TextStyle::default()
                    },
                ))),
            );
            let rate_node = scene.add_node(
                who,
                Style {
                    margin: taffy::Rect {
                        left: length(10.0),
                        top: length(0.0),
                        right: length(0.0),
                        bottom: length(0.0),
                    },
                    ..Default::default()
                },
                NodeKind::Text(Box::new(TextNodeData::new(
                    "",
                    TextStyle {
                        font_family: "sans".to_string(),
                        font_size: 11.0,
                        color: Color32(0x66FF_FFFF),
                        ..TextStyle::default()
                    },
                ))),
            );
            for nid in [avatar, av_txt, title_node, live_pill, live_txt, rate_node] {
                if let Some(n) = scene.nodes.get_mut(nid) {
                    n.handlers.transparent_to_hit = true;
                }
            }

            let buttons = scene.add_node(
                bar_node,
                Style {
                    flex_direction: FlexDirection::Row,
                    align_items: AlignItems::CENTER,
                    margin: taffy::Rect {
                        left: length(0.0),
                        top: length(0.0),
                        right: length(6.0),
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
            let add_bar_btn = |sc: &mut Scene, glyph: char, tip: &str, ev_val: StreamViewerInternal| {
                let over = Arc::new(AtomicBool::new(false));
                let bg = HoverPillBg {
                    rest: None,
                    hover: Some(Brush::Solid(Color32(0x14FF_FFFF))),
                    hover_opacity: 1.0,
                    radii: [6.0; 4],
                    over: Arc::clone(&over),
                };
                let btn = sc.add_node(
                    buttons,
                    Style {
                        size: Size {
                            width: length(34.0),
                            height: length(30.0),
                        },
                        justify_content: JustifyContent::CENTER,
                        align_items: AlignItems::CENTER,
                        margin: taffy::Rect {
                            left: length(2.0),
                            top: length(0.0),
                            right: length(0.0),
                            bottom: length(0.0),
                        },
                        ..Default::default()
                    },
                    NodeKind::Custom(Box::new(bg)),
                );
                let ic = sc.add_node(
                    btn,
                    Style::default(),
                    NodeKind::Icon {
                        codepoint: glyph,
                        size: 12.0,
                        color: Color32::WHITE,
                    },
                );
                if let Some(n) = sc.nodes.get_mut(ic) {
                    n.handlers.transparent_to_hit = true;
                }
                sc.set_tooltip(btn, Some(tip));
                let q = Arc::clone(&internal_events);
                let o_enter = Arc::clone(&over);
                let o_exit = Arc::clone(&over);
                if let Some(n) = sc.nodes.get_mut(btn) {
                    n.cursor = CursorKind::Pointer;
                    n.handlers.on_pointer_enter = Some(Arc::new(move |_| {
                        o_enter.store(true, Ordering::Release);
                    }));
                    n.handlers.on_pointer_exit = Some(Arc::new(move |_| {
                        o_exit.store(false, Ordering::Release);
                    }));
                    n.handlers.on_pointer_down = Some(Arc::new(|_, ev| {
                        ev.handled = true;
                    }));
                    n.handlers.on_click = Some(Arc::new(move |_, ev| {
                        ev.handled = true;
                        q.lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .push(ev_val.clone());
                    }));
                }
            };
            add_bar_btn(scene, '\u{E740}', "Full screen (double-click)", StreamViewerInternal::FullscreenClick);
            add_bar_btn(scene, '\u{E711}', "Stop watching (Esc)", StreamViewerInternal::CloseClick);

            let stage = scene.add_node(
                root,
                Style {
                    flex_grow: 1.0,
                    size: Size {
                        width: percent(1.0),
                        height: percent(1.0),
                    },
                    justify_content: JustifyContent::CENTER,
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
            let ev_stg = Arc::clone(&internal_events);
            if let Some(n) = scene.nodes.get_mut(stage) {
                n.handlers.on_pointer_down = Some(Arc::new(move |_, ev| {
                    if ev.button == Some(PointerButton::Left) {
                        ev.handled = true;
                        ev_stg
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .push(StreamViewerInternal::StageDown(
                                f64::from(ev.x),
                                f64::from(ev.y),
                            ));
                    }
                }));
            }

            let picture_node = scene.add_node(
                stage,
                Style {
                    position: Position::Absolute,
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
            if let Some(n) = scene.nodes.get_mut(picture_node) {
                n.handlers.transparent_to_hit = true;
            }

            let state_banner = scene.add_node(
                stage,
                Style {
                    position: Position::Absolute,
                    padding: taffy::Rect {
                        left: length(14.0),
                        top: length(8.0),
                        right: length(14.0),
                        bottom: length(8.0),
                    },
                    justify_content: JustifyContent::CENTER,
                    align_items: AlignItems::CENTER,
                    ..Default::default()
                },
                NodeKind::Container {
                    bg: Some(Brush::Solid(Color32(0xCC10_1012))),
                    border: None,
                    radii: [10.0; 4],
                    shadow: None,
                },
            );
            if let Some(n) = scene.nodes.get_mut(state_banner) {
                n.handlers.transparent_to_hit = true;
            }

            let state_node = scene.add_node(
                state_banner,
                Style::default(),
                NodeKind::Text(Box::new(TextNodeData::new(
                    format!("Connecting to {friend}…"),
                    TextStyle {
                        font_family: "sans".to_string(),
                        font_size: 15.0,
                        color: Color32(0xCCFF_FFFF),
                        ..TextStyle::default()
                    },
                ))),
            );
            if let Some(n) = scene.nodes.get_mut(state_node) {
                n.handlers.transparent_to_hit = true;
            }

            (bar_node, state_banner, state_node, rate_node, picture_node)
        };

        Self {
            title,
            fullscreen: false,
            got_frame: false,
            frame_tex: None,
            frame_size: None,
            window_size: (1100, 700),
            decoding: Arc::new(AtomicBool::new(false)),
            dropped_frames: 0,
            decoded_slot: Arc::new(Mutex::new(None)),
            ended: Arc::new(AtomicBool::new(false)),
            reconnecting: AtomicBool::new(false),
            bar_node,
            state_banner,
            state_node,
            rate_node,
            picture_node,
            frames_in_window: 0,
            rate_since_s: now_s,
            last_click_s: -10.0,
            last_click_pos: (0.0, 0.0),
            internal_events,
            pending_actions: Vec::new(),
        }
    }

    /// Queues a JPEG frame for background decode; skips if another decode is already in flight.
    pub fn submit_frame_async(
        &mut self,
        jpeg: Vec<u8>,
        rt: Option<&tokio::runtime::Handle>,
        dispatcher: Arc<dyn UiDispatcher>,
    ) -> bool {
        if self.ended.load(Ordering::Acquire) {
            return false;
        }
        if self
            .decoding
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
        {
            self.dropped_frames += 1;
            return false;
        }
        let decoding = Arc::clone(&self.decoding);
        let slot = Arc::clone(&self.decoded_slot);
        let ended = Arc::clone(&self.ended);
        let task = move || {
            if !ended.load(Ordering::Acquire)
                && let Ok(frame) = decode_bounded_jpeg(&jpeg)
                && !ended.load(Ordering::Acquire)
            {
                *slot.lock().unwrap_or_else(|e| e.into_inner()) = Some(frame);
                dispatcher.post(Box::new(|| {}));
            }
            decoding.store(false, Ordering::Release);
        };
        if let Some(handle) = rt {
            handle.spawn_blocking(task);
        } else {
            task();
        }
        true
    }

    pub fn submit_frame_sync(
        &mut self,
        jpeg: &[u8],
        engine: &mut UiEngine,
        now_s: f64,
    ) -> Result<(), String> {
        if self
            .decoding
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
        {
            self.dropped_frames += 1;
            return Err("decoder busy".to_string());
        }
        let res = decode_bounded_jpeg(jpeg);
        self.decoding.store(false, Ordering::Release);
        let frame = res?;
        self.apply_decoded_frame(frame, engine, now_s);
        Ok(())
    }

    fn apply_decoded_frame(
        &mut self,
        frame: DecodedStreamFrame,
        engine: &mut UiEngine,
        now_s: f64,
    ) {
        if self.ended.load(Ordering::Acquire) {
            return;
        }
        let tex_id = match self.frame_tex {
            Some(id) => id,
            None => {
                let id = alloc_texture_id();
                self.frame_tex = Some(id);
                id
            }
        };
        engine
            .textures
            .insert_rgba_premul(tex_id, frame.width, frame.height, frame.rgba_premul);
        self.frame_size = Some((frame.width, frame.height));
        self.got_frame = true;
        self.frames_in_window += 1;

        let span = now_s - self.rate_since_s;
        let rate_str = if span >= 2.0 {
            let fps = (f64::from(self.frames_in_window) / span).round() as u32;
            self.frames_in_window = 0;
            self.rate_since_s = now_s;
            Some(format!("{fps} fps · {}×{}", frame.width, frame.height))
        } else {
            None
        };

        let was_reconnecting = self.reconnecting.swap(false, Ordering::AcqRel);
        let (fit_w, fit_h) = self.fit_dimensions(frame.width, frame.height);
        if let Some(scene) = engine.scene_mut(SurfaceRole::StreamViewer) {
            scene.set_visible(self.state_banner, false);
            scene.set_visible(self.state_node, false);
            scene.set_visible(self.picture_node, true);
            scene.set_transform(self.picture_node, NodeTransform::default());
            if let Some(mut st) = scene.nodes.get(self.picture_node).map(|n| n.style.clone()) {
                st.size = Size {
                    width: length(fit_w),
                    height: length(fit_h),
                };
                scene.set_style(self.picture_node, st);
            }
            if let Some(n) = scene.nodes.get_mut(self.picture_node) {
                n.kind = NodeKind::Image(ImageNodeData {
                    texture: tex_id,
                    intrinsic_size: [frame.width as f32, frame.height as f32],
                    uv: Rect::new(0.0, 0.0, 1.0, 1.0),
                    tint: Color32::WHITE,
                    filter: TextureFilter::Linear,
                    radii: [0.0; 4],
                });
                scene.mark_dirty(self.picture_node, DirtyFlags::LAYOUT | DirtyFlags::PAINT);
            }
            if let Some(rt_text) = rate_str {
                scene.set_text(self.rate_node, rt_text);
            } else if was_reconnecting {
                scene.set_text(self.rate_node, "");
            }
        }
    }

    fn fit_dimensions(&self, fw: u32, fh: u32) -> (f32, f32) {
        let avail_w = self.window_size.0.max(1) as f32;
        let avail_h = (self.window_size.1.saturating_sub(44)).max(1) as f32;
        let s = (avail_w / fw.max(1) as f32).min(avail_h / fh.max(1) as f32);
        ((fw as f32 * s).max(1.0), (fh as f32 * s).max(1.0))
    }

    pub fn is_reconnecting(&self) -> bool {
        self.reconnecting.load(Ordering::Acquire)
    }

    /// Connection dropped unexpectedly: show a reconnecting banner over the last frame (`StreamWindows.cs`).
    pub fn reconnecting(&self, engine: &mut UiEngine, why: &str) {
        if self.ended.load(Ordering::Acquire) {
            return;
        }
        self.reconnecting.store(true, Ordering::Release);
        if let Some(scene) = engine.scene_mut(SurfaceRole::StreamViewer) {
            scene.set_text(self.state_node, why);
            scene.set_visible(self.state_banner, true);
            scene.set_visible(self.state_node, true);
            if self.got_frame {
                scene.set_transform(
                    self.picture_node,
                    NodeTransform {
                        opacity: 0.45,
                        ..Default::default()
                    },
                );
            }
            scene.set_text(self.rate_node, "Reconnecting…");
        }
    }

    pub fn ended(&self, engine: &mut UiEngine, why: &str) {
        self.reconnecting.store(false, Ordering::Release);
        self.ended.store(true, Ordering::Release);
        if let Some(scene) = engine.scene_mut(SurfaceRole::StreamViewer) {
            scene.set_text(self.state_node, why);
            scene.set_visible(self.state_banner, true);
            scene.set_visible(self.state_node, true);
            scene.set_transform(
                self.picture_node,
                NodeTransform {
                    opacity: 0.25,
                    ..Default::default()
                },
            );
            scene.set_text(self.rate_node, "");
        }
    }

    pub fn toggle_fullscreen(&mut self) {
        self.fullscreen = !self.fullscreen;
        self.pending_actions
            .push(StreamViewerAction::ToggleFullscreen(self.fullscreen));
    }

    pub fn on_key_down(&mut self, key: KeyCode) {
        match key {
            KeyCode::F11 => self.toggle_fullscreen(),
            KeyCode::Escape => {
                if self.fullscreen {
                    self.toggle_fullscreen();
                } else {
                    self.pending_actions.push(StreamViewerAction::Close);
                }
            }
            _ => {}
        }
    }

    pub fn on_resized(&mut self, engine: &mut UiEngine, width: u32, height: u32) {
        self.window_size = (width.max(1), height.max(1));
        if let Some((fw, fh)) = self.frame_size {
            let (fit_w, fit_h) = self.fit_dimensions(fw, fh);
            if let Some(scene) = engine.scene_mut(SurfaceRole::StreamViewer)
                && let Some(n) = scene.nodes.get_mut(self.picture_node)
            {
                let mut st = n.style.clone();
                st.size = Size {
                    width: length(fit_w),
                    height: length(fit_h),
                };
                scene.set_style(self.picture_node, st);
            }
        }
    }

    pub fn step(&mut self, engine: &mut UiEngine, now_s: f64) -> Vec<StreamViewerAction> {
        let decoded = self
            .decoded_slot
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
        if let Some(frame) = decoded {
            self.apply_decoded_frame(frame, engine, now_s);
        }

        let evs: Vec<StreamViewerInternal> = {
            let mut g = self
                .internal_events
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            std::mem::take(&mut *g)
        };
        for ev in evs {
            match ev {
                StreamViewerInternal::FullscreenClick => self.toggle_fullscreen(),
                StreamViewerInternal::CloseClick => {
                    self.pending_actions.push(StreamViewerAction::Close);
                }
                StreamViewerInternal::BarDown(x, y) => {
                    let is_dbl = (now_s - self.last_click_s) <= 0.40
                        && (x - self.last_click_pos.0).abs() <= 6.0
                        && (y - self.last_click_pos.1).abs() <= 6.0;
                    self.last_click_s = now_s;
                    self.last_click_pos = (x, y);
                    if is_dbl {
                        self.toggle_fullscreen();
                    } else if !self.fullscreen {
                        self.pending_actions.push(StreamViewerAction::BeginMoveDrag);
                    }
                }
                StreamViewerInternal::StageDown(x, y) => {
                    let is_dbl = (now_s - self.last_click_s) <= 0.40
                        && (x - self.last_click_pos.0).abs() <= 6.0
                        && (y - self.last_click_pos.1).abs() <= 6.0;
                    self.last_click_s = now_s;
                    self.last_click_pos = (x, y);
                    if is_dbl {
                        self.toggle_fullscreen();
                    }
                }
            }
        }
        let _ = self.bar_node;
        std::mem::take(&mut self.pending_actions)
    }

    pub fn release_textures(&mut self, textures: &mut TextureStore) {
        if let Some(id) = self.frame_tex.take() {
            textures.remove(id);
        }
    }
}

// ─── StreamBadgeWindow ───────────────────────────────────────────────────────

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StreamBadgeAction {
    StopStream,
}

pub struct StreamBadgeWindow {
    pub viewer_text: String,
    pub reconnecting: bool,
    pub tooltip_text: String,
    reconnect_dot_node: NodeId,
    who_node: NodeId,
    events: Arc<Mutex<Vec<StreamBadgeAction>>>,
}

impl StreamBadgeWindow {
    pub fn build(engine: &mut UiEngine, names: &[String]) -> Self {
        Self::build_with_reconnecting(engine, names, false)
    }

    pub fn build_with_reconnecting(
        engine: &mut UiEngine,
        names: &[String],
        reconnecting: bool,
    ) -> Self {
        let events = Arc::new(Mutex::new(Vec::new()));
        let viewer_text = format_viewers_text_with_reconnecting(names, reconnecting);
        let tooltip_text = format_badge_tooltip(names, reconnecting);
        let theme = HubTheme::from_look(Look::from_design(
            holm_core::design::Designs::built_in()[0].clone(),
        ));

        let (reconnect_dot_node, who_node) = {
            let surf = engine
                .surfaces
                .get_mut(&SurfaceRole::StreamBadge)
                .expect("StreamBadge surface must exist");
            let scene = &mut surf.scene;
            let root = scene.root;
            clear_children(scene, root);
            if let Some(rn) = scene.nodes.get_mut(root) {
                let mut st = rn.style.clone();
                st.justify_content = JustifyContent::CENTER;
                st.align_items = AlignItems::CENTER;
                scene.set_style(root, st);
            }

            let outer = scene.add_node(
                root,
                Style {
                    flex_direction: FlexDirection::Row,
                    align_items: AlignItems::CENTER,
                    padding: taffy::Rect {
                        left: length(6.0),
                        top: length(5.0),
                        right: length(6.0),
                        bottom: length(5.0),
                    },
                    ..Default::default()
                },
                NodeKind::Container {
                    bg: Some(Brush::Solid(Color32(0xF214_1416))),
                    border: Some(BorderStyle {
                        brush: Brush::Solid(Color32(0x66FF_453A)),
                        width: 1.0,
                    }),
                    radii: [16.0; 4],
                    shadow: None,
                },
            );

            let live_pill = scene.add_node(
                outer,
                Style {
                    padding: taffy::Rect {
                        left: length(7.0),
                        top: length(2.0),
                        right: length(7.0),
                        bottom: length(3.0),
                    },
                    justify_content: JustifyContent::CENTER,
                    align_items: AlignItems::CENTER,
                    ..Default::default()
                },
                NodeKind::Container {
                    bg: Some(Brush::Solid(Color32(0xFFFF_453A))),
                    border: None,
                    radii: [5.0; 4],
                    shadow: None,
                },
            );
            scene.add_node(
                live_pill,
                Style::default(),
                NodeKind::Text(Box::new(TextNodeData::new(
                    "● LIVE",
                    TextStyle {
                        font_family: "sans".to_string(),
                        font_size: 11.0,
                        weight: 700,
                        color: Color32::WHITE,
                        ..TextStyle::default()
                    },
                ))),
            );

            let reconnect_dot_node = scene.add_node(
                outer,
                Style {
                    size: Size {
                        width: length(6.0),
                        height: length(6.0),
                    },
                    margin: taffy::Rect {
                        left: length(7.0),
                        top: length(0.0),
                        right: length(0.0),
                        bottom: length(0.0),
                    },
                    display: if reconnecting {
                        Display::Flex
                    } else {
                        Display::None
                    },
                    ..Default::default()
                },
                NodeKind::Container {
                    bg: Some(Brush::Solid(Color32(0xFFFF_9F0A))),
                    border: None,
                    radii: [3.0; 4],
                    shadow: None,
                },
            );

            let who_node = scene.add_node(
                outer,
                Style {
                    margin: taffy::Rect {
                        left: length(8.0),
                        top: length(0.0),
                        right: length(10.0),
                        bottom: length(0.0),
                    },
                    ..Default::default()
                },
                NodeKind::Text(Box::new(TextNodeData::new(
                    viewer_text.clone(),
                    TextStyle {
                        font_family: "sans".to_string(),
                        font_size: 12.0,
                        color: Color32::WHITE,
                        ..TextStyle::default()
                    },
                ))),
            );

            let stop_over = Arc::new(AtomicBool::new(false));
            let stop_bg = HoverPillBg {
                rest: Some(theme.selected.clone()),
                hover: Some(theme.selected),
                hover_opacity: 0.82,
                radii: [10.0; 4],
                over: Arc::clone(&stop_over),
            };
            let stop_btn = scene.add_node(
                outer,
                Style {
                    padding: taffy::Rect {
                        left: length(10.0),
                        top: length(2.0),
                        right: length(10.0),
                        bottom: length(3.0),
                    },
                    justify_content: JustifyContent::CENTER,
                    align_items: AlignItems::CENTER,
                    ..Default::default()
                },
                NodeKind::Custom(Box::new(stop_bg)),
            );
            let stop_txt = scene.add_node(
                stop_btn,
                Style::default(),
                NodeKind::Text(Box::new(TextNodeData::new(
                    "Stop",
                    TextStyle {
                        font_family: "sans".to_string(),
                        font_size: 12.0,
                        weight: 600,
                        color: Color32::WHITE,
                        ..TextStyle::default()
                    },
                ))),
            );
            if let Some(n) = scene.nodes.get_mut(stop_txt) {
                n.handlers.transparent_to_hit = true;
            }
            let ev_stop = Arc::clone(&events);
            let s_enter = Arc::clone(&stop_over);
            let s_exit = Arc::clone(&stop_over);
            if let Some(n) = scene.nodes.get_mut(stop_btn) {
                n.cursor = CursorKind::Pointer;
                n.handlers.on_pointer_enter = Some(Arc::new(move |_| {
                    s_enter.store(true, Ordering::Release);
                }));
                n.handlers.on_pointer_exit = Some(Arc::new(move |_| {
                    s_exit.store(false, Ordering::Release);
                }));
                n.handlers.on_click = Some(Arc::new(move |_, ev| {
                    ev.handled = true;
                    ev_stop
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .push(StreamBadgeAction::StopStream);
                }));
            }
            // The whole badge names who watches (C# `ShowViewers`).
            scene.set_tooltip(root, Some(&tooltip_text));

            (reconnect_dot_node, who_node)
        };

        Self {
            viewer_text,
            reconnecting,
            tooltip_text,
            reconnect_dot_node,
            who_node,
            events,
        }
    }

    pub fn show_viewers(&mut self, engine: &mut UiEngine, names: &[String]) {
        self.show_viewers_with_reconnecting(engine, names, false);
    }

    pub fn show_viewers_with_reconnecting(
        &mut self,
        engine: &mut UiEngine,
        names: &[String],
        reconnecting: bool,
    ) {
        let text = format_viewers_text_with_reconnecting(names, reconnecting);
        let tooltip = format_badge_tooltip(names, reconnecting);
        if self.viewer_text == text
            && self.reconnecting == reconnecting
            && self.tooltip_text == tooltip
        {
            return;
        }
        self.viewer_text = text.clone();
        self.reconnecting = reconnecting;
        self.tooltip_text = tooltip;
        if let Some(scene) = engine.scene_mut(SurfaceRole::StreamBadge) {
            scene.set_text(self.who_node, text);
            scene.set_visible(self.reconnect_dot_node, reconnecting);
            let root = scene.root;
            scene.set_tooltip(root, Some(&self.tooltip_text));
        }
    }

    pub fn take_actions(&self) -> Vec<StreamBadgeAction> {
        let mut g = self.events.lock().unwrap_or_else(|e| e.into_inner());
        std::mem::take(&mut *g)
    }
}

pub fn format_viewers_text(names: &[String]) -> String {
    format_viewers_text_with_reconnecting(names, false)
}

pub fn format_viewers_text_with_reconnecting(names: &[String], reconnecting: bool) -> String {
    match names.len() {
        0 => {
            if reconnecting {
                "Reconnecting…".to_string()
            } else {
                "Waiting for viewers…".to_string()
            }
        }
        1 => format!("{} is watching", names[0]),
        n => format!("{n} watching"),
    }
}

pub fn format_badge_tooltip(names: &[String], reconnecting: bool) -> String {
    if names.is_empty() {
        format_viewers_text_with_reconnecting(names, reconnecting)
    } else if reconnecting {
        format!("{} · Reconnecting…", names.join(", "))
    } else {
        names.join(", ")
    }
}

/// Computes `StreamBadge` physical window position centered horizontally under the notch
/// (`notch_bottom + 6px` / `40` DIPs below notch top, clamped to `monitor.work_area_px`).
pub fn compute_badge_position(
    mon: &ScreenMonitorInfo,
    notch_center_x_px: i32,
    notch_h: f64,
    notch_scale: f64,
    dev_top: i32,
    badge_w_dip: u32,
    badge_h_dip: u32,
) -> (i32, i32) {
    let s = mon.scale.max(0.5);
    let badge_w_px = (f64::from(badge_w_dip) * s).round() as i32;
    let badge_h_px = (f64::from(badge_h_dip) * s).round() as i32;
    let min_x = mon.work_area_px.x;
    let max_x = (mon.work_area_px.x + mon.work_area_px.width - badge_w_px).max(min_x);
    let x = (notch_center_x_px - badge_w_px / 2).clamp(min_x, max_x);

    let offset_dip = (notch_h * notch_scale + 6.0).max(40.0);
    let raw_y = mon.bounds_px.y + dev_top + (offset_dip * s).round() as i32;
    let min_y = mon.work_area_px.y;
    let max_y = (mon.work_area_px.y + mon.work_area_px.height - badge_h_px).max(min_y);
    let y = raw_y.clamp(min_y, max_y);
    (x, y)
}

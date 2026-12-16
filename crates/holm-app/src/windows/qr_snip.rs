//! Full-screen QR region snipping overlay for adding 2FA codes (`Holm.App/QrSnipWindow.cs`).
//!
//! Shares [`SurfaceRole::ColorPickerOverlay`] mutually exclusively with `ColorPickerWindow`,
//! capturing the desktop, dimming unselected areas, letting the user drag a rectangle across
//! any QR code on screen, cropping BGRA pixels, and decoding via [`crate::qr::decode_bgra`].

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use holm_core::totp::{TotpEntry, TotpParser};
use holm_platform::ScreenImage;
use holm_ui::display_list::{Brush, Color32, Rect, TextureFilter, TextureId};
use holm_ui::{
    BorderStyle, CursorKind, DirtyFlags, ImageNodeData, KeyCode, NodeId, NodeKind, PointerButton,
    Scene, SurfaceRole, TextNodeData, TextStyle, TextureStore, UiEngine,
};
use taffy::prelude::*;

use super::notch::language::tr;

static NEXT_QR_TEX_ID: AtomicU64 = AtomicU64::new(0x0080_0000_0001);

fn alloc_qr_texture_id() -> TextureId {
    TextureId(NEXT_QR_TEX_ID.fetch_add(1, Ordering::Relaxed))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QrSnipResult {
    Cancelled,
    NoQrFound,
    InvalidQr { payload: String },
    Decoded { payload: String, entries: Vec<TotpEntry> },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QrSnipAction {
    Completed(QrSnipResult),
}

pub struct QrSnipWindow {
    pub shot: ScreenImage,
    pub bg_tex: TextureId,
    pub width_dip: f32,
    pub height_dip: f32,
    pub scale: f64,
    pub dragging: bool,
    pub start_dip: (f32, f32),
    pub current_dip: (f32, f32),
    pub activated: bool,
    pub done: bool,
    dim_top: NodeId,
    dim_bottom: NodeId,
    dim_left: NodeId,
    dim_right: NodeId,
    selection_box: NodeId,
    hint_txt: NodeId,
    events: Arc<Mutex<Vec<QrSnipAction>>>,
}

impl QrSnipWindow {
    pub const MIN_SELECT_DIP: f32 = 12.0;

    pub fn build(
        engine: &mut UiEngine,
        shot: ScreenImage,
        width: u32,
        height: u32,
        scale: f64,
    ) -> Self {
        let w = width.max(1) as f32;
        let h = height.max(1) as f32;

        let bg_tex = alloc_qr_texture_id();
        let sw = shot.width.max(1);
        let sh = shot.height.max(1);
        let bg_rgba = if shot.width > 0 && shot.height > 0 && !shot.bgra.is_empty() {
            bgra_to_opaque_rgba(&shot.bgra)
        } else {
            vec![0, 0, 0, 255]
        };
        engine
            .textures
            .insert_rgba_premul(bg_tex, sw as u32, sh as u32, bg_rgba);

        let (dim_top, dim_bottom, dim_left, dim_right, selection_box, hint_txt) = {
            let scene = engine
                .scene_mut(SurfaceRole::ColorPickerOverlay)
                .expect("ColorPickerOverlay surface must exist before QrSnipWindow::build");
            let root = scene.root;
            if let Some(n) = scene.nodes.get_mut(root) {
                n.style.size = Size {
                    width: length(w),
                    height: length(h),
                };
                n.cursor = CursorKind::Crosshair;
            }

            let bg_img = scene.add_node(
                root,
                Style {
                    position: Position::Absolute,
                    inset: taffy::Rect {
                        left: length(0.0),
                        top: length(0.0),
                        right: length(0.0),
                        bottom: length(0.0),
                    },
                    size: Size {
                        width: percent(1.0),
                        height: percent(1.0),
                    },
                    ..Default::default()
                },
                NodeKind::Image(ImageNodeData {
                    texture: bg_tex,
                    intrinsic_size: [sw as f32, sh as f32],
                    uv: Rect::new(0.0, 0.0, 1.0, 1.0),
                    tint: Color32::WHITE,
                    filter: TextureFilter::Linear,
                    radii: [0.0; 4],
                }),
            );
            if let Some(n) = scene.nodes.get_mut(bg_img) {
                n.handlers.transparent_to_hit = true;
            }

            let dim_color = Some(Brush::Solid(Color32(0x7A00_0000)));
            let add_dim = |scene: &mut Scene| -> NodeId {
                let id = scene.add_node(
                    root,
                    Style {
                        position: Position::Absolute,
                        inset: taffy::Rect {
                            left: length(0.0),
                            top: length(0.0),
                            right: auto(),
                            bottom: auto(),
                        },
                        size: Size {
                            width: length(0.0),
                            height: length(0.0),
                        },
                        ..Default::default()
                    },
                    NodeKind::Container {
                        bg: dim_color.clone(),
                        border: None,
                        radii: [0.0; 4],
                        shadow: None,
                    },
                );
                if let Some(n) = scene.nodes.get_mut(id) {
                    n.handlers.transparent_to_hit = true;
                }
                id
            };

            let dim_top = add_dim(scene);
            let dim_bottom = add_dim(scene);
            let dim_left = add_dim(scene);
            let dim_right = add_dim(scene);

            let selection_box = scene.add_node(
                root,
                Style {
                    position: Position::Absolute,
                    inset: taffy::Rect {
                        left: length(0.0),
                        top: length(0.0),
                        right: auto(),
                        bottom: auto(),
                    },
                    size: Size {
                        width: length(0.0),
                        height: length(0.0),
                    },
                    display: Display::None,
                    ..Default::default()
                },
                NodeKind::Container {
                    bg: None,
                    border: Some(BorderStyle {
                        brush: Brush::Solid(Color32::WHITE),
                        width: 2.0,
                    }),
                    radii: [4.0; 4],
                    shadow: None,
                },
            );
            if let Some(n) = scene.nodes.get_mut(selection_box) {
                n.handlers.transparent_to_hit = true;
            }

            let banner = scene.add_node(
                root,
                Style {
                    position: Position::Absolute,
                    inset: taffy::Rect {
                        left: length(0.0),
                        top: length(28.0),
                        right: length(0.0),
                        bottom: auto(),
                    },
                    justify_content: JustifyContent::CENTER,
                    align_items: AlignItems::CENTER,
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
            let pill = scene.add_node(
                banner,
                Style {
                    padding: taffy::Rect {
                        left: length(16.0),
                        top: length(8.0),
                        right: length(16.0),
                        bottom: length(8.0),
                    },
                    ..Default::default()
                },
                NodeKind::Container {
                    bg: Some(Brush::Solid(Color32(0xEB14_1416))),
                    border: Some(BorderStyle {
                        brush: Brush::Solid(Color32(0x38FF_FFFF)),
                        width: 1.0,
                    }),
                    radii: [18.0; 4],
                    shadow: None,
                },
            );
            let hint_txt = scene.add_node(
                pill,
                Style::default(),
                NodeKind::Text(Box::new(TextNodeData::new(
                    tr("Drag across the QR code on screen  ·  Esc or right-click to cancel"),
                    TextStyle {
                        font_family: "sans".to_string(),
                        font_size: 13.0,
                        weight: 600,
                        color: Color32::WHITE,
                        ..TextStyle::default()
                    },
                ))),
            );
            for nid in [banner, pill, hint_txt] {
                if let Some(n) = scene.nodes.get_mut(nid) {
                    n.handlers.transparent_to_hit = true;
                }
            }

            (dim_top, dim_bottom, dim_left, dim_right, selection_box, hint_txt)
        };

        let win = Self {
            shot,
            bg_tex,
            width_dip: w,
            height_dip: h,
            scale,
            dragging: false,
            start_dip: (0.0, 0.0),
            current_dip: (0.0, 0.0),
            activated: false,
            done: false,
            dim_top,
            dim_bottom,
            dim_left,
            dim_right,
            selection_box,
            hint_txt,
            events: Arc::new(Mutex::new(Vec::new())),
        };
        win.redraw_selection(engine);
        win
    }

    pub fn selection_rect_dip(&self) -> Option<(f32, f32, f32, f32)> {
        if !self.dragging {
            return None;
        }
        let x0 = self.start_dip.0.min(self.current_dip.0).clamp(0.0, self.width_dip);
        let y0 = self.start_dip.1.min(self.current_dip.1).clamp(0.0, self.height_dip);
        let x1 = self.start_dip.0.max(self.current_dip.0).clamp(0.0, self.width_dip);
        let y1 = self.start_dip.1.max(self.current_dip.1).clamp(0.0, self.height_dip);
        Some((x0, y0, (x1 - x0).max(0.0), (y1 - y0).max(0.0)))
    }

    pub fn on_pointer_down(
        &mut self,
        engine: &mut UiEngine,
        pos_x: f64,
        pos_y: f64,
        button: PointerButton,
    ) {
        if self.done {
            return;
        }
        match button {
            PointerButton::Right => self.finish(QrSnipResult::Cancelled),
            PointerButton::Left => {
                let pt = (
                    (pos_x as f32).clamp(0.0, self.width_dip),
                    (pos_y as f32).clamp(0.0, self.height_dip),
                );
                self.dragging = true;
                self.start_dip = pt;
                self.current_dip = pt;
                self.redraw_selection(engine);
            }
            PointerButton::Middle | PointerButton::Back => {}
        }
    }

    pub fn on_pointer_move(&mut self, engine: &mut UiEngine, pos_x: f64, pos_y: f64) {
        if self.done || !self.dragging {
            return;
        }
        self.current_dip = (
            (pos_x as f32).clamp(0.0, self.width_dip),
            (pos_y as f32).clamp(0.0, self.height_dip),
        );
        self.redraw_selection(engine);
    }

    pub fn on_pointer_up(
        &mut self,
        engine: &mut UiEngine,
        pos_x: f64,
        pos_y: f64,
        button: PointerButton,
    ) {
        if self.done || button != PointerButton::Left || !self.dragging {
            return;
        }
        self.current_dip = (
            (pos_x as f32).clamp(0.0, self.width_dip),
            (pos_y as f32).clamp(0.0, self.height_dip),
        );
        let rect = self.selection_rect_dip();
        self.dragging = false;
        let Some((rx, ry, rw, rh)) = rect else {
            self.redraw_selection(engine);
            return;
        };
        if rw < Self::MIN_SELECT_DIP || rh < Self::MIN_SELECT_DIP {
            self.redraw_selection(engine);
            return;
        }
        let Some((px_x, px_y, px_w, px_h)) =
            dip_rect_to_pixels(&self.shot, self.width_dip, self.height_dip, rx, ry, rw, rh)
        else {
            self.finish(QrSnipResult::NoQrFound);
            return;
        };
        // The box is copied here; the search itself (slow for a big box) runs off the UI thread (C#).
        let Some((cw, ch, cropped)) = crop_bgra_region(&self.shot, px_x, px_y, px_w, px_h) else {
            self.finish(QrSnipResult::NoQrFound);
            return;
        };
        self.done = true; // reading: no second drag, Esc or focus loss
        if let Some(scene) = engine.scene_mut(SurfaceRole::ColorPickerOverlay) {
            scene.set_text(self.hint_txt, tr("Reading the QR code…"));
        }
        let events = Arc::clone(&self.events);
        let wake = Arc::clone(&engine.dispatcher);
        let spawned = std::thread::Builder::new()
            .name("holm-qr-decode".into())
            .spawn(move || {
                let result = decode_qr_crop(&cropped, cw, ch);
                events
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push(QrSnipAction::Completed(result));
                wake.post(Box::new(|| {}));
            });
        if spawned.is_err() {
            self.done = false;
            self.finish(QrSnipResult::NoQrFound);
        }
    }

    pub fn on_key_down(&mut self, key: KeyCode) {
        if self.done {
            return;
        }
        if key == KeyCode::Escape {
            self.finish(QrSnipResult::Cancelled);
        }
    }

    pub fn on_focus(&mut self, focused: bool) {
        if focused {
            self.activated = true;
        } else if self.activated {
            self.finish(QrSnipResult::Cancelled);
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
        self.redraw_selection(engine);
    }

    pub fn finish(&mut self, result: QrSnipResult) {
        if self.done {
            return;
        }
        self.done = true;
        self.events
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(QrSnipAction::Completed(result));
    }

    pub fn take_actions(&self) -> Vec<QrSnipAction> {
        let mut g = self.events.lock().unwrap_or_else(|e| e.into_inner());
        std::mem::take(&mut *g)
    }

    pub fn redraw_selection(&self, engine: &mut UiEngine) {
        let Some(scene) = engine.scene_mut(SurfaceRole::ColorPickerOverlay) else {
            return;
        };
        let w = self.width_dip;
        let h = self.height_dip;
        let set_box = |scene: &mut Scene, id: NodeId, x: f32, y: f32, bw: f32, bh: f32, vis: bool| {
            if let Some(n) = scene.nodes.get(id) {
                let mut st = n.style.clone();
                st.inset.left = length(x);
                st.inset.top = length(y);
                st.size = Size {
                    width: length(bw.max(0.0)),
                    height: length(bh.max(0.0)),
                };
                st.display = if vis && bw > 0.0 && bh > 0.0 {
                    Display::Flex
                } else {
                    Display::None
                };
                scene.set_style(id, st);
                scene.mark_dirty(id, DirtyFlags::LAYOUT | DirtyFlags::PAINT);
            }
        };

        if let Some((rx, ry, rw, rh)) = self.selection_rect_dip()
            && (rw >= 2.0 || rh >= 2.0)
        {
            set_box(scene, self.dim_top, 0.0, 0.0, w, ry, true);
            set_box(
                scene,
                self.dim_bottom,
                0.0,
                ry + rh,
                w,
                (h - (ry + rh)).max(0.0),
                true,
            );
            set_box(scene, self.dim_left, 0.0, ry, rx, rh, true);
            set_box(
                scene,
                self.dim_right,
                rx + rw,
                ry,
                (w - (rx + rw)).max(0.0),
                rh,
                true,
            );
            set_box(
                scene,
                self.selection_box,
                rx,
                ry,
                rw,
                rh,
                rw >= 2.0 && rh >= 2.0,
            );
        } else {
            set_box(scene, self.dim_top, 0.0, 0.0, w, h, true);
            set_box(scene, self.dim_bottom, 0.0, 0.0, 0.0, 0.0, false);
            set_box(scene, self.dim_left, 0.0, 0.0, 0.0, 0.0, false);
            set_box(scene, self.dim_right, 0.0, 0.0, 0.0, 0.0, false);
            set_box(scene, self.selection_box, 0.0, 0.0, 0.0, 0.0, false);
        }
    }

    pub fn release_textures(&self, textures: &mut TextureStore) {
        textures.remove(self.bg_tex);
    }
}

pub fn dip_rect_to_pixels(
    shot: &ScreenImage,
    width_dip: f32,
    height_dip: f32,
    rx: f32,
    ry: f32,
    rw: f32,
    rh: f32,
) -> Option<(usize, usize, usize, usize)> {
    if shot.width <= 0 || shot.height <= 0 || width_dip <= 0.0 || height_dip <= 0.0 {
        return None;
    }
    let sw = shot.width as f32;
    let sh = shot.height as f32;
    let x0 = ((rx / width_dip) * sw).floor().clamp(0.0, sw - 1.0) as usize;
    let y0 = ((ry / height_dip) * sh).floor().clamp(0.0, sh - 1.0) as usize;
    let x1 = (((rx + rw) / width_dip) * sw).ceil().clamp(0.0, sw) as usize;
    let y1 = (((ry + rh) / height_dip) * sh).ceil().clamp(0.0, sh) as usize;
    if x1 <= x0 || y1 <= y0 {
        return None;
    }
    Some((x0, y0, x1 - x0, y1 - y0))
}

pub fn crop_bgra_region(
    shot: &ScreenImage,
    px_x: usize,
    px_y: usize,
    px_w: usize,
    px_h: usize,
) -> Option<(usize, usize, Vec<u8>)> {
    if shot.width <= 0 || shot.height <= 0 || px_w == 0 || px_h == 0 {
        return None;
    }
    let sw = shot.width as usize;
    let sh = shot.height as usize;
    let row_bytes = sw.checked_mul(4)?;
    let needed_total = row_bytes.checked_mul(sh)?;
    if shot.bgra.len() < needed_total || px_x >= sw || px_y >= sh {
        return None;
    }
    let cw = px_w.min(sw - px_x);
    let ch = px_h.min(sh - px_y);
    if cw == 0 || ch == 0 {
        return None;
    }
    let mut out = Vec::with_capacity(cw * ch * 4);
    for y in px_y..(px_y + ch) {
        let start = y * row_bytes + px_x * 4;
        let end = start + cw * 4;
        out.extend_from_slice(&shot.bgra[start..end]);
    }
    Some((cw, ch, out))
}

pub fn decode_qr_region(
    shot: &ScreenImage,
    px_x: usize,
    px_y: usize,
    px_w: usize,
    px_h: usize,
) -> QrSnipResult {
    let Some((cw, ch, cropped)) = crop_bgra_region(shot, px_x, px_y, px_w, px_h) else {
        return QrSnipResult::NoQrFound;
    };
    decode_qr_crop(&cropped, cw, ch)
}

fn decode_qr_crop(cropped: &[u8], cw: usize, ch: usize) -> QrSnipResult {
    let Some(payload) = crate::qr::decode_bgra(cropped, cw, ch) else {
        return QrSnipResult::NoQrFound;
    };
    let entries = TotpParser::parse_any(Some(&payload), None);
    if entries.is_empty() {
        QrSnipResult::InvalidQr { payload }
    } else {
        QrSnipResult::Decoded { payload, entries }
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::qr::QrCode;
    use holm_ui::RenderBackend;

    fn render_qr_shot(payload: &str, canvas_w: usize, canvas_h: usize, ox: usize, oy: usize) -> (ScreenImage, usize) {
        let qr = QrCode::encode(payload.as_bytes()).unwrap();
        let mod_px = 4usize;
        let quiet = 4usize;
        let qr_dim = (qr.size() + quiet * 2) * mod_px;
        let mut bgra = vec![200u8; canvas_w * canvas_h * 4];
        for px in bgra.as_chunks_mut::<4>().0 {
            px[0] = 40;
            px[1] = 40;
            px[2] = 40;
            px[3] = 255;
        }
        for y in 0..qr_dim {
            for x in 0..qr_dim {
                let mx = x / mod_px;
                let my = y / mod_px;
                let dark = if mx >= quiet && my >= quiet && mx < quiet + qr.size() && my < quiet + qr.size() {
                    qr.get(mx - quiet, my - quiet)
                } else {
                    false
                };
                let v = if dark { 0u8 } else { 255u8 };
                let idx = ((oy + y) * canvas_w + (ox + x)) * 4;
                bgra[idx] = v;
                bgra[idx + 1] = v;
                bgra[idx + 2] = v;
                bgra[idx + 3] = 255;
            }
        }
        (
            ScreenImage {
                width: canvas_w as i32,
                height: canvas_h as i32,
                bgra,
            },
            qr_dim,
        )
    }

    fn make_engine_with_overlay(w: u32, h: u32) -> (crate::host::HostEventLoop, UiEngine) {
        let mut ev_loop =
            crate::host::HostEventLoop::new(Box::new(crate::host::headless::HeadlessHostDriver::new()));
        let dispatcher = Arc::new(crate::windows::AppUiDispatcher::new(
            std::thread::current().id(),
            ev_loop.wake_queue(),
            ev_loop.waker(),
        ));
        let native = ev_loop
            .session_mut()
            .create_window(crate::host::HostWindowSpec::for_role(
                SurfaceRole::ColorPickerOverlay,
                w,
                h,
            ))
            .unwrap();
        let mut engine = UiEngine::new(
            RenderBackend::ForceCpu,
            holm_platform::PlatformServices::none().notch_window,
            dispatcher,
        );
        engine
            .attach_surface(SurfaceRole::ColorPickerOverlay, native, w, h, 1.0)
            .unwrap();
        (ev_loop, engine)
    }

    #[test]
    fn qr_snip_drag_crops_and_decodes_otpauth_and_handles_cancel() {
        let uri = "otpauth://totp/GitHub:alice?secret=JBSWY3DPEHPK3PXP&issuer=GitHub";
        let (shot, qr_dim) = render_qr_shot(uri, 400, 320, 80, 70);
        let (_ev, mut engine) = make_engine_with_overlay(400, 320);
        let mut win = QrSnipWindow::build(&mut engine, shot.clone(), 400, 320, 1.0);

        // Blank region drag -> NoQrFound
        let blank = decode_qr_region(&shot, 0, 0, 60, 60);
        assert_eq!(blank, QrSnipResult::NoQrFound);

        // Accidental small tap is ignored and lets user drag cleanly
        win.on_pointer_down(&mut engine, 10.0, 10.0, PointerButton::Left);
        win.on_pointer_up(&mut engine, 14.0, 14.0, PointerButton::Left);
        assert!(!win.done);
        assert!(win.take_actions().is_empty());

        // Real drag around QR code -> Decoded entry
        win.on_pointer_down(&mut engine, 72.0, 62.0, PointerButton::Left);
        win.on_pointer_move(&mut engine, 88.0 + qr_dim as f64, 78.0 + qr_dim as f64);
        assert!(win.selection_rect_dip().is_some());
        win.on_pointer_up(
            &mut engine,
            88.0 + qr_dim as f64,
            78.0 + qr_dim as f64,
            PointerButton::Left,
        );
        assert!(win.done);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        let mut acts = win.take_actions();
        while acts.is_empty() && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(5));
            acts = win.take_actions();
        }
        assert_eq!(acts.len(), 1);
        match &acts[0] {
            QrSnipAction::Completed(QrSnipResult::Decoded { payload, entries }) => {
                assert_eq!(payload, uri);
                assert_eq!(entries.len(), 1);
                assert_eq!(entries[0].title, "GitHub");
                assert_eq!(entries[0].secret, "JBSWY3DPEHPK3PXP");
            }
            other => panic!("unexpected result: {other:?}"),
        }

        // Escape cancels cleanly
        let mut win2 = QrSnipWindow::build(&mut engine, shot, 400, 320, 1.0);
        win2.on_key_down(KeyCode::Escape);
        assert_eq!(
            win2.take_actions(),
            vec![QrSnipAction::Completed(QrSnipResult::Cancelled)]
        );
    }

    #[test]
    fn qr_snip_non_totp_qr_yields_invalid_qr() {
        let (shot, qr_dim) = render_qr_shot("https://example.com/hello", 360, 300, 40, 40);
        let res = decode_qr_region(&shot, 32, 32, qr_dim + 16, qr_dim + 16);
        assert_eq!(
            res,
            QrSnipResult::InvalidQr {
                payload: "https://example.com/hello".to_string()
            }
        );
    }
}

//! Notch shape contour (`ClipShape::NotchOutline`), backdrop stack (`SkyLayer`, `AeroScenery`,
//! `DesignDetail`, `DotMatrix`, `CoverWash`, `_edge`, `PrismGlass`), window sizing, and hit regions.

use std::sync::{Arc, Mutex};

use holm_core::layout::NotchPlacement;
use holm_core::settings::AppSettings;
use holm_platform::HitRect;
use holm_ui::display_list::{
    Brush, ClipShape, Color32, DisplayList, LineCap, LineJoin, Rect, VectorPath,
};
use holm_ui::{
    AeroScenery, CoverWashController, CustomControl, DesignDetail, DirtyFlags, DotMatrix, Look,
    MotionScheduler, NodeId, NodeKind, PrismGlass, Scene, SkyLayer, Snowfall, SurfaceRole,
    TextEngine, UiEngine, VectorNodeData,
};
use taffy::prelude::*;

use crate::host::{HostBackendKind, HostSession};
use crate::state::{BASE_WIDTH, MAX_EAR, hit_region_rect, needed_window_height};

/// CustomControl wrapper around `Arc<Mutex<CoverWashController>>` so it renders inside `_backdrop`.
#[derive(Clone)]
pub struct CoverWashNode {
    pub controller: Arc<Mutex<CoverWashController>>,
}

impl CustomControl for CoverWashNode {
    fn measure(
        &self,
        known: taffy::Size<Option<f32>>,
        available: taffy::Size<AvailableSpace>,
        _text: &mut TextEngine,
    ) -> taffy::Size<f32> {
        taffy::Size {
            width: known.width.unwrap_or(match available.width {
                AvailableSpace::Definite(w) => w,
                _ => 0.0,
            }),
            height: known.height.unwrap_or(match available.height {
                AvailableSpace::Definite(h) => h,
                _ => 0.0,
            }),
        }
    }

    fn paint(&self, bounds: Rect, list: &mut DisplayList, _text: &mut TextEngine) {
        let g = self.controller.lock().unwrap_or_else(|e| e.into_inner());
        g.paint_layers(bounds, None, list);
    }

    fn needs_frames(&self) -> bool {
        self.controller
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .is_animating()
    }
}

/// CustomControl wrapper around `Arc<Mutex<SkyLayer>>` driven by `SkyFadeController` opacity.
#[derive(Clone)]
pub struct SkyLayerNode {
    pub layer: Arc<Mutex<SkyLayer>>,
}

impl CustomControl for SkyLayerNode {
    fn measure(
        &self,
        known: taffy::Size<Option<f32>>,
        _available: taffy::Size<AvailableSpace>,
        _text: &mut TextEngine,
    ) -> taffy::Size<f32> {
        taffy::Size {
            width: known.width.unwrap_or(SkyLayer::WIDTH),
            height: known.height.unwrap_or(SkyLayer::HEIGHT),
        }
    }

    fn paint(&self, bounds: Rect, list: &mut DisplayList, _text: &mut TextEngine) {
        let g = self.layer.lock().unwrap_or_else(|e| e.into_inner());
        g.paint(bounds, list);
    }
}

/// Retained scene nodes belonging to the notch outline & backdrop.
#[derive(Debug, Clone)]
pub struct ShapeNodes {
    pub root: NodeId,
    pub backdrop: NodeId,
    pub base_fill: NodeId,
    pub sky_node: NodeId,
    pub aero_node: Option<NodeId>,
    pub detail_node: Option<NodeId>,
    pub dot_grid_node: Option<NodeId>,
    pub cover_wash_node: NodeId,
    pub snowfall_node: NodeId,
    pub edge_node: NodeId,
    pub prism_node: Option<NodeId>,
    pub island: NodeId,
    pub island_content: NodeId,
}

/// Tracks drawn notch geometry, window sizing, and hit-region updates.
pub struct NotchShape {
    pub nodes: ShapeNodes,
    pub prism_rim: Option<PrismGlass>,
    pub sky_layer: Arc<Mutex<SkyLayer>>,
    pub cover_wash: Arc<Mutex<CoverWashController>>,
    /// Seasonal snow, trim, lights, sleigh and sparkle behind the controls (`Snowfall.cs`).
    pub snowfall: Snowfall,
    pub window_width: f64,
    pub window_height: f64,
    pub screen_width: f64,
    pub render_scale: f64,
    pub drawn_outline: (f64, f64, f64, f64),
    pub hit_region_width: f64,
    pub hit_region_height: f64,
    pub hit_region_scale: f64,
    pub backend_kind: HostBackendKind,
    pub last_hit_rects: Vec<HitRect>,
}

impl NotchShape {
    pub fn build(
        scene: &mut Scene,
        look: &Look,
        backend_kind: HostBackendKind,
        render_scale: f64,
    ) -> Self {
        scene.set_style(
            scene.root,
            Style {
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::CENTER,
                size: Size {
                    width: percent(1.0),
                    height: percent(1.0),
                },
                ..Default::default()
            },
        );
        let root_style = Style {
            size: Size {
                width: length(BASE_WIDTH as f32),
                height: length(37.0),
            },
            flex_shrink: 0.0,
            ..Default::default()
        };
        let root = scene.add_node(
            scene.root,
            root_style,
            NodeKind::Container {
                bg: None,
                border: None,
                radii: [0.0; 4],
                shadow: None,
            },
        );
        if let Some(n) = scene.nodes.get_mut(root) {
            n.transform.origin = [0.5, 0.0];
            n.handlers.transparent_to_hit = true;
        }

        let backdrop = scene.add_node(
            root,
            Style {
                position: Position::Absolute,
                inset: taffy::Rect {
                    left: length(((BASE_WIDTH - 150.0) * 0.5 - MAX_EAR) as f32),
                    top: length(0.0),
                    right: auto(),
                    bottom: auto(),
                },
                size: Size {
                    width: length((150.0 + 2.0 * MAX_EAR) as f32),
                    height: length(30.0),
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
        if let Some(n) = scene.nodes.get_mut(backdrop) {
            n.hit_test_visible = false;
            n.handlers.transparent_to_hit = true;
        }

        let fill_abs_style = || Style {
            position: Position::Absolute,
            inset: taffy::Rect {
                left: length(0.0),
                right: length(0.0),
                top: length(0.0),
                bottom: length(0.0),
            },
            ..Default::default()
        };

        // 1. Base fill
        let base_fill = scene.add_node(
            backdrop,
            fill_abs_style(),
            NodeKind::Container {
                bg: Some(look.notch_fill()),
                border: None,
                radii: [0.0; 4],
                shadow: None,
            },
        );
        if let Some(n) = scene.nodes.get_mut(base_fill) {
            n.hit_test_visible = false;
        }

        // 2. SkyLayer
        let sky_layer = Arc::new(Mutex::new(SkyLayer::new(None)));
        let sky_node = scene.add_node(
            backdrop,
            Style {
                position: Position::Absolute,
                inset: taffy::Rect {
                    left: length(0.0),
                    top: length(0.0),
                    right: auto(),
                    bottom: auto(),
                },
                size: Size {
                    width: length(SkyLayer::WIDTH),
                    height: length(SkyLayer::HEIGHT),
                },
                ..Default::default()
            },
            NodeKind::Custom(Box::new(SkyLayerNode {
                layer: Arc::clone(&sky_layer),
            })),
        );
        if let Some(n) = scene.nodes.get_mut(sky_node) {
            n.hit_test_visible = false;
            n.transform.opacity = 0.0;
        }

        // 3. AeroScenery
        let aero_node = if look.aero {
            let id = scene.add_node(
                backdrop,
                fill_abs_style(),
                NodeKind::Custom(Box::new(AeroScenery::new(false))),
            );
            if let Some(n) = scene.nodes.get_mut(id) {
                n.hit_test_visible = false;
            }
            Some(id)
        } else {
            None
        };

        // 4. DesignDetail
        let detail_node = DesignDetail::from_design(&look.current, false).map(|dd| {
            let id = scene.add_node(backdrop, fill_abs_style(), NodeKind::Custom(Box::new(dd)));
            if let Some(n) = scene.nodes.get_mut(id) {
                n.hit_test_visible = false;
            }
            id
        });

        // 5. DotMatrix grid
        let dot_grid_node = if look.current.id == DotMatrix::DESIGN_ID {
            let id = scene.add_node(
                backdrop,
                fill_abs_style(),
                NodeKind::Container {
                    bg: Some(DotMatrix::grid(look.current.ink, 0x16, 6.0)),
                    border: None,
                    radii: [0.0; 4],
                    shadow: None,
                },
            );
            if let Some(n) = scene.nodes.get_mut(id) {
                n.hit_test_visible = false;
            }
            Some(id)
        } else {
            None
        };

        // 6. CoverWash
        let cover_wash = Arc::new(Mutex::new(CoverWashController::new()));
        let cover_wash_node = scene.add_node(
            backdrop,
            fill_abs_style(),
            NodeKind::Custom(Box::new(CoverWashNode {
                controller: Arc::clone(&cover_wash),
            })),
        );
        if let Some(n) = scene.nodes.get_mut(cover_wash_node) {
            n.hit_test_visible = false;
        }

        // 6b. Seasonal snowfall (hidden until `WinterController` enables a scene)
        let snowfall = Snowfall::new(look).with_corner_radius(look.current.corners as f32);
        let snowfall_node = scene.add_node(
            backdrop,
            fill_abs_style(),
            NodeKind::Custom(Box::new(snowfall.clone())),
        );
        if let Some(n) = scene.nodes.get_mut(snowfall_node) {
            n.hit_test_visible = false;
        }
        scene.set_visible(snowfall_node, false);

        // 7. Edge stroke + glow
        let init_outline =
            ClipShape::notch_outline_path(MAX_EAR as f32, 0.0, 150.0, 30.0, 15.0, MAX_EAR as f32);
        let edge_visible = look.current.edge != 0;
        let edge_node = scene.add_node(
            backdrop,
            fill_abs_style(),
            NodeKind::Vector(Box::new(VectorNodeData {
                path: init_outline.clone(),
                fill: None,
                even_odd: false,
                stroke: Some((
                    Brush::Solid(Color32(look.current.edge)),
                    (look.current.edge_width * 2.0) as f32,
                    LineCap::Round,
                    LineJoin::Round,
                )),
                glow: if look.current.glow {
                    Some((Color32(look.current.edge), 10.0))
                } else {
                    None
                },
            })),
        );
        scene.set_visible(edge_node, edge_visible);
        if let Some(n) = scene.nodes.get_mut(edge_node) {
            n.hit_test_visible = false;
        }

        // 8. PrismGlass rim
        let (prism_rim, prism_node) = if look.prism {
            let rim = PrismGlass::new(look.current.corners as f32);
            rim.apply_outline(init_outline, 30.0);
            let id = scene.add_node(
                backdrop,
                fill_abs_style(),
                NodeKind::Custom(Box::new(rim.clone())),
            );
            if let Some(n) = scene.nodes.get_mut(id) {
                n.hit_test_visible = false;
            }
            (Some(rim), Some(id))
        } else {
            (None, None)
        };

        // _island & _islandContent
        let island = scene.add_node(
            root,
            Style {
                position: Position::Absolute,
                inset: taffy::Rect {
                    left: length(((BASE_WIDTH - 150.0) * 0.5) as f32),
                    top: length(0.0),
                    right: auto(),
                    bottom: auto(),
                },
                size: Size {
                    width: length(150.0),
                    height: length(30.0),
                },
                ..Default::default()
            },
            NodeKind::Container {
                bg: Some(Brush::Solid(Color32::TRANSPARENT)),
                border: None,
                radii: [0.0; 4],
                shadow: None,
            },
        );
        // Island itself must accept hits even in transparent margins.
        if let Some(n) = scene.nodes.get_mut(island) {
            n.hit_test_visible = true;
            n.handlers.transparent_to_hit = false;
        }

        let island_content = scene.add_node(
            island,
            Style {
                size: Size {
                    width: percent(1.0),
                    height: percent(1.0),
                },
                flex_direction: FlexDirection::Column,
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
        if let Some(n) = scene.nodes.get_mut(island_content) {
            n.handlers.transparent_to_hit = true;
        }

        let nodes = ShapeNodes {
            root,
            backdrop,
            base_fill,
            sky_node,
            aero_node,
            detail_node,
            dot_grid_node,
            cover_wash_node,
            snowfall_node,
            edge_node,
            prism_node,
            island,
            island_content,
        };

        let mut shape = Self {
            nodes,
            prism_rim,
            sky_layer,
            cover_wash,
            snowfall,
            window_width: BASE_WIDTH,
            window_height: needed_window_height(30.0, 1.0),
            screen_width: f64::INFINITY,
            render_scale: render_scale.max(0.5),
            drawn_outline: (0.0, 0.0, 0.0, 0.0),
            hit_region_width: 150.0,
            hit_region_height: 30.0,
            hit_region_scale: 1.0,
            backend_kind,
            last_hit_rects: Vec::new(),
        };
        shape.apply_shape(scene, 150.0, 30.0, 15.0, MAX_EAR, 1.0);
        shape
    }

    pub fn set_root_skew_and_scale(&self, scene: &mut Scene, skew_x_deg: f32, scale: f64) {
        if let Some(n) = scene.nodes.get_mut(self.nodes.root) {
            let s = scale.max(0.1) as f32;
            let changed = (n.transform.skew_x_deg - skew_x_deg).abs() > 1e-4
                || (n.transform.scale[0] - s).abs() > 1e-5
                || (n.transform.scale[1] - s).abs() > 1e-5;
            if changed {
                n.transform.skew_x_deg = skew_x_deg;
                n.transform.scale = [s, s];
                n.transform.origin = [0.5, 0.0];
                scene.mark_dirty(self.nodes.root, DirtyFlags::TRANSFORM);
            }
        }
    }

    /// Applies `(w, h, radius, ear_size, scale)` to `_island`, `_islandContent`, `_backdrop`, `_edge`,
    /// `_prismRim`, and `_root` transform (`NotchWindow.cs:623-667`).
    pub fn apply_shape(
        &mut self,
        scene: &mut Scene,
        width: f64,
        height: f64,
        radius: f64,
        ear_size: f64,
        scale: f64,
    ) {
        let w = MotionScheduler::snap_even_width(width.max(1.0), self.render_scale);
        let h = height.max(1.0);
        let r = radius.clamp(0.0, h.min(w * 0.5));
        let e = ear_size.clamp(0.0, MAX_EAR.min((h - r).max(0.0)));

        let s = scale.max(0.1) as f32;
        if let Some(n) = scene.nodes.get_mut(self.nodes.root)
            && ((n.transform.scale[0] - s).abs() > 1e-5
                || (n.transform.scale[1] - s).abs() > 1e-5)
        {
            n.transform.scale = [s, s];
            n.transform.origin = [0.5, 0.0];
            scene.mark_dirty(self.nodes.root, DirtyFlags::TRANSFORM);
        }

        let outline_key = (w, h, r, e);
        if self.drawn_outline == outline_key {
            return;
        }
        self.drawn_outline = outline_key;

        let x = (BASE_WIDTH - w) * 0.5;
        scene.set_style(
            self.nodes.island,
            Style {
                position: Position::Absolute,
                inset: taffy::Rect {
                    left: length(x as f32),
                    top: length(0.0),
                    right: auto(),
                    bottom: auto(),
                },
                size: Size {
                    width: length(w as f32),
                    height: length(h as f32),
                },
                ..Default::default()
            },
        );
        if let Some(ic) = scene.nodes.get_mut(self.nodes.island_content) {
            ic.custom_clip = Some(ClipShape::RoundedRect {
                rect: Rect::new(0.0, -r as f32, w as f32, (h + r) as f32),
                radii: [0.0, 0.0, r as f32, r as f32],
            });
            scene.mark_dirty(self.nodes.island_content, DirtyFlags::PAINT);
        }

        scene.set_style(
            self.nodes.backdrop,
            Style {
                position: Position::Absolute,
                inset: taffy::Rect {
                    left: length((x - MAX_EAR) as f32),
                    top: length(0.0),
                    right: auto(),
                    bottom: auto(),
                },
                size: Size {
                    width: length((w + 2.0 * MAX_EAR) as f32),
                    height: length(h as f32),
                },
                ..Default::default()
            },
        );
        if let Some(bd) = scene.nodes.get_mut(self.nodes.backdrop) {
            bd.custom_clip = Some(ClipShape::NotchOutline {
                x: MAX_EAR as f32,
                y: 0.0,
                w: w as f32,
                h: h as f32,
                r: r as f32,
                ear: e as f32,
            });
            scene.mark_dirty(self.nodes.backdrop, DirtyFlags::PAINT);
        }

        let outline: VectorPath = ClipShape::notch_outline_path(
            MAX_EAR as f32,
            0.0,
            w as f32,
            h as f32,
            r as f32,
            e as f32,
        );
        if let Some(edge) = scene.nodes.get_mut(self.nodes.edge_node)
            && let NodeKind::Vector(ref mut v) = edge.kind
        {
            v.path = outline.clone();
            scene.mark_dirty(self.nodes.edge_node, DirtyFlags::PAINT);
        }
        if let Some(ref rim) = self.prism_rim {
            rim.apply_outline(outline, h as f32);
            if let Some(pn) = self.nodes.prism_node {
                scene.mark_dirty(pn, DirtyFlags::PAINT);
            }
        }
    }

    pub fn fit_window_width(
        &mut self,
        engine: &mut UiEngine,
        session: &mut Option<&mut dyn HostSession>,
        settings: &AppSettings,
        dev_top: i32,
        width: f64,
    ) {
        let preferred = crate::state::overlay_window_width(
            settings.expanded_width,
            settings.collapsed_scale,
            settings.expanded_scale,
        );
        let needed = self
            .screen_width
            .min(preferred.max(width.ceil() + NotchPlacement::WIDTH_PADDING))
            .max(1.0);
        if (self.window_width - needed).abs() < 0.5 {
            return;
        }
        self.window_width = needed;
        if let Some(sess) = session.as_deref_mut() {
            let w_u32 = needed.round().max(1.0) as u32;
            let h_u32 = self.window_height.round().max(1.0) as u32;
            if let Some(win) = sess.window_mut(SurfaceRole::OverlayNotch) {
                win.set_size(w_u32, h_u32);
            }
            let _ = engine.resize_surface(SurfaceRole::OverlayNotch, w_u32, h_u32, self.render_scale);
            self.position_window(sess, settings, dev_top);
        }
    }

    pub fn set_window_height(
        &mut self,
        engine: &mut UiEngine,
        session: &mut Option<&mut dyn HostSession>,
        height: f64,
    ) {
        let needed = height.ceil().max(1.0);
        if (self.window_height - needed).abs() < 0.5 {
            return;
        }
        self.window_height = needed;
        let w_u32 = self.window_width.round().max(1.0) as u32;
        let h_u32 = needed as u32;
        if let Some(sess) = session.as_deref_mut()
            && let Some(win) = sess.window_mut(SurfaceRole::OverlayNotch)
        {
            win.set_size(w_u32, h_u32);
        }
        let _ = engine.resize_surface(SurfaceRole::OverlayNotch, w_u32, h_u32, self.render_scale);
    }

    pub fn needed_window_height(
        &self,
        shape_h: f64,
        shape_scale: f64,
        extra_popup_bottom: Option<f64>,
    ) -> f64 {
        let base_h = needed_window_height(shape_h, shape_scale);
        match extra_popup_bottom {
            Some(pb) => base_h.max(pb.ceil() + 4.0),
            None => base_h,
        }
    }

    pub fn fit_window_height(
        &mut self,
        engine: &mut UiEngine,
        session: &mut Option<&mut dyn HostSession>,
        shape_h: f64,
        shape_scale: f64,
        extra_popup_bottom: Option<f64>,
    ) {
        let needed = self.needed_window_height(shape_h, shape_scale, extra_popup_bottom);
        self.set_window_height(engine, session, needed);
    }

    pub fn ensure_window_height_for_animation(
        &mut self,
        engine: &mut UiEngine,
        session: &mut Option<&mut dyn HostSession>,
        height: f64,
        scale: f64,
        extra_popup_bottom: Option<f64>,
    ) {
        let mut needed = needed_window_height(height, scale);
        if let Some(pb) = extra_popup_bottom {
            needed = needed.max(pb.ceil() + 4.0);
        }
        if needed > self.window_height {
            self.set_window_height(engine, session, needed);
        }
    }

    pub fn chosen_screen(
        session: &dyn HostSession,
        settings: &AppSettings,
    ) -> Option<crate::host::ScreenMonitorInfo> {
        let monitors = session.monitors();
        if monitors.is_empty() {
            return None;
        }
        if let Some(ref target) = settings.monitor {
            for m in &monitors {
                let key = screen_key(m);
                if key.eq_ignore_ascii_case(target) {
                    return Some(m.clone());
                }
            }
        }
        session.primary_monitor().or_else(|| monitors.into_iter().next())
    }

    pub fn position_window(
        &self,
        session: &mut dyn HostSession,
        settings: &AppSettings,
        dev_top: i32,
    ) {
        let Some(screen) = Self::chosen_screen(session, settings) else {
            return;
        };
        // Wayland monitor bounds and layer-shell margins are logical; X11/Win32 use pixels.
        let width_px = if self.backend_kind == HostBackendKind::Wayland {
            self.window_width.round() as i32
        } else {
            (self.window_width * screen.scale).round() as i32
        };
        let top_px = screen.bounds_px.y + dev_top;
        let left_px = NotchPlacement::left(
            screen.bounds_px.x,
            screen.bounds_px.x + screen.bounds_px.width,
            width_px,
            settings.notch_position,
        );
        if let Some(win) = session.window_mut(SurfaceRole::OverlayNotch) {
            win.set_position(left_px, top_px);
        }
    }

    pub fn hit_scale(&self) -> f64 {
        match self.backend_kind {
            // Wayland wl_region operates in surface-logical coordinates when wp_viewport scales.
            HostBackendKind::Wayland => 1.0,
            HostBackendKind::X11 | HostBackendKind::Win32 | HostBackendKind::Headless => {
                self.render_scale.max(0.5)
            }
        }
    }

    pub fn update_hit_region(
        &mut self,
        engine: &UiEngine,
        w: f64,
        h: f64,
        scale: f64,
        extra_logical_rects: &[Rect],
    ) {
        self.hit_region_width = w;
        self.hit_region_height = h;
        self.hit_region_scale = scale;
        self.apply_hit_region(engine, extra_logical_rects);
    }

    /// Expanded hit-region width matching C# `_hitRegionWidth = (w + 2 * MaxEar) * 1.12 * scale`.
    pub fn effective_hit_region_width(&self) -> f64 {
        (self.hit_region_width + 2.0 * MAX_EAR) * 1.12 * self.hit_region_scale
    }

    /// Expanded hit-region height matching C# `_hitRegionHeight = h * scale * 1.15 + 2`.
    pub fn effective_hit_region_height(&self) -> f64 {
        self.hit_region_height * self.hit_region_scale * 1.15 + 2.0
    }

    /// `EnsureFrameFits` (`NotchWindow.cs`): Win32 clips the drawing to the hit region, so the
    /// window and the region must hold this frame. Both only ever grow here, and only when the
    /// frame needs it: setting them on every frame cut the opening notch and made it jump.
    #[allow(clippy::too_many_arguments)]
    pub fn ensure_frame_fits(
        &mut self,
        engine: &mut UiEngine,
        session: &mut Option<&mut dyn HostSession>,
        settings: &AppSettings,
        dev_top: i32,
        frame_width: f64,
        h: f64,
        scale: f64,
        popup_rects: &[Rect],
        popup_bottom: Option<f64>,
    ) {
        let width = frame_width.ceil() + NotchPlacement::WIDTH_PADDING;
        let height = (h * scale).ceil() + 2.0;
        self.ensure_window_height_for_animation(engine, session, h, scale, popup_bottom);
        let resize = width > self.window_width && self.window_width < self.screen_width;
        if resize {
            // Room for the next frames, so a large overshoot resizes the window once.
            self.fit_window_width(engine, session, settings, dev_top, frame_width + 16.0);
        }
        let (hit_w, hit_h) = (
            self.effective_hit_region_width(),
            self.effective_hit_region_height(),
        );
        if !resize && width <= hit_w && height <= hit_h {
            return;
        }
        // The region is kept as a shape size; turn the grown region back into one.
        let s = self.hit_region_scale.max(0.1);
        self.hit_region_width = hit_w.max(width) / (1.12 * s) - 2.0 * MAX_EAR;
        self.hit_region_height = (hit_h.max(height) - 2.0) / (1.15 * s);
        self.apply_hit_region(engine, popup_rects);
    }

    pub fn apply_hit_region(&mut self, engine: &UiEngine, extra_logical_rects: &[Rect]) {
        let hs = self.hit_scale();
        let mut rects = vec![hit_region_rect(
            self.window_width,
            self.hit_region_width,
            self.hit_region_height,
            self.hit_region_scale,
            hs,
        )];
        for r in extra_logical_rects {
            if r.width > 0.0 && r.height > 0.0 {
                let x = ((r.x as f64) * hs).floor() as i32;
                let y = ((r.y as f64) * hs).floor() as i32;
                let w = ((r.width as f64) * hs).ceil().max(1.0) as i32;
                let h = ((r.height as f64) * hs).ceil().max(1.0) as i32;
                rects.push(HitRect::new(x, y, w, h));
            }
        }
        if rects != self.last_hit_rects {
            self.last_hit_rects = rects.clone();
            engine.set_hit_regions(SurfaceRole::OverlayNotch, &rects);
        }
    }
}

pub fn screen_key(mon: &crate::host::ScreenMonitorInfo) -> String {
    if !mon.name.is_empty() {
        mon.name.clone()
    } else if !mon.id.is_empty() {
        mon.id.clone()
    } else {
        format!("{},{}", mon.bounds_px.x, mon.bounds_px.y)
    }
}

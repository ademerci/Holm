//! Retained 2D UI scene tree backed by `SlotMap<NodeId, UiNode>` and `taffy::TaffyTree<NodeId>`,
//! with `DirtyFlags` (`LAYOUT | PAINT | TRANSFORM`), zero-cost hidden subtrees (`Display::None`),
//! reverse paint-order DFS hit-testing, pointer capture, and hover enter/exit diffing.

use std::sync::Arc;

use bitflags::bitflags;
use slotmap::{SlotMap, new_key_type};
use taffy::prelude::*;
use taffy::{AvailableSpace, LayoutInput, LayoutOutput, RunMode, TaffyTree, compute_leaf_layout};

use crate::display_list::{
    Affine2D, BoxShadow, Brush, ClipShape, Color32, DisplayCommand, DisplayList, LineCap,
    LineJoin, Rect, TextureFilter, TextureId, VectorPath,
};
use crate::text::{TextEngine, TextLayout, TextStyle};

new_key_type! {
    pub struct NodeId;
}

bitflags! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct DirtyFlags: u8 {
        const LAYOUT    = 0b001;
        const PAINT     = 0b010;
        const TRANSFORM = 0b100;
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NodeTransform {
    pub scale: [f32; 2],
    pub translate: [f32; 2],
    pub skew_x_deg: f32,
    pub rotation_deg: f32,
    /// Relative origin in `0..=1` of the node's local bounding box.
    pub origin: [f32; 2],
    pub opacity: f32,
}

impl Default for NodeTransform {
    fn default() -> Self {
        Self {
            scale: [1.0, 1.0],
            translate: [0.0, 0.0],
            skew_x_deg: 0.0,
            rotation_deg: 0.0,
            origin: [0.5, 0.5],
            opacity: 1.0,
        }
    }
}

impl NodeTransform {
    pub fn is_identity(&self) -> bool {
        (self.scale[0] - 1.0).abs() < 1e-6
            && (self.scale[1] - 1.0).abs() < 1e-6
            && self.translate[0].abs() < 1e-6
            && self.translate[1].abs() < 1e-6
            && self.skew_x_deg.abs() < 1e-6
            && self.rotation_deg.abs() < 1e-6
            && (self.opacity - 1.0).abs() < 1e-6
    }

    /// Computes the node's affine transform in parent-local coordinates around `rect`.
    pub fn to_affine(&self, rect: Rect) -> Affine2D {
        let ox = rect.x + rect.width * self.origin[0];
        let oy = rect.y + rect.height * self.origin[1];

        let mut m = Affine2D::translate(self.translate[0] + ox, self.translate[1] + oy);
        if self.rotation_deg.abs() > 1e-6 {
            m = m * Affine2D::rotate_deg(self.rotation_deg);
        }
        if self.skew_x_deg.abs() > 1e-6 {
            m = m * Affine2D::skew_x_deg(self.skew_x_deg);
        }
        if (self.scale[0] - 1.0).abs() > 1e-6 || (self.scale[1] - 1.0).abs() > 1e-6 {
            m = m * Affine2D::scale(self.scale[0], self.scale[1]);
        }
        m * Affine2D::translate(-ox, -oy)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum CursorKind {
    #[default]
    Default,
    Pointer,
    Text,
    Move,
    EwResize,
    NsResize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PointerButton {
    Left,
    Middle,
    Right,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PointerEvent {
    pub x: f32,
    pub y: f32,
    pub button: Option<PointerButton>,
    pub wheel_delta: [f32; 2],
    pub handled: bool,
}

impl PointerEvent {
    pub fn new(x: f32, y: f32) -> Self {
        Self {
            x,
            y,
            button: None,
            wheel_delta: [0.0, 0.0],
            handled: false,
        }
    }
}

pub type HoverCallback = Arc<dyn Fn(NodeId) + Send + Sync>;
pub type PointerCallback = Arc<dyn Fn(NodeId, &mut PointerEvent) + Send + Sync>;

#[derive(Default)]
pub struct EventHandlers {
    pub transparent_to_hit: bool,
    pub on_pointer_enter: Option<HoverCallback>,
    pub on_pointer_exit: Option<HoverCallback>,
    pub on_pointer_down: Option<PointerCallback>,
    pub on_pointer_move: Option<PointerCallback>,
    pub on_pointer_up: Option<PointerCallback>,
    pub on_wheel: Option<PointerCallback>,
}

#[derive(Clone, Debug)]
pub struct BorderStyle {
    pub brush: Brush,
    pub width: f32,
}

#[derive(Clone, Debug)]
pub struct TextNodeData {
    pub text: String,
    pub style: TextStyle,
    pub cached_layout: Option<TextLayout>,
    pub cached_max_width: Option<f32>,
}

impl TextNodeData {
    pub fn new(text: impl Into<String>, style: TextStyle) -> Self {
        Self {
            text: text.into(),
            style,
            cached_layout: None,
            cached_max_width: None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct ImageNodeData {
    pub texture: TextureId,
    pub intrinsic_size: [f32; 2],
    pub uv: Rect,
    pub tint: Color32,
    pub filter: TextureFilter,
    pub radii: [f32; 4],
}

#[derive(Clone, Debug)]
pub struct VectorNodeData {
    pub path: VectorPath,
    pub fill: Option<Brush>,
    pub even_odd: bool,
    pub stroke: Option<(Brush, f32, LineCap, LineJoin)>,
    pub glow: Option<(Color32, f32)>,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct ScrollData {
    pub offset_x: f32,
    pub offset_y: f32,
    pub content_width: f32,
    pub content_height: f32,
}

#[derive(Clone, Debug, Default)]
pub struct TextInputState {
    pub text: String,
    pub placeholder: String,
    pub caret_index: usize,
    pub focused: bool,
    pub style: TextStyle,
}

pub trait CustomControl: Send + Sync {
    fn measure(
        &self,
        known: taffy::Size<Option<f32>>,
        available: taffy::Size<AvailableSpace>,
        text: &mut TextEngine,
    ) -> taffy::Size<f32>;

    fn paint(&self, bounds: Rect, list: &mut DisplayList, text: &mut TextEngine);

    fn needs_frames(&self) -> bool {
        false
    }
}

pub enum NodeKind {
    Container {
        bg: Option<Brush>,
        border: Option<BorderStyle>,
        radii: [f32; 4],
        shadow: Option<BoxShadow>,
    },
    Text(Box<TextNodeData>),
    Icon {
        codepoint: char,
        size: f32,
        color: Color32,
    },
    Image(ImageNodeData),
    Vector(Box<VectorNodeData>),
    ScrollView(ScrollData),
    TextInput(TextInputState),
    Custom(Box<dyn CustomControl>),
}

pub struct UiNode {
    pub parent: Option<NodeId>,
    pub children: Vec<NodeId>,
    pub visible: bool,
    pub hit_test_visible: bool,
    pub focusable: bool,
    pub cursor: CursorKind,
    pub style: Style,
    saved_display: Display,
    pub taffy_node: taffy::NodeId,
    /// Arranged rect in parent-local coordinates.
    pub layout: Rect,
    /// Arranged rect in window-local coordinates (accumulated without `NodeTransform`).
    pub window_rect: Rect,
    pub transform: NodeTransform,
    pub clip_to_bounds: bool,
    pub custom_clip: Option<ClipShape>,
    pub kind: NodeKind,
    pub dirty: DirtyFlags,
    pub handlers: EventHandlers,
}

/// Retained 2D UI scene tree with `taffy` layout, dirty tracking, and hit-testing.
pub struct Scene {
    pub nodes: SlotMap<NodeId, UiNode>,
    pub taffy: TaffyTree<NodeId>,
    pub root: NodeId,
    pub hovered_path: Vec<NodeId>,
    pub captured_node: Option<NodeId>,
    pub focused_node: Option<NodeId>,
    last_available: [f32; 2],
}

impl Default for Scene {
    fn default() -> Self {
        Self::new()
    }
}

impl Scene {
    pub fn new() -> Self {
        let mut nodes = SlotMap::with_key();
        let mut taffy: TaffyTree<NodeId> = TaffyTree::new();
        let root_style = Style::default();
        let root_taffy = taffy.new_leaf(root_style.clone()).expect("taffy root");
        let root = nodes.insert(UiNode {
            parent: None,
            children: Vec::new(),
            visible: true,
            hit_test_visible: true,
            focusable: false,
            cursor: CursorKind::Default,
            saved_display: root_style.display,
            style: root_style,
            taffy_node: root_taffy,
            layout: Rect::ZERO,
            window_rect: Rect::ZERO,
            transform: NodeTransform::default(),
            clip_to_bounds: false,
            custom_clip: None,
            kind: NodeKind::Container {
                bg: None,
                border: None,
                radii: [0.0; 4],
                shadow: None,
            },
            dirty: DirtyFlags::all(),
            handlers: EventHandlers::default(),
        });
        let _ = taffy.set_node_context(root_taffy, Some(root));
        Self {
            nodes,
            taffy,
            root,
            hovered_path: Vec::new(),
            captured_node: None,
            focused_node: None,
            last_available: [0.0, 0.0],
        }
    }

    pub fn add_node(&mut self, parent: NodeId, style: Style, kind: NodeKind) -> NodeId {
        let saved_display = style.display;
        let taffy_node = self
            .taffy
            .new_leaf(style.clone())
            .expect("taffy leaf alloc");
        let id = self.nodes.insert(UiNode {
            parent: Some(parent),
            children: Vec::new(),
            visible: saved_display != Display::None,
            hit_test_visible: true,
            focusable: false,
            cursor: CursorKind::Default,
            style,
            saved_display,
            taffy_node,
            layout: Rect::ZERO,
            window_rect: Rect::ZERO,
            transform: NodeTransform::default(),
            clip_to_bounds: false,
            custom_clip: None,
            kind,
            dirty: DirtyFlags::all(),
            handlers: EventHandlers::default(),
        });
        let _ = self.taffy.set_node_context(taffy_node, Some(id));
        if let Some(p) = self.nodes.get_mut(parent) {
            p.children.push(id);
            let p_taffy = p.taffy_node;
            let _ = self.taffy.add_child(p_taffy, taffy_node);
        }
        self.mark_dirty(id, DirtyFlags::LAYOUT | DirtyFlags::PAINT);
        id
    }

    pub fn remove_node(&mut self, id: NodeId) {
        if id == self.root {
            return;
        }
        if let Some(node) = self.nodes.get(id) {
            let children = node.children.clone();
            for child in children {
                self.remove_node(child);
            }
        }
        if let Some(node) = self.nodes.remove(id) {
            if let Some(parent_id) = node.parent {
                if let Some(parent) = self.nodes.get_mut(parent_id) {
                    parent.children.retain(|&c| c != id);
                }
                self.mark_dirty(parent_id, DirtyFlags::LAYOUT | DirtyFlags::PAINT);
            }
            let _ = self.taffy.remove(node.taffy_node);
        }
        self.hovered_path.retain(|&h| h != id);
        if self.captured_node == Some(id) {
            self.captured_node = None;
        }
        if self.focused_node == Some(id) {
            self.focused_node = None;
        }
    }

    pub fn set_visible(&mut self, id: NodeId, visible: bool) {
        let Some(node) = self.nodes.get_mut(id) else {
            return;
        };
        if node.visible == visible {
            return;
        }
        node.visible = visible;
        if visible {
            if node.saved_display == Display::None {
                node.saved_display = Display::Flex;
            }
            node.style.display = node.saved_display;
        } else {
            if node.style.display != Display::None {
                node.saved_display = node.style.display;
            }
            node.style.display = Display::None;
        }
        let taffy_node = node.taffy_node;
        let style = node.style.clone();
        let _ = self.taffy.set_style(taffy_node, style);
        self.mark_dirty(id, DirtyFlags::LAYOUT | DirtyFlags::PAINT);
    }

    pub fn set_style(&mut self, id: NodeId, style: Style) {
        let Some(node) = self.nodes.get_mut(id) else {
            return;
        };
        let mut applied = style;
        if applied.display != Display::None {
            node.saved_display = applied.display;
        }
        if !node.visible {
            applied.display = Display::None;
        }
        node.style = applied.clone();
        let taffy_node = node.taffy_node;
        let _ = self.taffy.set_style(taffy_node, applied);
        self.mark_dirty(id, DirtyFlags::LAYOUT | DirtyFlags::PAINT);
    }

    pub fn set_transform(&mut self, id: NodeId, transform: NodeTransform) {
        if let Some(node) = self.nodes.get_mut(id) {
            node.transform = transform;
            self.mark_dirty(id, DirtyFlags::TRANSFORM);
        }
    }

    pub fn set_text(&mut self, id: NodeId, text: impl Into<String>) {
        let new_text = text.into();
        if let Some(node) = self.nodes.get_mut(id)
            && let NodeKind::Text(ref mut data) = node.kind
            && data.text != new_text
        {
            data.text = new_text;
            data.cached_layout = None;
            data.cached_max_width = None;
            self.mark_dirty(id, DirtyFlags::LAYOUT | DirtyFlags::PAINT);
        }
    }

    pub fn mark_dirty(&mut self, id: NodeId, flags: DirtyFlags) {
        if flags.contains(DirtyFlags::LAYOUT)
            && let Some(node) = self.nodes.get(id)
        {
            let _ = self.taffy.mark_dirty(node.taffy_node);
        }
        let mut cur = Some(id);
        while let Some(nid) = cur {
            if let Some(node) = self.nodes.get_mut(nid) {
                node.dirty |= flags;
                cur = node.parent;
            } else {
                break;
            }
        }
    }

    pub fn is_layout_dirty(&self) -> bool {
        self.nodes
            .get(self.root)
            .map(|n| n.dirty.contains(DirtyFlags::LAYOUT))
            .unwrap_or(false)
    }

    /// Runs `taffy` layout only when `LAYOUT` is dirty or available viewport changed.
    pub fn layout(&mut self, available_w: f32, available_h: f32, text_engine: &mut TextEngine) {
        let size_changed = (self.last_available[0] - available_w).abs() > 0.01
            || (self.last_available[1] - available_h).abs() > 0.01;
        if !self.is_layout_dirty() && !size_changed {
            return;
        }
        self.last_available = [available_w, available_h];

        let root_taffy = self.nodes[self.root].taffy_node;
        let nodes = &mut self.nodes;

        let available = taffy::Size {
            width: AvailableSpace::Definite(available_w.max(0.0)),
            height: AvailableSpace::Definite(available_h.max(0.0)),
        };

        let _ = self.taffy.compute_layout_with_measure(
            root_taffy,
            available,
            |inputs: LayoutInput,
             _taffy_id: taffy::NodeId,
             ctx: Option<&mut NodeId>,
             style: &Style|
             -> LayoutOutput {
                if inputs.run_mode == RunMode::PerformHiddenLayout {
                    return LayoutOutput::HIDDEN;
                }
                let Some(&mut node_id) = ctx else {
                    return LayoutOutput::from_outer_size(taffy::Size::ZERO);
                };
                compute_leaf_layout(
                    inputs,
                    style,
                    |_, _| 0.0,
                    |known_dimensions, avail| measure_leaf_node(nodes, node_id, known_dimensions, avail, text_engine),
                )
            },
        );

        self.sync_taffy_layouts(self.root, 0.0, 0.0);
    }

    fn sync_taffy_layouts(&mut self, id: NodeId, parent_wx: f32, parent_wy: f32) {
        let Some(node) = self.nodes.get(id) else {
            return;
        };
        let taffy_node = node.taffy_node;
        let visible = node.visible;
        let children = node.children.clone();

        let (rect, wx, wy) = if visible {
            let l = self.taffy.layout(taffy_node).copied().unwrap_or_default();
            let r = Rect::new(l.location.x, l.location.y, l.size.width, l.size.height);
            (r, parent_wx + r.x, parent_wy + r.y)
        } else {
            (Rect::ZERO, parent_wx, parent_wy)
        };

        if let Some(node_mut) = self.nodes.get_mut(id) {
            node_mut.layout = rect;
            node_mut.window_rect = Rect::new(wx, wy, rect.width, rect.height);
            node_mut.dirty.remove(DirtyFlags::LAYOUT);
        }

        if visible {
            for child in children {
                self.sync_taffy_layouts(child, wx, wy);
            }
        } else {
            for child in children {
                self.clear_hidden_layouts(child);
            }
        }
    }

    fn clear_hidden_layouts(&mut self, id: NodeId) {
        let Some(node) = self.nodes.get_mut(id) else {
            return;
        };
        node.layout = Rect::ZERO;
        node.window_rect = Rect::ZERO;
        node.dirty.remove(DirtyFlags::LAYOUT);
        let children = node.children.clone();
        for child in children {
            self.clear_hidden_layouts(child);
        }
    }

    /// Emits a fresh shared `DisplayList` for the retained tree without re-running `taffy`.
    pub fn paint(&mut self, text_engine: &mut TextEngine) -> DisplayList {
        let mut list = DisplayList::new();
        self.paint_node(self.root, [0.0, 0.0], &mut list, text_engine);
        list
    }

    fn paint_node(
        &mut self,
        id: NodeId,
        parent_origin: [f32; 2],
        list: &mut DisplayList,
        text_engine: &mut TextEngine,
    ) {
        let Some(visible) = self.nodes.get(id).map(|n| n.visible) else {
            return;
        };
        if !visible {
            return;
        }

        let (layout, transform, clip_to_bounds, custom_clip, children) = {
            let n = &mut self.nodes[id];
            n.dirty.remove(DirtyFlags::PAINT | DirtyFlags::TRANSFORM);
            (
                n.layout,
                n.transform,
                n.clip_to_bounds,
                n.custom_clip.clone(),
                n.children.clone(),
            )
        };

        if transform.opacity <= 0.0 {
            return;
        }

        let rect = Rect::new(
            parent_origin[0] + layout.x,
            parent_origin[1] + layout.y,
            layout.width,
            layout.height,
        );

        let pushed_layer = !transform.is_identity();
        if pushed_layer {
            list.push(DisplayCommand::PushLayer {
                opacity: transform.opacity.clamp(0.0, 1.0),
                transform: transform.to_affine(rect),
            });
        }

        let mut clip_count = 0usize;
        if let Some(clip) = custom_clip {
            list.push(DisplayCommand::PushClip(offset_clip_shape(
                clip,
                rect.x,
                rect.y,
            )));
            clip_count += 1;
        } else if clip_to_bounds {
            list.push(DisplayCommand::PushClip(ClipShape::Rect(rect)));
            clip_count += 1;
        }

        let mut child_origin = [rect.x, rect.y];
        {
            let node = &mut self.nodes[id];
            match &mut node.kind {
                NodeKind::Container {
                    bg,
                    border,
                    radii,
                    shadow,
                } => {
                    if let Some(brush) = bg.clone() {
                        list.push(DisplayCommand::FillRoundedRect {
                            rect,
                            radii: *radii,
                            brush,
                            shadow: *shadow,
                        });
                    } else if let Some(sh) = *shadow {
                        list.push(DisplayCommand::FillRoundedRect {
                            rect,
                            radii: *radii,
                            brush: Brush::Solid(Color32::TRANSPARENT),
                            shadow: Some(sh),
                        });
                    }
                    if let Some(b) = border.clone() {
                        list.push(DisplayCommand::StrokeRoundedRect {
                            rect,
                            radii: *radii,
                            brush: b.brush,
                            width: b.width,
                        });
                    }
                }
                NodeKind::Text(data) => {
                    let max_w = (rect.width > 0.0).then_some(rect.width);
                    let needs_rebuild = data.cached_layout.is_none()
                        || data.cached_max_width.map(|w| (w - rect.width).abs() > 0.25).unwrap_or(max_w.is_some());
                    if needs_rebuild {
                        data.cached_layout =
                            Some(text_engine.layout_text(&data.text, &data.style, max_w));
                        data.cached_max_width = max_w;
                    }
                    if let Some(ref laid) = data.cached_layout {
                        for run in &laid.runs {
                            let glyphs = run
                                .glyphs
                                .iter()
                                .map(|g| crate::display_list::PositionedGlyph {
                                    glyph_key: g.glyph_key,
                                    x: rect.x + g.x,
                                    y: rect.y + g.y,
                                })
                                .collect();
                            list.push(DisplayCommand::DrawGlyphRun {
                                color: run.color,
                                glyphs,
                            });
                        }
                    }
                }
                NodeKind::Icon {
                    codepoint,
                    size,
                    color,
                } => {
                    let mut s = String::with_capacity(4);
                    s.push(*codepoint);
                    let style = TextStyle {
                        font_family: "icons".to_string(),
                        font_size: *size,
                        color: *color,
                        ..TextStyle::default()
                    };
                    let laid = text_engine.layout_text(&s, &style, None);
                    for run in &laid.runs {
                        let glyphs = run
                            .glyphs
                            .iter()
                            .map(|g| crate::display_list::PositionedGlyph {
                                glyph_key: g.glyph_key,
                                x: rect.x + g.x,
                                y: rect.y + g.y,
                            })
                            .collect();
                        list.push(DisplayCommand::DrawGlyphRun {
                            color: run.color,
                            glyphs,
                        });
                    }
                }
                NodeKind::Image(img) => {
                    list.push(DisplayCommand::DrawTexturedQuad {
                        dst: rect,
                        uv: img.uv,
                        texture: img.texture,
                        tint: img.tint,
                        filter: img.filter,
                        radii: img.radii,
                    });
                }
                NodeKind::Vector(vec_data) => {
                    if let Some(brush) = vec_data.fill.clone() {
                        list.push(DisplayCommand::FillPath {
                            path: offset_vector_path(&vec_data.path, rect.x, rect.y),
                            brush,
                            even_odd: vec_data.even_odd,
                        });
                    }
                    if let Some((brush, width, cap, join)) = vec_data.stroke.clone() {
                        list.push(DisplayCommand::StrokePath {
                            path: offset_vector_path(&vec_data.path, rect.x, rect.y),
                            brush,
                            width,
                            cap,
                            join,
                            glow: vec_data.glow,
                        });
                    }
                }
                NodeKind::ScrollView(scroll) => {
                    list.push(DisplayCommand::PushClip(ClipShape::Rect(rect)));
                    clip_count += 1;
                    child_origin = [rect.x - scroll.offset_x, rect.y - scroll.offset_y];
                }
                NodeKind::TextInput(input) => {
                    let display_text = if input.text.is_empty() {
                        &input.placeholder
                    } else {
                        &input.text
                    };
                    if !display_text.is_empty() {
                        let mut style = input.style.clone();
                        if input.text.is_empty() {
                            style.color = style.color.scale_alpha(0.5);
                        }
                        let laid = text_engine.layout_text(
                            display_text,
                            &style,
                            (rect.width > 0.0).then_some(rect.width),
                        );
                        for run in &laid.runs {
                            let glyphs = run
                                .glyphs
                                .iter()
                                .map(|g| crate::display_list::PositionedGlyph {
                                    glyph_key: g.glyph_key,
                                    x: rect.x + g.x,
                                    y: rect.y + g.y,
                                })
                                .collect();
                            list.push(DisplayCommand::DrawGlyphRun {
                                color: run.color,
                                glyphs,
                            });
                        }
                    }
                }
                NodeKind::Custom(ctrl) => {
                    ctrl.paint(rect, list, text_engine);
                }
            }
        }

        for child in children {
            self.paint_node(child, child_origin, list, text_engine);
        }

        for _ in 0..clip_count {
            list.push(DisplayCommand::PopClip);
        }
        if pushed_layer {
            list.push(DisplayCommand::PopLayer);
        }
    }

    pub fn needs_frames(&self) -> bool {
        self.nodes.values().any(|n| {
            n.visible
                && matches!(&n.kind, NodeKind::Custom(ctrl) if ctrl.needs_frames())
        })
    }

    /// Reverse paint-order DFS hit-testing respecting inverse `NodeTransform`,
    /// `custom_clip`, `clip_to_bounds`, `visible`, and `hit_test_visible`.
    pub fn hit_test(&self, px: f32, py: f32) -> Option<NodeId> {
        self.hit_test_path(px, py).last().copied()
    }

    pub fn hit_test_path(&self, px: f32, py: f32) -> Vec<NodeId> {
        let mut path = Vec::new();
        self.hit_test_node(self.root, [px, py], [0.0, 0.0], &mut path);
        path
    }

    fn hit_test_node(
        &self,
        id: NodeId,
        point: [f32; 2],
        parent_origin: [f32; 2],
        path: &mut Vec<NodeId>,
    ) -> bool {
        let Some(node) = self.nodes.get(id) else {
            return false;
        };
        if !node.visible || !node.hit_test_visible {
            return false;
        }

        let rect = Rect::new(
            parent_origin[0] + node.layout.x,
            parent_origin[1] + node.layout.y,
            node.layout.width,
            node.layout.height,
        );

        let local_pt = if node.transform.is_identity() {
            point
        } else if let Some(inv) = node.transform.to_affine(rect).inverse() {
            inv.transform_point(point[0], point[1])
        } else {
            return false;
        };

        if let Some(ref clip) = node.custom_clip {
            let offset_clip = offset_clip_shape(clip.clone(), rect.x, rect.y);
            if !offset_clip.contains(local_pt[0], local_pt[1]) {
                return false;
            }
        } else if node.clip_to_bounds && !rect.contains(local_pt[0], local_pt[1]) {
            return false;
        }

        let child_origin = match node.kind {
            NodeKind::ScrollView(scroll) => [rect.x - scroll.offset_x, rect.y - scroll.offset_y],
            _ => [rect.x, rect.y],
        };

        path.push(id);
        for &child in node.children.iter().rev() {
            if self.hit_test_node(child, local_pt, child_origin, path) {
                return true;
            }
        }

        if !node.handlers.transparent_to_hit && rect.contains(local_pt[0], local_pt[1]) {
            return true;
        }

        path.pop();
        false
    }

    pub fn set_pointer_capture(&mut self, id: Option<NodeId>) {
        self.captured_node = id;
    }

    pub fn dispatch_pointer_move(&mut self, x: f32, y: f32) -> Option<NodeId> {
        if let Some(captured) = self.captured_node {
            let mut ev = PointerEvent::new(x, y);
            if let Some(cb) = self
                .nodes
                .get(captured)
                .and_then(|n| n.handlers.on_pointer_move.clone())
            {
                cb(captured, &mut ev);
            }
            return Some(captured);
        }

        let new_path = self.hit_test_path(x, y);
        let old_path = std::mem::replace(&mut self.hovered_path, new_path.clone());

        for &old_id in old_path.iter().rev() {
            if !new_path.contains(&old_id)
                && let Some(cb) = self
                    .nodes
                    .get(old_id)
                    .and_then(|n| n.handlers.on_pointer_exit.clone())
            {
                cb(old_id);
            }
        }
        for &new_id in &new_path {
            if !old_path.contains(&new_id)
                && let Some(cb) = self
                    .nodes
                    .get(new_id)
                    .and_then(|n| n.handlers.on_pointer_enter.clone())
            {
                cb(new_id);
            }
        }

        let mut ev = PointerEvent::new(x, y);
        for &id in new_path.iter().rev() {
            if let Some(cb) = self
                .nodes
                .get(id)
                .and_then(|n| n.handlers.on_pointer_move.clone())
            {
                cb(id, &mut ev);
                if ev.handled {
                    break;
                }
            }
        }

        new_path.last().copied()
    }

    pub fn dispatch_pointer_down(&mut self, x: f32, y: f32, button: PointerButton) -> Option<NodeId> {
        let target = self.captured_node.or_else(|| self.hit_test(x, y));
        let path = if let Some(cap) = self.captured_node {
            vec![cap]
        } else {
            self.hit_test_path(x, y)
        };
        let mut ev = PointerEvent {
            x,
            y,
            button: Some(button),
            wheel_delta: [0.0, 0.0],
            handled: false,
        };
        for &id in path.iter().rev() {
            if let Some(cb) = self
                .nodes
                .get(id)
                .and_then(|n| n.handlers.on_pointer_down.clone())
            {
                cb(id, &mut ev);
                if ev.handled {
                    break;
                }
            }
        }
        target
    }

    pub fn dispatch_pointer_up(&mut self, x: f32, y: f32, button: PointerButton) -> Option<NodeId> {
        let target = self.captured_node.or_else(|| self.hit_test(x, y));
        let path = if let Some(cap) = self.captured_node {
            vec![cap]
        } else {
            self.hit_test_path(x, y)
        };
        let mut ev = PointerEvent {
            x,
            y,
            button: Some(button),
            wheel_delta: [0.0, 0.0],
            handled: false,
        };
        for &id in path.iter().rev() {
            if let Some(cb) = self
                .nodes
                .get(id)
                .and_then(|n| n.handlers.on_pointer_up.clone())
            {
                cb(id, &mut ev);
                if ev.handled {
                    break;
                }
            }
        }
        target
    }
}

fn measure_leaf_node(
    nodes: &mut SlotMap<NodeId, UiNode>,
    node_id: NodeId,
    known_dimensions: taffy::Size<Option<f32>>,
    available: taffy::Size<AvailableSpace>,
    text_engine: &mut TextEngine,
) -> taffy::Size<f32> {
    let Some(node) = nodes.get_mut(node_id) else {
        return taffy::Size::ZERO;
    };
    let max_width = known_dimensions.width.or(match available.width {
        AvailableSpace::Definite(w) => Some(w),
        _ => None,
    });
    match &mut node.kind {
        NodeKind::Text(data) => {
            let (w, h) = text_engine.measure_text(&data.text, &data.style, max_width);
            taffy::Size {
                width: w.ceil(),
                height: h.ceil(),
            }
        }
        NodeKind::Icon {
            codepoint, size, ..
        } => {
            let mut s = String::with_capacity(4);
            s.push(*codepoint);
            let style = TextStyle {
                font_family: "icons".to_string(),
                font_size: *size,
                ..TextStyle::default()
            };
            let (w, h) = text_engine.measure_text(&s, &style, None);
            taffy::Size {
                width: w.ceil().max(*size),
                height: h.ceil().max(*size),
            }
        }
        NodeKind::Image(img) => taffy::Size {
            width: img.intrinsic_size[0],
            height: img.intrinsic_size[1],
        },
        NodeKind::Custom(ctrl) => ctrl.measure(known_dimensions, available, text_engine),
        NodeKind::TextInput(input) => {
            let sample = if input.text.is_empty() {
                if input.placeholder.is_empty() {
                    "M"
                } else {
                    &input.placeholder
                }
            } else {
                &input.text
            };
            let (w, h) = text_engine.measure_text(sample, &input.style, max_width);
            taffy::Size {
                width: w.ceil(),
                height: h.ceil().max(input.style.font_size * 1.3),
            }
        }
        _ => taffy::Size::ZERO,
    }
}

fn offset_clip_shape(clip: ClipShape, dx: f32, dy: f32) -> ClipShape {
    match clip {
        ClipShape::Rect(r) => ClipShape::Rect(Rect::new(r.x + dx, r.y + dy, r.width, r.height)),
        ClipShape::RoundedRect { rect, radii } => ClipShape::RoundedRect {
            rect: Rect::new(rect.x + dx, rect.y + dy, rect.width, rect.height),
            radii,
        },
        ClipShape::NotchOutline { x, y, w, h, r, ear } => ClipShape::NotchOutline {
            x: x + dx,
            y: y + dy,
            w,
            h,
            r,
            ear,
        },
        ClipShape::Path(path) => ClipShape::Path(offset_vector_path(&path, dx, dy)),
    }
}

fn offset_vector_path(path: &VectorPath, dx: f32, dy: f32) -> VectorPath {
    if dx == 0.0 && dy == 0.0 {
        return path.clone();
    }
    use crate::display_list::PathSegment;
    let segments = path
        .segments
        .iter()
        .map(|&seg| match seg {
            PathSegment::MoveTo([x, y]) => PathSegment::MoveTo([x + dx, y + dy]),
            PathSegment::LineTo([x, y]) => PathSegment::LineTo([x + dx, y + dy]),
            PathSegment::QuadTo([cx, cy], [x, y]) => {
                PathSegment::QuadTo([cx + dx, cy + dy], [x + dx, y + dy])
            }
            PathSegment::CubicTo([c1x, c1y], [c2x, c2y], [x, y]) => {
                PathSegment::CubicTo([c1x + dx, c1y + dy], [c2x + dx, c2y + dy], [x + dx, y + dy])
            }
            PathSegment::ArcTo {
                rx,
                ry,
                x_rot_deg,
                large_arc,
                sweep_cw,
                end: [x, y],
            } => PathSegment::ArcTo {
                rx,
                ry,
                x_rot_deg,
                large_arc,
                sweep_cw,
                end: [x + dx, y + dy],
            },
            PathSegment::Close => PathSegment::Close,
        })
        .collect();
    VectorPath::from_segments(segments)
}

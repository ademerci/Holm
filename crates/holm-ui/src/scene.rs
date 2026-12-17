//! Retained 2D UI scene tree backed by `SlotMap<NodeId, UiNode>` and `taffy::TaffyTree<NodeId>`,
//! with `DirtyFlags` (`LAYOUT | PAINT | TRANSFORM`), zero-cost hidden subtrees (`Display::None`),
//! reverse paint-order DFS hit-testing, pointer capture, and hover enter/exit diffing.

use std::borrow::Cow;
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
    /// Top-left / bottom-right corner resize.
    NwseResize,
    /// Top-right / bottom-left corner resize.
    NeswResize,
    Grab,
    Grabbing,
    Crosshair,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum KeyCode {
    Left,
    Right,
    Up,
    Down,
    Home,
    End,
    Backspace,
    Delete,
    Enter,
    Escape,
    Tab,
    Space,
    A,
    C,
    V,
    X,
    Z,
    Y,
    F11,
    Insert,
    Char(char),
    Other(u32),
}

bitflags! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Hash)]
    pub struct Modifiers: u8 {
        const SHIFT = 0b0001;
        const CTRL  = 0b0010;
        const ALT   = 0b0100;
        const SUPER = 0b1000;
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeyEvent {
    pub key: KeyCode,
    pub modifiers: Modifiers,
    pub handled: bool,
}

impl KeyEvent {
    pub fn new(key: KeyCode, modifiers: Modifiers) -> Self {
        Self {
            key,
            modifiers,
            handled: false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct KeyDispatchResult {
    pub handled: bool,
    pub text_changed: bool,
    pub submitted: bool,
    pub escaped: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextInputEvent<'a> {
    pub text: &'a str,
    pub handled: bool,
}

pub trait ClipboardBridge {
    fn get_text(&mut self) -> Option<String>;
    fn set_text(&mut self, text: &str);
}

#[derive(Clone, Copy, Debug, Default)]
pub struct NoClipboardBridge;

impl ClipboardBridge for NoClipboardBridge {
    fn get_text(&mut self) -> Option<String> {
        None
    }

    fn set_text(&mut self, _text: &str) {}
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PointerButton {
    Left,
    Middle,
    Right,
    /// The mouse's back side button (XButton1, X11 button 8, `BTN_SIDE`).
    Back,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PointerEvent {
    pub x: f32,
    pub y: f32,
    pub button: Option<PointerButton>,
    pub wheel_delta: [f32; 2],
    pub handled: bool,
    pub target_rect: Rect,
    pub capture: Option<bool>,
}

impl PointerEvent {
    pub fn new(x: f32, y: f32) -> Self {
        Self {
            x,
            y,
            button: None,
            wheel_delta: [0.0, 0.0],
            handled: false,
            target_rect: Rect::ZERO,
            capture: None,
        }
    }
}

pub type HoverCallback = Arc<dyn Fn(NodeId) + Send + Sync>;
pub type PointerCallback = Arc<dyn Fn(NodeId, &mut PointerEvent) + Send + Sync>;
pub type FocusCallback = Arc<dyn Fn(NodeId) + Send + Sync>;
pub type KeyCallback = Arc<dyn Fn(NodeId, &mut KeyEvent) + Send + Sync>;
pub type TextInputCallback = Arc<dyn Fn(NodeId, &mut TextInputEvent<'_>) + Send + Sync>;
pub type TextChangeCallback = Arc<dyn Fn(NodeId, &str) + Send + Sync>;
pub type TextSubmitCallback = Arc<dyn Fn(NodeId, &str) + Send + Sync>;

#[derive(Default)]
pub struct EventHandlers {
    pub transparent_to_hit: bool,
    pub on_pointer_enter: Option<HoverCallback>,
    pub on_pointer_exit: Option<HoverCallback>,
    pub on_pointer_down: Option<PointerCallback>,
    pub on_pointer_move: Option<PointerCallback>,
    pub on_pointer_up: Option<PointerCallback>,
    pub on_click: Option<PointerCallback>,
    pub on_wheel: Option<PointerCallback>,
    pub on_focus: Option<FocusCallback>,
    pub on_blur: Option<FocusCallback>,
    pub on_key_down: Option<KeyCallback>,
    pub on_text_input: Option<TextInputCallback>,
    pub on_change: Option<TextChangeCallback>,
    pub on_submit: Option<TextSubmitCallback>,
    pub on_escape: Option<FocusCallback>,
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
    /// A person's own text (a name, a message): shown as typed, never translated.
    pub verbatim: bool,
}

impl TextNodeData {
    pub fn new(text: impl Into<String>, style: TextStyle) -> Self {
        Self {
            text: text.into(),
            style,
            cached_layout: None,
            cached_max_width: None,
            verbatim: false,
        }
    }

    /// Text node for a person's own text, which must not be translated.
    pub fn verbatim(text: impl Into<String>, style: TextStyle) -> Self {
        Self {
            verbatim: true,
            ..Self::new(text, style)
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
    pub selection_anchor: Option<usize>,
    pub focused: bool,
    pub style: TextStyle,
    pub password_char: Option<char>,
    pub multiline: bool,
    pub submit_on_enter: bool,
    pub max_length: Option<usize>,
    pub scroll_offset_x: f32,
    /// Multiline: how far the text is scrolled up to keep the caret in view.
    pub scroll_offset_y: f32,
    pub caret_color: Option<Color32>,
    pub selection_color: Option<Color32>,
    pub cached_layout: Option<TextLayout>,
    /// (text, caret) before each edit, for Ctrl+Z / Ctrl+Y.
    pub undo_stack: Vec<(String, usize)>,
    pub redo_stack: Vec<(String, usize)>,
    pub last_edit: EditKind,
}

/// Consecutive edits of the same kind (typing a word, holding Backspace) undo as one step.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum EditKind {
    #[default]
    None,
    Typing,
    Deleting,
}

const UNDO_LIMIT: usize = 100;

impl TextInputState {
    /// Returns the text to display/measure: placeholder when empty, `password_char` repeated
    /// per Unicode scalar when masked, or `text` otherwise.
    pub fn display_string(&self) -> Cow<'_, str> {
        if self.text.is_empty() {
            Cow::Borrowed(&self.placeholder)
        } else if let Some(mask) = self.password_char {
            Cow::Owned(std::iter::repeat_n(mask, self.text.chars().count()).collect())
        } else {
            Cow::Borrowed(&self.text)
        }
    }

    pub fn clamp_indices(&mut self) {
        self.caret_index = clamp_to_char_boundary(&self.text, self.caret_index);
        if let Some(anchor) = self.selection_anchor {
            let clamped = clamp_to_char_boundary(&self.text, anchor);
            self.selection_anchor = if clamped == self.caret_index {
                None
            } else {
                Some(clamped)
            };
        }
    }

    pub fn selection_range(&self) -> Option<(usize, usize)> {
        let anchor = self.selection_anchor?;
        let a = clamp_to_char_boundary(&self.text, anchor);
        let c = clamp_to_char_boundary(&self.text, self.caret_index);
        if a == c {
            None
        } else {
            Some((a.min(c), a.max(c)))
        }
    }

    pub fn selected_text(&self) -> Option<&str> {
        let (s, e) = self.selection_range()?;
        self.text.get(s..e)
    }

    fn delete_selection(&mut self) -> bool {
        let Some((s, e)) = self.selection_range() else {
            return false;
        };
        self.text.drain(s..e);
        self.caret_index = s;
        self.selection_anchor = None;
        self.cached_layout = None;
        true
    }

    fn insert_text(&mut self, insert: &str) -> bool {
        self.clamp_indices();
        let mut changed = self.delete_selection();
        let clipped: Cow<'_, str> = if let Some(max_len) = self.max_length {
            let current_chars = self.text.chars().count();
            let remaining = max_len.saturating_sub(current_chars);
            if remaining == 0 {
                Cow::Borrowed("")
            } else {
                Cow::Owned(insert.chars().take(remaining).collect())
            }
        } else {
            Cow::Borrowed(insert)
        };
        if !clipped.is_empty() {
            self.text.insert_str(self.caret_index, &clipped);
            self.caret_index += clipped.len();
            changed = true;
        }
        self.selection_anchor = None;
        if changed {
            self.cached_layout = None;
        }
        changed
    }

    /// Runs `f`, an edit; when it changed the text, remembers the text before it for undo.
    fn edit(&mut self, kind: EditKind, f: impl FnOnce(&mut Self) -> bool) -> bool {
        let before = (self.text.clone(), self.caret_index);
        if !f(self) {
            return false;
        }
        if kind == EditKind::None || kind != self.last_edit {
            self.undo_stack.push(before);
            if self.undo_stack.len() > UNDO_LIMIT {
                self.undo_stack.remove(0);
            }
        }
        self.redo_stack.clear();
        self.last_edit = kind;
        true
    }

    fn restore(&mut self, from_undo: bool) -> bool {
        let (take, keep) = if from_undo {
            (&mut self.undo_stack, &mut self.redo_stack)
        } else {
            (&mut self.redo_stack, &mut self.undo_stack)
        };
        let Some((text, caret)) = take.pop() else {
            return false;
        };
        keep.push((std::mem::replace(&mut self.text, text), self.caret_index));
        self.caret_index = caret;
        self.selection_anchor = None;
        self.last_edit = EditKind::None;
        self.cached_layout = None;
        self.clamp_indices();
        true
    }

    pub fn undo(&mut self) -> bool {
        self.restore(true)
    }

    pub fn redo(&mut self) -> bool {
        self.restore(false)
    }

    /// Moves the caret to `target`; with `extend` the selection grows from where it was.
    fn move_caret(&mut self, target: usize, extend: bool) {
        if extend {
            if self.selection_anchor.is_none() {
                self.selection_anchor = Some(self.caret_index);
            }
        } else {
            self.selection_anchor = None;
        }
        self.caret_index = clamp_to_char_boundary(&self.text, target);
        if self.selection_anchor == Some(self.caret_index) {
            self.selection_anchor = None;
        }
        self.last_edit = EditKind::None;
    }

    /// Deletes the selection, or `start..end` when nothing is selected.
    fn delete_range_or_selection(&mut self, start: usize, end: usize) -> bool {
        self.edit(EditKind::Deleting, |input| {
            if input.delete_selection() {
                return true;
            }
            if start >= end {
                return false;
            }
            input.text.drain(start..end);
            input.caret_index = start;
            input.selection_anchor = None;
            input.cached_layout = None;
            true
        })
    }

    /// Byte index in `text` under the local point, from the last drawn layout.
    fn hit_index(&self, lx: f32, ly: f32) -> Option<usize> {
        let laid = self.cached_layout.as_ref()?;
        let (hx, hy) = if self.multiline {
            (lx, ly + self.scroll_offset_y)
        } else {
            (lx + self.scroll_offset_x, ly)
        };
        let hit = laid.hit_test_point(hx, hy)?;
        Some(self.display_to_text_index(&laid.text, hit.byte_index))
    }

    fn display_to_text_index(&self, display: &str, byte: usize) -> usize {
        if self.password_char.is_some() {
            let clamped = clamp_to_char_boundary(display, byte);
            let scalar_idx = display[..clamped].chars().count();
            self.text
                .char_indices()
                .nth(scalar_idx)
                .map(|(b, _)| b)
                .unwrap_or(self.text.len())
        } else {
            clamp_to_char_boundary(&self.text, byte)
        }
    }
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

    /// Seconds between the frames it needs while `needs_frames`; 0 is every frame (60 fps).
    fn frame_interval_s(&self) -> f64 {
        0.0
    }
}

#[allow(clippy::large_enum_variant)]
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
    /// Shown beside the pointer after it rested on the node (`Scene::set_tooltip`).
    pub tooltip: Option<String>,
    last_auto_scroll_content: [f32; 2],
}

/// Retained 2D UI scene tree with `taffy` layout, dirty tracking, and hit-testing.
pub struct Scene {
    pub nodes: SlotMap<NodeId, UiNode>,
    pub taffy: TaffyTree<NodeId>,
    pub root: NodeId,
    pub hovered_path: Vec<NodeId>,
    pub captured_node: Option<NodeId>,
    pub focused_node: Option<NodeId>,
    pressed_path: Vec<NodeId>,
    /// Text input being drag-selected: (node, where the selection started).
    text_drag: Option<(NodeId, usize)>,
    /// Last left press, to count double and triple clicks when the host gives no count.
    last_press: Option<(std::time::Instant, [f32; 2], u8)>,
    last_available: [f32; 2],
    /// The colours of this window's tooltips; the window sets them from its design.
    pub tooltip_look: TooltipLook,
    tip: Option<Tip>,
    /// The focused text field's caret as last painted (window coordinates, before layer
    /// transforms), for the host's IME window.
    pub ime_caret: Option<Rect>,
    /// Custom nodes, the only ones that can ask for frames (`needs_frames` runs every loop).
    custom_nodes: Vec<NodeId>,
}

/// How a tooltip is drawn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TooltipLook {
    pub fill: Color32,
    pub ink: Color32,
    pub edge: Color32,
}

impl Default for TooltipLook {
    fn default() -> Self {
        Self {
            fill: Color32(0xFF24_262B),
            ink: Color32(0xFFF2_F2F2),
            edge: Color32(0x33FF_FFFF),
        }
    }
}

/// The tooltip of the node under the pointer: waiting for the pointer to rest, or showing.
struct Tip {
    owner: NodeId,
    at: [f32; 2],
    since: std::time::Instant,
    shown: bool,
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
            tooltip: None,
            last_auto_scroll_content: [0.0, 0.0],
        });
        let _ = taffy.set_node_context(root_taffy, Some(root));
        Self {
            nodes,
            taffy,
            root,
            hovered_path: Vec::new(),
            captured_node: None,
            focused_node: None,
            pressed_path: Vec::new(),
            text_drag: None,
            last_press: None,
            last_available: [0.0, 0.0],
            tooltip_look: TooltipLook::default(),
            tip: None,
            ime_caret: None,
            custom_nodes: Vec::new(),
        }
    }

    pub fn add_node(&mut self, parent: NodeId, style: Style, kind: NodeKind) -> NodeId {
        let saved_display = style.display;
        let focusable = matches!(kind, NodeKind::TextInput(_));
        let custom = matches!(kind, NodeKind::Custom(_));
        let taffy_node = self
            .taffy
            .new_leaf(style.clone())
            .expect("taffy leaf alloc");
        let id = self.nodes.insert(UiNode {
            parent: Some(parent),
            children: Vec::new(),
            visible: saved_display != Display::None,
            hit_test_visible: true,
            focusable,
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
            tooltip: None,
            last_auto_scroll_content: [0.0, 0.0],
        });
        let _ = self.taffy.set_node_context(taffy_node, Some(id));
        if custom {
            self.custom_nodes.push(id);
        }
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
        if self.focused_node == Some(id) {
            self.set_focus(None);
        }
        if let Some(node) = self.nodes.remove(id) {
            if matches!(node.kind, NodeKind::Custom(_)) {
                self.custom_nodes.retain(|&c| c != id);
            }
            if let Some(parent_id) = node.parent {
                if let Some(parent) = self.nodes.get_mut(parent_id) {
                    parent.children.retain(|&c| c != id);
                }
                self.mark_dirty(parent_id, DirtyFlags::LAYOUT | DirtyFlags::PAINT);
            }
            let _ = self.taffy.remove(node.taffy_node);
        }
        self.hovered_path.retain(|&h| h != id);
        self.pressed_path.retain(|&p| p != id);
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

        if !visible {
            if self
                .focused_node
                .is_some_and(|f| self.is_ancestor_or_self(id, f))
            {
                self.set_focus(None);
            }
            if self
                .captured_node
                .is_some_and(|c| self.is_ancestor_or_self(id, c))
            {
                self.captured_node = None;
            }
            let nodes_ref = &self.nodes;
            self.pressed_path
                .retain(|&p| !is_ancestor_or_self_in(nodes_ref, id, p));
            self.hovered_path
                .retain(|&h| !is_ancestor_or_self_in(nodes_ref, id, h));
        }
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
        // Views set the same style on every animation frame: that must not lay out again.
        if node.style == applied {
            return;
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

    /// Gives a node a tooltip (or takes it away): shown beside the pointer once it has rested there.
    pub fn set_tooltip(&mut self, id: NodeId, text: Option<&str>) {
        let text = text.filter(|t| !t.is_empty());
        let Some(node) = self.nodes.get_mut(id) else {
            return;
        };
        // Set again with the same text (a header that is refreshed): the tooltip that shows stays.
        if node.tooltip.as_deref() == text {
            return;
        }
        node.tooltip = text.map(str::to_string);
        if self.tip.as_ref().is_some_and(|t| t.owner == id) {
            self.hide_tooltip();
        }
    }

    /// The tooltip that shows now.
    pub fn shown_tooltip(&self) -> Option<&str> {
        let tip = self.tip.as_ref().filter(|t| t.shown)?;
        self.nodes.get(tip.owner)?.tooltip.as_deref()
    }

    /// A tooltip waits for the pointer to rest: the window must look again soon.
    pub fn tooltip_waiting(&self) -> bool {
        self.tip.as_ref().is_some_and(|t| !t.shown)
    }

    /// Shows the waiting tooltip when the pointer has rested for `delay`; true when it appeared.
    pub fn show_due_tooltip(&mut self, delay: std::time::Duration) -> bool {
        let Some(tip) = self.tip.as_mut().filter(|t| !t.shown && t.since.elapsed() >= delay) else {
            return false;
        };
        tip.shown = true;
        self.mark_dirty(self.root, DirtyFlags::PAINT);
        true
    }

    /// Takes the tooltip away: the pointer left, or a click, the wheel or a key came.
    pub fn hide_tooltip(&mut self) {
        if self.tip.take().is_some_and(|t| t.shown) {
            self.mark_dirty(self.root, DirtyFlags::PAINT);
        }
    }

    /// Follows the pointer: the innermost node under it that has a tooltip owns the next one.
    fn track_tooltip(&mut self, x: f32, y: f32) {
        let owner = self
            .hovered_path
            .iter()
            .rev()
            .copied()
            .find(|id| self.nodes.get(*id).is_some_and(|n| n.tooltip.is_some()));
        match (self.tip.as_mut(), owner) {
            (Some(tip), Some(owner)) if tip.owner == owner => {
                if !tip.shown {
                    tip.at = [x, y];
                }
            }
            (_, owner) => {
                self.hide_tooltip();
                self.tip = owner.map(|owner| Tip {
                    owner,
                    at: [x, y],
                    since: std::time::Instant::now(),
                    shown: false,
                });
            }
        }
    }

    fn paint_tooltip(&self, list: &mut DisplayList, text_engine: &mut TextEngine) {
        let Some(tip) = self.tip.as_ref().filter(|t| t.shown) else {
            return;
        };
        let Some(text) = self.nodes.get(tip.owner).and_then(|n| n.tooltip.as_deref()) else {
            return;
        };
        const PAD: [f32; 2] = [8.0, 5.0];
        const GAP: f32 = 4.0;
        let [win_w, win_h] = self.last_available;
        let style = TextStyle {
            font_size: 12.0,
            color: self.tooltip_look.ink,
            ..TextStyle::default()
        };
        let max_w = Some((win_w - 2.0 * (PAD[0] + GAP)).clamp(40.0, 320.0));
        let layout = text_engine.layout_text(text, &style, max_w);
        let width = layout.width.ceil() + 2.0 * PAD[0];
        let height = layout.height.ceil() + 2.0 * PAD[1];
        // Under the pointer's arrow; above it and further left where the window ends.
        let mut y = tip.at[1] + 20.0;
        if y + height > win_h - GAP {
            y = tip.at[1] - height - 8.0;
        }
        let rect = Rect {
            x: (tip.at[0] + 12.0).min(win_w - width - GAP).max(GAP),
            y: y.max(GAP),
            width,
            height,
        };
        list.push(DisplayCommand::FillRoundedRect {
            rect,
            radii: [6.0; 4],
            brush: Brush::Solid(self.tooltip_look.fill),
            shadow: None,
        });
        list.push(DisplayCommand::StrokeRoundedRect {
            rect,
            radii: [6.0; 4],
            brush: Brush::Solid(self.tooltip_look.edge),
            width: 1.0,
        });
        for run in &layout.runs {
            list.push(DisplayCommand::DrawGlyphRun {
                color: run.color,
                glyphs: run
                    .glyphs
                    .iter()
                    .map(|g| crate::display_list::PositionedGlyph {
                        glyph_key: g.glyph_key,
                        x: rect.x + PAD[0] + g.x,
                        y: rect.y + PAD[1] + g.y,
                    })
                    .collect(),
            });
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
        let is_scroll_view = matches!(node.kind, NodeKind::ScrollView(_));

        let (rect, wx, wy) = if visible {
            let l = self.taffy.layout(taffy_node).copied().unwrap_or_default();
            let r = Rect::new(l.location.x, l.location.y, l.size.width, l.size.height);
            (r, parent_wx + r.x, parent_wy + r.y)
        } else {
            (Rect::ZERO, parent_wx, parent_wy)
        };

        let mut child_wx = wx;
        let mut child_wy = wy;

        if visible && is_scroll_view {
            let mut extent_w = 0.0_f32;
            let mut extent_h = 0.0_f32;
            for &child in &children {
                if let Some(cn) = self.nodes.get(child)
                    && cn.visible
                {
                    let cl = self.taffy.layout(cn.taffy_node).copied().unwrap_or_default();
                    if cl.location.x.is_finite() && cl.size.width.is_finite() {
                        extent_w = extent_w.max((cl.location.x + cl.size.width).max(0.0));
                    }
                    if cl.location.y.is_finite() && cl.size.height.is_finite() {
                        extent_h = extent_h.max((cl.location.y + cl.size.height).max(0.0));
                    }
                }
            }

            if let Some(node_mut) = self.nodes.get_mut(id)
                && let NodeKind::ScrollView(ref mut scroll) = node_mut.kind
            {
                if !scroll.content_width.is_finite()
                    || (scroll.content_width - node_mut.last_auto_scroll_content[0]).abs() <= 1e-5
                {
                    scroll.content_width = extent_w;
                    node_mut.last_auto_scroll_content[0] = extent_w;
                }
                if !scroll.content_height.is_finite()
                    || (scroll.content_height - node_mut.last_auto_scroll_content[1]).abs()
                        <= 1e-5
                {
                    scroll.content_height = extent_h;
                    node_mut.last_auto_scroll_content[1] = extent_h;
                }

                let vw = if rect.width.is_finite() {
                    rect.width.max(0.0)
                } else {
                    0.0
                };
                let vh = if rect.height.is_finite() {
                    rect.height.max(0.0)
                } else {
                    0.0
                };
                let cw = if scroll.content_width.is_finite() {
                    scroll.content_width.max(0.0)
                } else {
                    0.0
                };
                let ch = if scroll.content_height.is_finite() {
                    scroll.content_height.max(0.0)
                } else {
                    0.0
                };
                let max_x = (cw - vw).max(0.0);
                let max_y = (ch - vh).max(0.0);

                scroll.offset_x = if scroll.offset_x.is_finite() {
                    scroll.offset_x.clamp(0.0, max_x)
                } else {
                    0.0
                };
                scroll.offset_y = if scroll.offset_y.is_finite() {
                    scroll.offset_y.clamp(0.0, max_y)
                } else {
                    0.0
                };
                child_wx = wx - scroll.offset_x;
                child_wy = wy - scroll.offset_y;
            }
        }

        if let Some(node_mut) = self.nodes.get_mut(id) {
            node_mut.layout = rect;
            node_mut.window_rect = Rect::new(wx, wy, rect.width, rect.height);
            node_mut.dirty.remove(DirtyFlags::LAYOUT);
        }

        if visible {
            for child in children {
                self.sync_taffy_layouts(child, child_wx, child_wy);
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
        self.paint_into(text_engine, &mut list);
        list
    }

    /// As `paint`, appending to `list` (a cleared list keeps its buffer).
    pub fn paint_into(&mut self, text_engine: &mut TextEngine, list: &mut DisplayList) {
        self.ime_caret = None;
        self.paint_node(self.root, [0.0, 0.0], list, text_engine);
        self.paint_tooltip(list, text_engine);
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

        let (layout, transform, clip_to_bounds) = {
            let n = &mut self.nodes[id];
            n.dirty.remove(DirtyFlags::PAINT | DirtyFlags::TRANSFORM);
            (n.layout, n.transform, n.clip_to_bounds)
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
        let custom_clip = self.nodes[id]
            .custom_clip
            .as_ref()
            .map(|clip| offset_clip_shape(clip, rect.x, rect.y));

        let pushed_layer = !transform.is_identity();
        if pushed_layer {
            list.push(DisplayCommand::PushLayer {
                opacity: transform.opacity.clamp(0.0, 1.0),
                transform: transform.to_affine(rect),
            });
        }

        let mut clip_count = 0usize;
        if let Some(clip) = custom_clip {
            list.push(DisplayCommand::PushClip(clip));
            clip_count += 1;
        } else if clip_to_bounds {
            list.push(DisplayCommand::PushClip(ClipShape::Rect(rect)));
            clip_count += 1;
        }

        let mut child_origin = [rect.x, rect.y];
        let mut caret_at = None;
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
                    let needs_rebuild = match (&data.cached_layout, data.cached_max_width) {
                        (None, _) => true,
                        (Some(_), None) => max_w.is_some(),
                        (Some(laid), Some(w)) => {
                            (w - rect.width).abs() > 0.25
                                && !same_layout_at_width(laid, &data.style, rect.width)
                        }
                    };
                    if needs_rebuild {
                        data.cached_layout = Some(if data.verbatim {
                            text_engine.layout_text_verbatim(&data.text, &data.style, max_w)
                        } else {
                            text_engine.layout_text(&data.text, &data.style, max_w)
                        });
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
                    for run in text_engine.icon_runs(*codepoint, *size, *color) {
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
                    input.clamp_indices();
                    list.push(DisplayCommand::PushClip(ClipShape::Rect(rect)));
                    clip_count += 1;

                    let mut style = input.style.clone();
                    let max_w = if input.multiline {
                        (rect.width > 0.0).then_some(rect.width)
                    } else {
                        None
                    };

                    if input.text.is_empty() {
                        input.cached_layout = None;
                        input.scroll_offset_x = 0.0;
                        if !input.placeholder.is_empty() {
                            style.color = style.color.scale_alpha(0.5);
                            let laid = text_engine.layout_text(&input.placeholder, &style, max_w);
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
                        if input.focused {
                            let caret_h = (input.style.font_size * 1.2).min(rect.height.max(1.0));
                            let caret = Rect::new(rect.x, rect.y, 1.5, caret_h);
                            caret_at = Some(caret);
                            list.push(DisplayCommand::FillRoundedRect {
                                rect: caret,
                                radii: [0.0; 4],
                                brush: Brush::Solid(
                                    input.caret_color.unwrap_or(input.style.color),
                                ),
                                shadow: None,
                            });
                        }
                    } else {
                        let display_text = input.display_string().into_owned();
                        let laid = text_engine.layout_text_verbatim(&display_text, &style, max_w);
                        input.cached_layout = Some(laid);

                        let caret_w = 1.5_f32;
                        let caret_h = (input.style.font_size * 1.2).min(rect.height.max(1.0));
                        let disp_caret =
                            text_byte_to_display_byte(input, &display_text, input.caret_index);

                        if !input.multiline {
                            let caret_x = measure_prefix_width(
                                text_engine,
                                &display_text[..disp_caret],
                                &input.style,
                            );
                            if rect.width.is_finite() && rect.width > 0.0 {
                                let visible_w = (rect.width - caret_w).max(0.0);
                                if !input.scroll_offset_x.is_finite() || input.scroll_offset_x < 0.0
                                {
                                    input.scroll_offset_x = 0.0;
                                }
                                if caret_x.is_finite() {
                                    if caret_x < input.scroll_offset_x {
                                        input.scroll_offset_x = caret_x;
                                    } else if caret_x > input.scroll_offset_x + visible_w {
                                        input.scroll_offset_x = (caret_x - visible_w).max(0.0);
                                    }
                                }
                                let total_w = measure_prefix_width(
                                    text_engine,
                                    &display_text,
                                    &input.style,
                                );
                                let max_scroll_x = if total_w.is_finite() && visible_w.is_finite() {
                                    (total_w - visible_w).max(0.0)
                                } else {
                                    0.0
                                };
                                if !input.scroll_offset_x.is_finite() {
                                    input.scroll_offset_x = 0.0;
                                }
                                input.scroll_offset_x =
                                    input.scroll_offset_x.clamp(0.0, max_scroll_x);
                            } else {
                                input.scroll_offset_x = 0.0;
                            }

                            if input.focused
                                && let Some((sel_s, sel_e)) = input.selection_range()
                            {
                                let ds = text_byte_to_display_byte(input, &display_text, sel_s);
                                let de = text_byte_to_display_byte(input, &display_text, sel_e);
                                let sx0 = measure_prefix_width(
                                    text_engine,
                                    &display_text[..ds],
                                    &input.style,
                                );
                                let sx1 = measure_prefix_width(
                                    text_engine,
                                    &display_text[..de],
                                    &input.style,
                                );
                                if sx1 > sx0 {
                                    list.push(DisplayCommand::FillRoundedRect {
                                        rect: Rect::new(
                                            rect.x + sx0 - input.scroll_offset_x,
                                            rect.y,
                                            sx1 - sx0,
                                            caret_h,
                                        ),
                                        radii: [2.0; 4],
                                        brush: Brush::Solid(
                                            input
                                                .selection_color
                                                .unwrap_or(Color32::from_argb(96, 80, 150, 255)),
                                        ),
                                        shadow: None,
                                    });
                                }
                            }

                            if let Some(ref laid) = input.cached_layout {
                                for run in &laid.runs {
                                    let glyphs = run
                                        .glyphs
                                        .iter()
                                        .map(|g| crate::display_list::PositionedGlyph {
                                            glyph_key: g.glyph_key,
                                            x: rect.x + g.x - input.scroll_offset_x,
                                            y: rect.y + g.y,
                                        })
                                        .collect();
                                    list.push(DisplayCommand::DrawGlyphRun {
                                        color: run.color,
                                        glyphs,
                                    });
                                }
                            }

                            if input.focused {
                                let caret = Rect::new(
                                    rect.x + caret_x - input.scroll_offset_x,
                                    rect.y,
                                    caret_w,
                                    caret_h,
                                );
                                caret_at = Some(caret);
                                list.push(DisplayCommand::FillRoundedRect {
                                    rect: caret,
                                    radii: [0.0; 4],
                                    brush: Brush::Solid(
                                        input.caret_color.unwrap_or(input.style.color),
                                    ),
                                    shadow: None,
                                });
                            }
                        } else {
                            input.scroll_offset_x = 0.0;
                            // Caret, selection and scroll follow the laid-out (wrapped) lines.
                            if let Some(laid) = input.cached_layout.as_ref() {
                            let caret = laid.caret_rect(disp_caret, caret_w);
                            let view_h = rect.height.max(1.0);
                            let mut sy = if input.scroll_offset_y.is_finite() {
                                input.scroll_offset_y
                            } else {
                                0.0
                            };
                            if input.focused {
                                if caret.y < sy {
                                    sy = caret.y;
                                } else if caret.y + caret.height > sy + view_h {
                                    sy = caret.y + caret.height - view_h;
                                }
                            }
                            sy = sy.clamp(0.0, (laid.height - view_h).max(0.0));

                            let mut cmds = Vec::new();
                            if input.focused
                                && let Some((sel_s, sel_e)) = input.selection_range()
                            {
                                let ds = text_byte_to_display_byte(input, &display_text, sel_s);
                                let de = text_byte_to_display_byte(input, &display_text, sel_e);
                                let sel_brush = Brush::Solid(
                                    input
                                        .selection_color
                                        .unwrap_or(Color32::from_argb(96, 80, 150, 255)),
                                );
                                for r in laid.selection_rects(ds, de) {
                                    if r.width > 0.0 {
                                        cmds.push(DisplayCommand::FillRoundedRect {
                                            rect: Rect::new(rect.x + r.x, rect.y + r.y - sy, r.width, r.height),
                                            radii: [2.0; 4],
                                            brush: sel_brush.clone(),
                                            shadow: None,
                                        });
                                    }
                                }
                            }
                            for run in &laid.runs {
                                let glyphs = run
                                    .glyphs
                                    .iter()
                                    .map(|g| crate::display_list::PositionedGlyph {
                                        glyph_key: g.glyph_key,
                                        x: rect.x + g.x,
                                        y: rect.y + g.y - sy,
                                    })
                                    .collect();
                                cmds.push(DisplayCommand::DrawGlyphRun {
                                    color: run.color,
                                    glyphs,
                                });
                            }
                            if input.focused {
                                let caret = Rect::new(
                                    rect.x + caret.x,
                                    rect.y + caret.y - sy,
                                    caret_w,
                                    caret.height.max(1.0),
                                );
                                caret_at = Some(caret);
                                cmds.push(DisplayCommand::FillRoundedRect {
                                    rect: caret,
                                    radii: [0.0; 4],
                                    brush: Brush::Solid(
                                        input.caret_color.unwrap_or(input.style.color),
                                    ),
                                    shadow: None,
                                });
                            }
                            input.scroll_offset_y = sy;
                            for c in cmds {
                                list.push(c);
                            }
                            }
                        }
                    }
                }
                NodeKind::Custom(ctrl) => {
                    ctrl.paint(rect, list, text_engine);
                }
            }
        }

        if caret_at.is_some() {
            self.ime_caret = caret_at;
        }
        // By index: painting never adds or removes nodes, and a copy of the list cost an
        // allocation per node per frame.
        let mut i = 0;
        while let Some(&child) = self.nodes.get(id).and_then(|n| n.children.get(i)) {
            self.paint_node(child, child_origin, list, text_engine);
            i += 1;
        }

        for _ in 0..clip_count {
            list.push(DisplayCommand::PopClip);
        }
        if pushed_layer {
            list.push(DisplayCommand::PopLayer);
        }
    }

    pub fn needs_frames(&self) -> bool {
        self.frame_interval_s().is_some()
    }

    /// The shortest frame interval (seconds, 0 = every frame) the shown custom controls that
    /// animate ask for; `None` when none animates. Hidden ones are skipped: they are not painted.
    pub fn frame_interval_s(&self) -> Option<f64> {
        let mut shortest: Option<f64> = None;
        for &id in &self.custom_nodes {
            let Some(NodeKind::Custom(ctrl)) = self.nodes.get(id).map(|n| &n.kind) else {
                continue;
            };
            if !self.shown(id) || !ctrl.needs_frames() {
                continue;
            }
            let interval = ctrl.frame_interval_s().max(0.0);
            if interval == 0.0 {
                return Some(0.0);
            }
            shortest = Some(shortest.map_or(interval, |s| s.min(interval)));
        }
        shortest
    }

    /// The node and all its ancestors are visible.
    fn shown(&self, id: NodeId) -> bool {
        let mut at = Some(id);
        while let Some(n) = at.and_then(|i| self.nodes.get(i)) {
            if !n.visible {
                return false;
            }
            at = n.parent;
        }
        true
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
            let offset_clip = offset_clip_shape(clip, rect.x, rect.y);
            if !offset_clip.contains(local_pt[0], local_pt[1]) {
                return false;
            }
        }
        if (node.clip_to_bounds || matches!(node.kind, NodeKind::ScrollView(_)))
            && !rect.contains(local_pt[0], local_pt[1])
        {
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

    fn apply_pointer_result(&mut self, id: NodeId, ev: &PointerEvent) {
        match ev.capture {
            Some(true) => self.captured_node = Some(id),
            Some(false) if self.captured_node == Some(id) => self.captured_node = None,
            _ => {}
        }
        if ev.handled {
            self.mark_dirty(id, DirtyFlags::PAINT);
        }
    }

    pub fn dispatch_pointer_move(&mut self, x: f32, y: f32) -> Option<NodeId> {
        if let Some((fid, anchor)) = self.text_drag {
            let local = self.window_to_node_local(fid, x, y);
            if let (Some([lx, ly]), Some(node)) = (local, self.nodes.get_mut(fid))
                && let NodeKind::TextInput(ref mut input) = node.kind
                && let Some(hit) = input.hit_index(lx, ly)
                && hit != input.caret_index
            {
                input.caret_index = hit;
                input.selection_anchor = (anchor != hit).then_some(anchor);
                self.mark_dirty(fid, DirtyFlags::PAINT);
            }
        }
        if let Some(captured) = self.captured_node {
            self.hide_tooltip();
            let mut ev = PointerEvent::new(x, y);
            ev.target_rect = self
                .nodes
                .get(captured)
                .map(|n| n.window_rect)
                .unwrap_or(Rect::ZERO);
            if let Some(cb) = self
                .nodes
                .get(captured)
                .and_then(|n| n.handlers.on_pointer_move.clone())
            {
                cb(captured, &mut ev);
            }
            self.apply_pointer_result(captured, &ev);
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
                ev.target_rect = self
                    .nodes
                    .get(id)
                    .map(|n| n.window_rect)
                    .unwrap_or(Rect::ZERO);
                ev.capture = None;
                cb(id, &mut ev);
                self.apply_pointer_result(id, &ev);
                if ev.handled {
                    break;
                }
            }
        }

        self.track_tooltip(x, y);
        new_path.last().copied()
    }

    pub fn dispatch_pointer_down(&mut self, x: f32, y: f32, button: PointerButton) -> Option<NodeId> {
        // No count from the host: a press soon after the last one, at the same spot, adds one.
        let now = std::time::Instant::now();
        let count = match self.last_press {
            Some((at, [px, py], n))
                if button == PointerButton::Left
                    && now.duration_since(at) <= std::time::Duration::from_millis(500)
                    && (px - x).abs() <= 4.0
                    && (py - y).abs() <= 4.0 =>
            {
                n % 3 + 1
            }
            _ => 1,
        };
        self.dispatch_pointer_down_ex(x, y, button, count, false)
    }

    /// As `dispatch_pointer_down`, with the host's click count (2 = double click) and whether
    /// Shift is held (Shift+click extends a text selection).
    pub fn dispatch_pointer_down_ex(
        &mut self,
        x: f32,
        y: f32,
        button: PointerButton,
        click_count: u8,
        shift: bool,
    ) -> Option<NodeId> {
        self.hide_tooltip();
        if button == PointerButton::Left {
            self.last_press = Some((std::time::Instant::now(), [x, y], click_count.max(1)));
        }
        let target = self.captured_node.or_else(|| self.hit_test(x, y));
        let path = if let Some(cap) = self.captured_node {
            vec![cap]
        } else {
            self.hit_test_path(x, y)
        };

        if button == PointerButton::Left && self.captured_node.is_none() {
            let focus_target = path.iter().rev().copied().find(|&id| {
                self.nodes
                    .get(id)
                    .is_some_and(|n| n.focusable || matches!(n.kind, NodeKind::TextInput(_)))
            });
            self.set_focus(focus_target);
            self.text_drag = None;
            if let Some(fid) = focus_target {
                let [lx, ly] = self.window_to_node_local(fid, x, y).unwrap_or([0.0, 0.0]);
                if let Some(node) = self.nodes.get_mut(fid)
                    && let NodeKind::TextInput(ref mut input) = node.kind
                {
                    input.last_edit = EditKind::None;
                    if input.text.is_empty() {
                        input.caret_index = 0;
                        input.selection_anchor = None;
                    } else if let Some(hit) = input.hit_index(lx, ly) {
                        let masked = input.password_char.is_some();
                        let layout = input.cached_layout.as_ref();
                        let (hx, hy) = if input.multiline {
                            (lx, ly + input.scroll_offset_y)
                        } else {
                            (lx + input.scroll_offset_x, ly)
                        };
                        let range = match click_count {
                            // A masked or single-line paragraph is the whole text.
                            n if n >= 3 && (masked || !input.multiline) => Some((0, input.text.len())),
                            n if n >= 3 => layout.map(|l| l.line_range_at(hx, hy)),
                            2 if masked => Some((0, input.text.len())),
                            2 => layout.map(|l| l.word_range_at(hx, hy)),
                            _ => None,
                        };
                        if let Some((start, end)) = range {
                            input.selection_anchor = Some(clamp_to_char_boundary(&input.text, start));
                            input.caret_index = clamp_to_char_boundary(&input.text, end);
                            if input.selection_anchor == Some(input.caret_index) {
                                input.selection_anchor = None;
                            }
                        } else {
                            input.move_caret(hit, shift);
                            let anchor = input.selection_anchor.unwrap_or(input.caret_index);
                            self.text_drag = Some((fid, anchor));
                        }
                    }
                    self.mark_dirty(fid, DirtyFlags::PAINT);
                }
            }
            self.pressed_path = path.clone();
        }

        let mut ev = PointerEvent {
            x,
            y,
            button: Some(button),
            wheel_delta: [0.0, 0.0],
            handled: false,
            target_rect: Rect::ZERO,
            capture: None,
        };
        for &id in path.iter().rev() {
            if let Some(cb) = self
                .nodes
                .get(id)
                .and_then(|n| n.handlers.on_pointer_down.clone())
            {
                ev.target_rect = self
                    .nodes
                    .get(id)
                    .map(|n| n.window_rect)
                    .unwrap_or(Rect::ZERO);
                ev.capture = None;
                cb(id, &mut ev);
                self.apply_pointer_result(id, &ev);
                if ev.handled {
                    break;
                }
            }
        }
        target
    }

    pub fn dispatch_pointer_up(&mut self, x: f32, y: f32, button: PointerButton) -> Option<NodeId> {
        if button == PointerButton::Left {
            self.text_drag = None;
        }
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
            target_rect: Rect::ZERO,
            capture: None,
        };
        for &id in path.iter().rev() {
            if let Some(cb) = self
                .nodes
                .get(id)
                .and_then(|n| n.handlers.on_pointer_up.clone())
            {
                ev.target_rect = self
                    .nodes
                    .get(id)
                    .map(|n| n.window_rect)
                    .unwrap_or(Rect::ZERO);
                ev.capture = None;
                cb(id, &mut ev);
                self.apply_pointer_result(id, &ev);
                if ev.handled {
                    break;
                }
            }
        }

        if button == PointerButton::Left {
            let pressed = std::mem::take(&mut self.pressed_path);
            if !pressed.is_empty() {
                let release_path = self.hit_test_path(x, y);
                let mut click_ev = PointerEvent {
                    x,
                    y,
                    button: Some(PointerButton::Left),
                    wheel_delta: [0.0, 0.0],
                    handled: false,
                    target_rect: Rect::ZERO,
                    capture: None,
                };
                for &id in release_path.iter().rev() {
                    if pressed.contains(&id)
                        && let Some(cb) = self
                            .nodes
                            .get(id)
                            .and_then(|n| n.handlers.on_click.clone())
                    {
                        click_ev.target_rect = self
                            .nodes
                            .get(id)
                            .map(|n| n.window_rect)
                            .unwrap_or(Rect::ZERO);
                        click_ev.capture = None;
                        cb(id, &mut click_ev);
                        self.apply_pointer_result(id, &click_ev);
                        if click_ev.handled {
                            break;
                        }
                    }
                }
            }
        }

        target
    }

    /// Dispatches a mouse/trackpad wheel event at window coordinates `(x, y)`.
    ///
    /// Sign convention: `+dy` scrolls down (increases `ScrollData::offset_y`);
    /// `+dx` scrolls right (increases `ScrollData::offset_x`).
    pub fn dispatch_wheel(&mut self, x: f32, y: f32, dx: f32, dy: f32) -> bool {
        self.hide_tooltip();
        if !x.is_finite()
            || !y.is_finite()
            || !dx.is_finite()
            || !dy.is_finite()
            || (dx == 0.0 && dy == 0.0)
        {
            return false;
        }

        let path = self.hit_test_path(x, y);
        for &id in path.iter().rev() {
            if let Some(cb) = self
                .nodes
                .get(id)
                .and_then(|n| n.handlers.on_wheel.clone())
            {
                let target_rect = self
                    .nodes
                    .get(id)
                    .map(|n| n.window_rect)
                    .unwrap_or(Rect::ZERO);
                let mut ev = PointerEvent {
                    x,
                    y,
                    button: None,
                    wheel_delta: [dx, dy],
                    handled: false,
                    target_rect,
                    capture: None,
                };
                cb(id, &mut ev);
                self.apply_pointer_result(id, &ev);
                if ev.handled {
                    return true;
                }
            }

            let mut scroll_delta = None;
            if let Some(node) = self.nodes.get_mut(id)
                && let NodeKind::ScrollView(ref mut scroll) = node.kind
            {
                let vw = if node.layout.width.is_finite() {
                    node.layout.width.max(0.0)
                } else {
                    0.0
                };
                let vh = if node.layout.height.is_finite() {
                    node.layout.height.max(0.0)
                } else {
                    0.0
                };
                let cw = if scroll.content_width.is_finite() {
                    scroll.content_width.max(0.0)
                } else {
                    0.0
                };
                let ch = if scroll.content_height.is_finite() {
                    scroll.content_height.max(0.0)
                } else {
                    0.0
                };
                let max_x = (cw - vw).max(0.0);
                let max_y = (ch - vh).max(0.0);
                let old_x = if scroll.offset_x.is_finite() {
                    scroll.offset_x.clamp(0.0, max_x)
                } else {
                    0.0
                };
                let old_y = if scroll.offset_y.is_finite() {
                    scroll.offset_y.clamp(0.0, max_y)
                } else {
                    0.0
                };
                let new_x = (old_x + dx).clamp(0.0, max_x);
                let new_y = (old_y + dy).clamp(0.0, max_y);
                let delta_x = new_x - old_x;
                let delta_y = new_y - old_y;
                if delta_x.abs() > 1e-5 || delta_y.abs() > 1e-5 {
                    scroll.offset_x = new_x;
                    scroll.offset_y = new_y;
                    scroll_delta = Some((delta_x, delta_y));
                }
            }

            if let Some((delta_x, delta_y)) = scroll_delta {
                self.shift_children_window_rect(id, -delta_x, -delta_y);
                self.mark_dirty(id, DirtyFlags::PAINT);
                return true;
            }
        }
        false
    }

    pub fn set_scroll_offset(&mut self, id: NodeId, offset_x: f32, offset_y: f32) -> bool {
        if !offset_x.is_finite() || !offset_y.is_finite() {
            return false;
        }
        let mut scroll_delta = None;
        if let Some(node) = self.nodes.get_mut(id)
            && let NodeKind::ScrollView(ref mut scroll) = node.kind
        {
            let vw = if node.layout.width.is_finite() {
                node.layout.width.max(0.0)
            } else {
                0.0
            };
            let vh = if node.layout.height.is_finite() {
                node.layout.height.max(0.0)
            } else {
                0.0
            };
            let cw = if scroll.content_width.is_finite() {
                scroll.content_width.max(0.0)
            } else {
                0.0
            };
            let ch = if scroll.content_height.is_finite() {
                scroll.content_height.max(0.0)
            } else {
                0.0
            };
            let max_x = (cw - vw).max(0.0);
            let max_y = (ch - vh).max(0.0);
            let old_x = if scroll.offset_x.is_finite() {
                scroll.offset_x.clamp(0.0, max_x)
            } else {
                0.0
            };
            let old_y = if scroll.offset_y.is_finite() {
                scroll.offset_y.clamp(0.0, max_y)
            } else {
                0.0
            };
            let new_x = offset_x.clamp(0.0, max_x);
            let new_y = offset_y.clamp(0.0, max_y);
            let delta_x = new_x - old_x;
            let delta_y = new_y - old_y;
            if delta_x.abs() > 1e-5 || delta_y.abs() > 1e-5 {
                scroll.offset_x = new_x;
                scroll.offset_y = new_y;
                scroll_delta = Some((delta_x, delta_y));
            }
        }
        if let Some((delta_x, delta_y)) = scroll_delta {
            self.shift_children_window_rect(id, -delta_x, -delta_y);
            self.mark_dirty(id, DirtyFlags::PAINT);
            return true;
        }
        false
    }

    pub fn set_focus(&mut self, id: Option<NodeId>) -> bool {
        if let Some(target) = id {
            if !self.is_effectively_visible(target) {
                return false;
            }
            let Some(node) = self.nodes.get(target) else {
                return false;
            };
            if !node.focusable && !matches!(node.kind, NodeKind::TextInput(_)) {
                return false;
            }
        }
        if self.focused_node == id {
            return false;
        }

        let old = self.focused_node;
        self.focused_node = id;

        if let Some(old_id) = old {
            let mut on_blur = None;
            if let Some(old_node) = self.nodes.get_mut(old_id) {
                if let NodeKind::TextInput(ref mut input) = old_node.kind {
                    input.focused = false;
                }
                on_blur = old_node.handlers.on_blur.clone();
            }
            self.mark_dirty(old_id, DirtyFlags::PAINT);
            if let Some(cb) = on_blur {
                cb(old_id);
            }
        }

        if self.focused_node == id
            && let Some(new_id) = id
        {
            let mut on_focus = None;
            if let Some(new_node) = self.nodes.get_mut(new_id) {
                if let NodeKind::TextInput(ref mut input) = new_node.kind {
                    input.focused = true;
                    input.clamp_indices();
                }
                on_focus = new_node.handlers.on_focus.clone();
            }
            self.mark_dirty(new_id, DirtyFlags::PAINT);
            if let Some(cb) = on_focus {
                cb(new_id);
            }
        }

        true
    }

    pub fn dispatch_key_down(
        &mut self,
        key: KeyCode,
        modifiers: Modifiers,
        clipboard: &mut dyn ClipboardBridge,
    ) -> KeyDispatchResult {
        self.hide_tooltip();
        let ctrl_or_super = modifiers.intersects(Modifiers::CTRL | Modifiers::SUPER)
            && !modifiers.contains(Modifiers::ALT);
        let normalized_key = if ctrl_or_super {
            match key {
                KeyCode::Char('a' | 'A') => KeyCode::A,
                KeyCode::Char('c' | 'C') => KeyCode::C,
                KeyCode::Char('v' | 'V') => KeyCode::V,
                KeyCode::Char('x' | 'X') => KeyCode::X,
                KeyCode::Char('z' | 'Z') => KeyCode::Z,
                KeyCode::Char('y' | 'Y') => KeyCode::Y,
                other => other,
            }
        } else {
            key
        };

        let chain = self.ancestor_chain_leaf_to_root(self.focused_node.unwrap_or(self.root));
        let mut key_ev = KeyEvent::new(normalized_key, modifiers);
        for &nid in &chain {
            if let Some(cb) = self
                .nodes
                .get(nid)
                .and_then(|n| n.handlers.on_key_down.clone())
            {
                cb(nid, &mut key_ev);
                if key_ev.handled {
                    return KeyDispatchResult {
                        handled: true,
                        ..Default::default()
                    };
                }
            }
        }

        let Some(fid) = self.focused_node else {
            return KeyDispatchResult::default();
        };
        if !self.is_effectively_visible(fid) {
            return KeyDispatchResult::default();
        }

        let is_text_input = self
            .nodes
            .get(fid)
            .is_some_and(|n| matches!(n.kind, NodeKind::TextInput(_)));

        if !is_text_input {
            if normalized_key == KeyCode::Escape {
                let on_escape = self
                    .nodes
                    .get(fid)
                    .and_then(|n| n.handlers.on_escape.clone());
                if let Some(cb) = on_escape {
                    cb(fid);
                    return KeyDispatchResult {
                        handled: true,
                        escaped: true,
                        ..Default::default()
                    };
                }
            }
            return KeyDispatchResult::default();
        }

        let mut handled = false;
        let mut text_changed = false;
        let mut submitted = false;
        let mut escaped = false;
        let mut paint_dirty = false;
        let mut layout_dirty = false;

        let mut on_change_cb = None;
        let mut on_submit_cb = None;
        let mut on_escape_cb = None;
        let mut text_snapshot = String::new();

        if let Some(node) = self.nodes.get_mut(fid)
            && let NodeKind::TextInput(ref mut input) = node.kind
        {
            input.clamp_indices();
            let shift = modifiers.contains(Modifiers::SHIFT);

            let word_mod = modifiers.contains(Modifiers::CTRL);
            // Lines as laid out (wrapped ones too); display == text unless masked.
            let laid_lines = input.multiline && input.password_char.is_none();
            let mut changed_text = false;

            match normalized_key {
                KeyCode::Left | KeyCode::Right => {
                    let right = normalized_key == KeyCode::Right;
                    let target = match input.selection_range() {
                        Some((s, e)) if !shift && !word_mod => {
                            if right {
                                e
                            } else {
                                s
                            }
                        }
                        _ if word_mod && input.password_char.is_some() => {
                            if right {
                                input.text.len()
                            } else {
                                0
                            }
                        }
                        _ if word_mod => {
                            if right {
                                next_word_boundary(&input.text, input.caret_index)
                            } else {
                                prev_word_boundary(&input.text, input.caret_index)
                            }
                        }
                        _ => {
                            if right {
                                next_char_boundary(&input.text, input.caret_index)
                            } else {
                                prev_char_boundary(&input.text, input.caret_index)
                            }
                        }
                    };
                    input.move_caret(target, shift);
                    handled = true;
                    paint_dirty = true;
                }
                KeyCode::Up | KeyCode::Down if input.multiline => {
                    let dir = if normalized_key == KeyCode::Up { -1 } else { 1 };
                    let target = match input.cached_layout.as_ref() {
                        Some(l) if laid_lines && l.text == input.text => {
                            l.move_lines(input.caret_index, dir)
                        }
                        _ => move_caret_vertical(&input.text, input.caret_index, dir),
                    };
                    input.move_caret(target, shift);
                    handled = true;
                    paint_dirty = true;
                }
                KeyCode::Home | KeyCode::End => {
                    let home = normalized_key == KeyCode::Home;
                    let target = if !input.multiline || word_mod {
                        if home { 0 } else { input.text.len() }
                    } else if home {
                        line_start(&input.text, input.caret_index)
                    } else {
                        line_end(&input.text, input.caret_index)
                    };
                    input.move_caret(target, shift);
                    handled = true;
                    paint_dirty = true;
                }
                KeyCode::A if ctrl_or_super => {
                    input.selection_anchor = (!input.text.is_empty()).then_some(0);
                    input.caret_index = input.text.len();
                    handled = true;
                    paint_dirty = true;
                }
                KeyCode::Z if ctrl_or_super && shift => {
                    changed_text = input.redo();
                    handled = true;
                }
                KeyCode::Z if ctrl_or_super => {
                    changed_text = input.undo();
                    handled = true;
                }
                KeyCode::Y if ctrl_or_super => {
                    changed_text = input.redo();
                    handled = true;
                }
                KeyCode::C if ctrl_or_super => {
                    if input.password_char.is_none()
                        && let Some(sel) = input.selected_text()
                    {
                        clipboard.set_text(sel);
                    }
                    handled = true;
                }
                KeyCode::Insert if word_mod && !shift => {
                    if input.password_char.is_none()
                        && let Some(sel) = input.selected_text()
                    {
                        clipboard.set_text(sel);
                    }
                    handled = true;
                }
                KeyCode::X if ctrl_or_super => {
                    if input.password_char.is_none()
                        && let Some(sel) = input.selected_text().map(str::to_string)
                    {
                        clipboard.set_text(&sel);
                        changed_text = input.edit(EditKind::None, TextInputState::delete_selection);
                    }
                    handled = true;
                }
                KeyCode::V if ctrl_or_super => {
                    if let Some(pasted) = clipboard.get_text() {
                        let sanitized = sanitize_text_for_input(&pasted, input.multiline);
                        changed_text = !sanitized.is_empty()
                            && input.edit(EditKind::None, |i| i.insert_text(&sanitized));
                    }
                    handled = true;
                }
                KeyCode::Insert if shift => {
                    if let Some(pasted) = clipboard.get_text() {
                        let sanitized = sanitize_text_for_input(&pasted, input.multiline);
                        changed_text = !sanitized.is_empty()
                            && input.edit(EditKind::None, |i| i.insert_text(&sanitized));
                    }
                    handled = true;
                }
                KeyCode::Backspace => {
                    let start = if word_mod && input.password_char.is_none() {
                        prev_word_boundary(&input.text, input.caret_index)
                    } else if word_mod {
                        0
                    } else {
                        prev_char_boundary(&input.text, input.caret_index)
                    };
                    let end = input.caret_index;
                    changed_text = input.delete_range_or_selection(start, end);
                    handled = true;
                }
                KeyCode::Delete => {
                    let start = input.caret_index;
                    let end = if word_mod && input.password_char.is_none() {
                        next_word_boundary(&input.text, input.caret_index)
                    } else if word_mod {
                        input.text.len()
                    } else {
                        next_char_boundary(&input.text, input.caret_index)
                    };
                    changed_text = input.delete_range_or_selection(start, end);
                    handled = true;
                }
                KeyCode::Enter => {
                    let should_submit = !input.multiline
                        || modifiers.contains(Modifiers::CTRL)
                        || (input.submit_on_enter && !shift);
                    if should_submit {
                        submitted = true;
                        text_snapshot = input.text.clone();
                        on_submit_cb = node.handlers.on_submit.clone();
                    } else {
                        changed_text = input.edit(EditKind::None, |i| i.insert_text("\n"));
                    }
                    handled = true;
                }
                KeyCode::Escape => {
                    escaped = true;
                    handled = true;
                    on_escape_cb = node.handlers.on_escape.clone();
                }
                _ => {}
            }
            if changed_text {
                input.cached_layout = None;
                text_changed = true;
                layout_dirty = true;
                paint_dirty = true;
                text_snapshot = input.text.clone();
                on_change_cb = node.handlers.on_change.clone();
            }
        }

        if layout_dirty {
            self.mark_dirty(fid, DirtyFlags::LAYOUT | DirtyFlags::PAINT);
        } else if paint_dirty {
            self.mark_dirty(fid, DirtyFlags::PAINT);
        }

        if let Some(cb) = on_change_cb {
            cb(fid, &text_snapshot);
        }
        if let Some(cb) = on_submit_cb {
            cb(fid, &text_snapshot);
        }
        if let Some(cb) = on_escape_cb {
            cb(fid);
        }

        KeyDispatchResult {
            handled,
            text_changed,
            submitted,
            escaped,
        }
    }

    pub fn dispatch_text_input(&mut self, text: &str) -> bool {
        if text.is_empty() {
            return false;
        }
        let chain = self.ancestor_chain_leaf_to_root(self.focused_node.unwrap_or(self.root));
        let mut ev = TextInputEvent {
            text,
            handled: false,
        };
        for &nid in &chain {
            if let Some(cb) = self
                .nodes
                .get(nid)
                .and_then(|n| n.handlers.on_text_input.clone())
            {
                cb(nid, &mut ev);
                if ev.handled {
                    return true;
                }
            }
        }

        let Some(fid) = self.focused_node else {
            return false;
        };
        if !self.is_effectively_visible(fid) {
            return false;
        }

        let mut on_change_cb = None;
        let mut text_snapshot = String::new();
        let mut changed = false;

        if let Some(node) = self.nodes.get_mut(fid)
            && let NodeKind::TextInput(ref mut input) = node.kind
        {
            let sanitized = sanitize_text_for_input(text, input.multiline);
            if sanitized.is_empty() {
                return false;
            }
            if input.edit(EditKind::Typing, |i| i.insert_text(&sanitized)) {
                changed = true;
                text_snapshot = input.text.clone();
                on_change_cb = node.handlers.on_change.clone();
            }
        }

        if changed {
            self.mark_dirty(fid, DirtyFlags::LAYOUT | DirtyFlags::PAINT);
            if let Some(cb) = on_change_cb {
                cb(fid, &text_snapshot);
            }
            return true;
        }

        false
    }

    pub fn resolve_cursor(&self, x: f32, y: f32) -> CursorKind {
        if !x.is_finite() || !y.is_finite() {
            return CursorKind::Default;
        }
        if let Some(cap) = self.captured_node
            && self.is_effectively_visible(cap)
            && let Some(node) = self.nodes.get(cap)
        {
            return if node.cursor != CursorKind::Default {
                node.cursor
            } else if matches!(node.kind, NodeKind::TextInput(_)) {
                CursorKind::Text
            } else {
                CursorKind::Default
            };
        }

        let path = self.hit_test_path(x, y);
        for &id in path.iter().rev() {
            if let Some(node) = self.nodes.get(id) {
                if node.cursor != CursorKind::Default {
                    return node.cursor;
                }
                if matches!(node.kind, NodeKind::TextInput(_)) {
                    return CursorKind::Text;
                }
            }
        }
        CursorKind::Default
    }

    fn is_effectively_visible(&self, mut id: NodeId) -> bool {
        loop {
            let Some(node) = self.nodes.get(id) else {
                return false;
            };
            if !node.visible {
                return false;
            }
            match node.parent {
                Some(parent) => id = parent,
                None => return id == self.root,
            }
        }
    }

    fn is_ancestor_or_self(&self, ancestor: NodeId, node_id: NodeId) -> bool {
        is_ancestor_or_self_in(&self.nodes, ancestor, node_id)
    }

    fn ancestor_chain_leaf_to_root(&self, leaf: NodeId) -> Vec<NodeId> {
        let mut chain = Vec::new();
        let mut cur = Some(leaf);
        while let Some(nid) = cur {
            if let Some(node) = self.nodes.get(nid) {
                chain.push(nid);
                cur = node.parent;
            } else {
                break;
            }
        }
        chain
    }

    fn shift_children_window_rect(&mut self, id: NodeId, dx: f32, dy: f32) {
        let Some(children) = self.nodes.get(id).map(|n| n.children.clone()) else {
            return;
        };
        for child in children {
            let grandchildren = if let Some(node) = self.nodes.get_mut(child) {
                if !node.visible {
                    continue;
                }
                node.window_rect.x += dx;
                node.window_rect.y += dy;
                node.children.clone()
            } else {
                continue;
            };
            for gc in grandchildren {
                self.shift_subtree_window_rect(gc, dx, dy);
            }
        }
    }

    fn shift_subtree_window_rect(&mut self, id: NodeId, dx: f32, dy: f32) {
        let Some(node) = self.nodes.get_mut(id) else {
            return;
        };
        if !node.visible {
            return;
        }
        node.window_rect.x += dx;
        node.window_rect.y += dy;
        let children = node.children.clone();
        for child in children {
            self.shift_subtree_window_rect(child, dx, dy);
        }
    }

    fn window_to_node_local(&self, id: NodeId, x: f32, y: f32) -> Option<[f32; 2]> {
        let mut chain = self.ancestor_chain_leaf_to_root(id);
        chain.reverse();
        let mut pt = [x, y];
        let mut parent_origin = [0.0_f32, 0.0_f32];
        for nid in chain {
            let node = self.nodes.get(nid)?;
            let rect = Rect::new(
                parent_origin[0] + node.layout.x,
                parent_origin[1] + node.layout.y,
                node.layout.width,
                node.layout.height,
            );
            let local_pt = if node.transform.is_identity() {
                pt
            } else {
                node.transform
                    .to_affine(rect)
                    .inverse()?
                    .transform_point(pt[0], pt[1])
            };
            if nid == id {
                return Some([local_pt[0] - rect.x, local_pt[1] - rect.y]);
            }
            parent_origin = match node.kind {
                NodeKind::ScrollView(scroll) => {
                    [rect.x - scroll.offset_x, rect.y - scroll.offset_y]
                }
                _ => [rect.x, rect.y],
            };
            pt = local_pt;
        }
        None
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
            let (w, h) = if data.verbatim {
                text_engine.measure_text_verbatim(&data.text, &data.style, max_width)
            } else {
                text_engine.measure_text(&data.text, &data.style, max_width)
            };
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
            let (w, h) = text_engine.measure_text_verbatim(&s, &style, None);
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
            let effective_max_w = if input.multiline { max_width } else { None };
            // The placeholder is UI text (translated); typed text is shown as typed.
            let (w, h) = if input.text.is_empty() {
                let sample = if input.placeholder.is_empty() { "M" } else { &input.placeholder };
                text_engine.measure_text(sample, &input.style, effective_max_w)
            } else {
                text_engine.measure_text_verbatim(&input.display_string(), &input.style, effective_max_w)
            };
            taffy::Size {
                width: w.ceil(),
                height: h.ceil().max(input.style.font_size * 1.3),
            }
        }
        _ => taffy::Size::ZERO,
    }
}

/// True when laying `laid` out again at `width` gives the same glyphs: one start-aligned
/// left-to-right line, not trimmed, that fits with room to spare. A flex label changes width on
/// every frame of the notch's spring, and shaping it each time cost more than drawing it.
fn same_layout_at_width(laid: &TextLayout, style: &TextStyle, width: f32) -> bool {
    style.align == crate::text::TextAlign::Start
        && style.max_lines != Some(0)
        && !laid.trimmed
        && laid.line_count <= 1
        && !laid.is_rtl()
        && laid.width + 0.5 <= width
}

fn offset_clip_shape(clip: &ClipShape, dx: f32, dy: f32) -> ClipShape {
    match *clip {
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
        ClipShape::Path(ref path) => ClipShape::Path(offset_vector_path(path, dx, dy)),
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

fn is_ancestor_or_self_in(
    nodes: &SlotMap<NodeId, UiNode>,
    ancestor: NodeId,
    mut node_id: NodeId,
) -> bool {
    loop {
        if node_id == ancestor {
            return true;
        }
        let Some(parent) = nodes.get(node_id).and_then(|n| n.parent) else {
            return false;
        };
        node_id = parent;
    }
}

fn clamp_to_char_boundary(s: &str, idx: usize) -> usize {
    let mut i = idx.min(s.len());
    while i > 0 && !s.is_char_boundary(i) {
        i -= 1;
    }
    i
}

fn prev_char_boundary(s: &str, idx: usize) -> usize {
    let mut i = clamp_to_char_boundary(s, idx);
    if i == 0 {
        return 0;
    }
    i -= 1;
    while i > 0 && !s.is_char_boundary(i) {
        i -= 1;
    }
    i
}

fn next_char_boundary(s: &str, idx: usize) -> usize {
    let mut i = clamp_to_char_boundary(s, idx);
    if i >= s.len() {
        return s.len();
    }
    i += 1;
    while i < s.len() && !s.is_char_boundary(i) {
        i += 1;
    }
    i
}

/// Ctrl+Left / Ctrl+Backspace: back over spaces, then over the word before them.
fn prev_word_boundary(s: &str, idx: usize) -> usize {
    let c = clamp_to_char_boundary(s, idx);
    let mut chars = s[..c].char_indices().rev().peekable();
    let mut pos = c;
    while let Some(&(i, ch)) = chars.peek() {
        if !ch.is_whitespace() {
            break;
        }
        pos = i;
        chars.next();
    }
    let word = chars.peek().is_some_and(|&(_, ch)| is_word_char(ch));
    while let Some(&(i, ch)) = chars.peek() {
        if ch.is_whitespace() || is_word_char(ch) != word {
            break;
        }
        pos = i;
        chars.next();
    }
    pos
}

/// Ctrl+Right / Ctrl+Delete: over the rest of this word, then the spaces after it.
fn next_word_boundary(s: &str, idx: usize) -> usize {
    let c = clamp_to_char_boundary(s, idx);
    let mut it = s[c..].char_indices().peekable();
    if let Some(&(_, first)) = it.peek()
        && !first.is_whitespace()
    {
        let word = is_word_char(first);
        while it
            .peek()
            .is_some_and(|&(_, ch)| !ch.is_whitespace() && is_word_char(ch) == word)
        {
            it.next();
        }
    }
    while it.peek().is_some_and(|&(_, ch)| ch.is_whitespace()) {
        it.next();
    }
    it.peek().map_or(s.len(), |&(i, _)| c + i)
}

fn is_word_char(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_'
}

fn line_start(s: &str, idx: usize) -> usize {
    let c = clamp_to_char_boundary(s, idx);
    s[..c].rfind('\n').map(|pos| pos + 1).unwrap_or(0)
}

fn line_end(s: &str, idx: usize) -> usize {
    let c = clamp_to_char_boundary(s, idx);
    s[c..].find('\n').map(|rel| c + rel).unwrap_or(s.len())
}

fn move_caret_vertical(s: &str, idx: usize, dir: isize) -> usize {
    let c = clamp_to_char_boundary(s, idx);
    let cur_start = line_start(s, c);
    let col_chars = s[cur_start..c].chars().count();
    if dir < 0 {
        if cur_start == 0 {
            return 0;
        }
        let prev_end = cur_start - 1;
        let prev_start = line_start(s, prev_end);
        s[prev_start..prev_end]
            .char_indices()
            .nth(col_chars)
            .map(|(b, _)| prev_start + b)
            .unwrap_or(prev_end)
    } else {
        let cur_end = line_end(s, c);
        if cur_end >= s.len() {
            return s.len();
        }
        let next_start = cur_end + 1;
        let next_end = line_end(s, next_start);
        s[next_start..next_end]
            .char_indices()
            .nth(col_chars)
            .map(|(b, _)| next_start + b)
            .unwrap_or(next_end)
    }
}

fn sanitize_text_for_input(text: &str, multiline: bool) -> String {
    if multiline {
        let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
        normalized
            .chars()
            .filter(|&c| !c.is_control() || c == '\n')
            .collect()
    } else {
        text.chars().filter(|&c| !c.is_control()).collect()
    }
}

fn text_byte_to_display_byte(
    input: &TextInputState,
    display_text: &str,
    text_byte: usize,
) -> usize {
    let clamped = clamp_to_char_boundary(&input.text, text_byte);
    if input.password_char.is_some() {
        let scalar_idx = input.text[..clamped].chars().count();
        display_text
            .char_indices()
            .nth(scalar_idx)
            .map(|(b, _)| b)
            .unwrap_or(display_text.len())
    } else {
        clamped.min(display_text.len())
    }
}

fn measure_prefix_width(text_engine: &mut TextEngine, prefix: &str, style: &TextStyle) -> f32 {
    if prefix.is_empty() {
        return 0.0;
    }
    let (base_w, _) = text_engine.measure_text_verbatim(prefix, style, None);
    let trailing_spaces = prefix.bytes().rev().take_while(|&b| b == b' ').count();
    if trailing_spaces == 0 {
        return base_w;
    }
    let space_adv = (text_engine.measure_text_verbatim("a b", style, None).0
        - text_engine.measure_text_verbatim("ab", style, None).0)
        .max(0.0);
    base_w + space_adv * (trailing_spaces as f32)
}

#[cfg(test)]
mod tooltip_tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn a_tooltip_shows_after_the_pointer_rested_and_goes_on_leave_and_click() {
        let mut scene = Scene::new();
        let mut text = TextEngine::new(false);
        let boxed = |w: f32| Style {
            size: taffy::Size {
                width: length(w),
                height: length(40.0),
            },
            ..Default::default()
        };
        let plain = NodeKind::Container {
            bg: None,
            border: None,
            radii: [0.0; 4],
            shadow: None,
        };
        let with_tip = scene.add_node(scene.root, boxed(100.0), plain);
        scene.set_tooltip(with_tip, Some("Safety number verified"));
        scene.layout(400.0, 200.0, &mut text);

        scene.dispatch_pointer_move(20.0, 20.0);
        assert!(scene.tooltip_waiting());
        assert_eq!(scene.shown_tooltip(), None, "it waits for the pointer to rest");
        assert!(!scene.show_due_tooltip(Duration::from_secs(3600)));
        assert!(scene.show_due_tooltip(Duration::ZERO));
        assert_eq!(scene.shown_tooltip(), Some("Safety number verified"));
        scene.set_tooltip(with_tip, Some("Safety number verified"));
        assert!(scene.shown_tooltip().is_some(), "set again with the same text, it stays");
        let drawn = scene.paint(&mut text).commands.len();

        scene.dispatch_pointer_move(300.0, 150.0);
        assert_eq!(scene.shown_tooltip(), None, "gone once the pointer left the node");
        assert!(!scene.tooltip_waiting());
        assert!(scene.paint(&mut text).commands.len() < drawn);

        scene.dispatch_pointer_move(20.0, 20.0);
        assert!(scene.show_due_tooltip(Duration::ZERO));
        scene.dispatch_pointer_down(20.0, 20.0, PointerButton::Left);
        assert_eq!(scene.shown_tooltip(), None, "a click takes it away");
    }
}

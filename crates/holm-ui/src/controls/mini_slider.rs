//! `MiniSlider`: thin `4 -> 7 px` progress/volume bar with optional `PrismGlass::draw_lens`
//! thumb and hover/pointer-capture drag (`Holm.App/Controls/MiniSlider.cs`).

use std::sync::{Arc, Mutex};

use taffy::AvailableSpace;
use taffy::prelude::Style;

use crate::controls::PrismGlass;
use crate::display_list::{Brush, Color32, DisplayCommand, DisplayList, LineCap, Rect};
use crate::scene::{CustomControl, DirtyFlags, NodeId, NodeKind, PointerButton, Scene};
use crate::text::TextEngine;
use crate::theme::Look;

pub type SliderCallback = Arc<dyn Fn(f64) + Send + Sync>;

struct MiniSliderInner {
    value: f64,
    fill: Brush,
    track: Color32,
    frost_color: Color32,
    prism: bool,
    interactive: bool,
    frosted: bool,
    hover: bool,
    dragging: bool,
    last_width: f32,
    last_rect: Rect,
    on_changing: Option<SliderCallback>,
    on_committed: Option<SliderCallback>,
}

/// Interactive slider bar (`MiniSlider.cs`). Cheaply cloneable handle over shared state.
#[derive(Clone)]
pub struct MiniSlider {
    inner: Arc<Mutex<MiniSliderInner>>,
}

impl MiniSlider {
    pub fn new(look: &Look) -> Self {
        let fill = if look.prism {
            Brush::Solid(look.accent)
        } else {
            Brush::Solid(look.ink)
        };
        Self {
            inner: Arc::new(Mutex::new(MiniSliderInner {
                value: 0.0,
                fill,
                track: look.ink_a(0x38),
                frost_color: look.ink_a(0x87),
                prism: look.prism,
                interactive: true,
                frosted: false,
                hover: false,
                dragging: false,
                last_width: 100.0,
                last_rect: Rect::new(0.0, 0.0, 100.0, 16.0),
                on_changing: None,
                on_committed: None,
            })),
        }
    }

    pub fn with_value(self, value: f64) -> Self {
        self.set_value(value);
        self
    }

    pub fn with_fill(self, fill: Brush) -> Self {
        self.set_fill(fill);
        self
    }

    pub fn with_interactive(self, interactive: bool) -> Self {
        self.set_interactive(interactive);
        self
    }

    pub fn with_frosted(self, frosted: bool) -> Self {
        self.set_frosted(frosted);
        self
    }

    pub fn set_frosted(&self, frosted: bool) {
        self.inner.lock().unwrap_or_else(|e| e.into_inner()).frosted = frosted;
    }

    pub fn is_frosted(&self) -> bool {
        self.inner.lock().unwrap_or_else(|e| e.into_inner()).frosted
    }

    pub fn set_value(&self, value: f64) {
        if !value.is_finite() {
            return;
        }
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        g.value = value.clamp(0.0, 1.0);
    }

    pub fn value(&self) -> f64 {
        self.inner.lock().unwrap_or_else(|e| e.into_inner()).value
    }

    pub fn set_fill(&self, fill: Brush) {
        self.inner.lock().unwrap_or_else(|e| e.into_inner()).fill = fill;
    }

    pub fn set_interactive(&self, interactive: bool) {
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        g.interactive = interactive;
        if !interactive {
            g.dragging = false;
        }
    }

    pub fn is_hover(&self) -> bool {
        self.inner.lock().unwrap_or_else(|e| e.into_inner()).hover
    }

    pub fn is_dragging(&self) -> bool {
        self.inner.lock().unwrap_or_else(|e| e.into_inner()).dragging
    }

    pub fn set_on_changing(&self, cb: Option<SliderCallback>) {
        self.inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .on_changing = cb;
    }

    pub fn set_on_committed(&self, cb: Option<SliderCallback>) {
        self.inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .on_committed = cb;
    }

    pub fn bar_thickness(&self) -> f32 {
        let g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if g.interactive && (g.hover || g.dragging) {
            7.0
        } else {
            4.0
        }
    }

    pub fn pointer_enter(&self) {
        self.inner.lock().unwrap_or_else(|e| e.into_inner()).hover = true;
    }

    pub fn pointer_exit(&self) {
        self.inner.lock().unwrap_or_else(|e| e.into_inner()).hover = false;
    }

    /// Begins drag at local `x` inside `bounds_width` (left button press). Returns `true` if captured.
    pub fn pointer_down(&self, local_x: f32, bounds_width: f32) -> bool {
        let (cb, val) = {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            if !g.interactive
                || !local_x.is_finite()
                || !bounds_width.is_finite()
                || bounds_width <= 0.0
            {
                return false;
            }
            g.dragging = true;
            g.last_width = bounds_width;
            g.value = (local_x as f64 / bounds_width as f64).clamp(0.0, 1.0);
            (g.on_changing.clone(), g.value)
        };
        if let Some(f) = cb {
            f(val);
        }
        true
    }

    pub fn pointer_move(&self, local_x: f32, bounds_width: f32) {
        let (cb, val) = {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            if !g.dragging
                || !local_x.is_finite()
                || !bounds_width.is_finite()
                || bounds_width <= 0.0
            {
                return;
            }
            g.last_width = bounds_width;
            g.value = (local_x as f64 / bounds_width as f64).clamp(0.0, 1.0);
            (g.on_changing.clone(), g.value)
        };
        if let Some(f) = cb {
            f(val);
        }
    }

    pub fn pointer_up(&self) -> bool {
        let (cb, val) = {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            if !g.dragging {
                return false;
            }
            g.dragging = false;
            (g.on_committed.clone(), g.value)
        };
        if let Some(f) = cb {
            f(val);
        }
        true
    }

    fn resolve_event_rect(&self, target_rect: Rect) -> Rect {
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if target_rect.width.is_finite() && target_rect.width > 0.0 {
            g.last_rect = target_rect;
            g.last_width = target_rect.width;
            target_rect
        } else {
            g.last_rect
        }
    }

    /// Attaches this `MiniSlider` to `scene` with hover & pointer-capture drag wiring.
    pub fn attach_to_scene(&self, scene: &mut Scene, parent: NodeId, style: Style) -> NodeId {
        let id = scene.add_node(parent, style, NodeKind::Custom(Box::new(self.clone())));
        let slider_enter = self.clone();
        let slider_exit = self.clone();
        let slider_down = self.clone();
        let slider_move = self.clone();
        let slider_up = self.clone();

        let node = &mut scene.nodes[id];
        node.handlers.on_pointer_enter = Some(Arc::new(move |_| {
            slider_enter.pointer_enter();
        }));
        node.handlers.on_pointer_exit = Some(Arc::new(move |_| {
            slider_exit.pointer_exit();
        }));
        node.handlers.on_pointer_down = Some(Arc::new(move |_nid, ev| {
            if ev.button == Some(PointerButton::Left) {
                let rect = slider_down.resolve_event_rect(ev.target_rect);
                if slider_down.pointer_down(ev.x - rect.x, rect.width) {
                    ev.capture = Some(true);
                    ev.handled = true;
                }
            }
        }));
        node.handlers.on_pointer_move = Some(Arc::new(move |_nid, ev| {
            if slider_move.is_dragging() {
                let rect = slider_move.resolve_event_rect(ev.target_rect);
                slider_move.pointer_move(ev.x - rect.x, rect.width);
                ev.handled = true;
            }
        }));
        node.handlers.on_pointer_up = Some(Arc::new(move |_nid, ev| {
            if ev.button == Some(PointerButton::Left) {
                if slider_up.pointer_up() {
                    ev.handled = true;
                }
                ev.capture = Some(false);
            }
        }));
        id
    }

    /// Dispatches a pointer event directly using the node's `window_rect` in `Scene`.
    pub fn handle_scene_pointer_down(
        &self,
        scene: &mut Scene,
        node: NodeId,
        window_x: f32,
        button: PointerButton,
    ) -> bool {
        if button != PointerButton::Left {
            return false;
        }
        let rect = scene.nodes.get(node).map(|n| n.window_rect).unwrap_or(Rect::ZERO);
        if self.pointer_down(window_x - rect.x, rect.width) {
            scene.set_pointer_capture(Some(node));
            scene.mark_dirty(node, DirtyFlags::PAINT);
            true
        } else {
            false
        }
    }

    pub fn handle_scene_pointer_move(&self, scene: &mut Scene, node: NodeId, window_x: f32) {
        let rect = scene.nodes.get(node).map(|n| n.window_rect).unwrap_or(Rect::ZERO);
        self.pointer_move(window_x - rect.x, rect.width);
        scene.mark_dirty(node, DirtyFlags::PAINT);
    }

    pub fn handle_scene_pointer_up(&self, scene: &mut Scene, node: NodeId) {
        if self.pointer_up() {
            if scene.captured_node == Some(node) {
                scene.set_pointer_capture(None);
            }
            scene.mark_dirty(node, DirtyFlags::PAINT);
        }
    }

    pub fn paint(&self, bounds: Rect, list: &mut DisplayList) {
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let w = bounds.width;
        let h = bounds.height;
        if w.is_finite() && w > 0.0 {
            g.last_rect = bounds;
            g.last_width = w;
        }

        let thickness = if g.interactive && (g.hover || g.dragging) {
            7.0_f32
        } else {
            4.0_f32
        };
        let y = bounds.y + (h - thickness) * 0.5;
        let r = thickness * 0.5;

        list.push(DisplayCommand::FillRoundedRect {
            rect: Rect::new(bounds.x, y, w, thickness),
            radii: [r; 4],
            brush: Brush::Solid(g.track),
            shadow: None,
        });

        let filled = (g.value.clamp(0.0, 1.0) as f32) * w;
        if filled > 0.5 {
            list.push(DisplayCommand::FillRoundedRect {
                rect: Rect::new(bounds.x, y, filled.max(thickness), thickness),
                radii: [r; 4],
                brush: g.fill.clone(),
                shadow: None,
            });
        }

        if g.frosted && w > 8.0 {
            list.push(DisplayCommand::DrawLine {
                p0: [bounds.x + 3.0, y + 0.5],
                p1: [bounds.x + w - 3.0, y + 0.5],
                brush: Brush::Solid(g.frost_color),
                width: 1.0,
                cap: LineCap::Round,
            });
        }

        if g.prism && g.interactive && w >= 4.0 && h >= 4.0 {
            let lh = (h - 2.0).min(if g.hover || g.dragging { 14.0 } else { 12.0 });
            let lw = (w - 2.0).min(lh * 1.55);
            let lx = (filled - lw * 0.5).clamp(1.0, (w - lw - 1.0).max(1.0));
            let lens = Rect::new(bounds.x + lx, bounds.y + (h - lh) * 0.5, lw, lh);
            let track_rect = Rect::new(bounds.x, y, filled, thickness);
            PrismGlass::draw_lens(list, lens, track_rect, g.fill.clone());
        }
    }
}

impl CustomControl for MiniSlider {
    fn measure(
        &self,
        known: taffy::Size<Option<f32>>,
        available: taffy::Size<AvailableSpace>,
        _text: &mut TextEngine,
    ) -> taffy::Size<f32> {
        let width = known.width.unwrap_or(match available.width {
            AvailableSpace::Definite(w) => w,
            _ => 100.0,
        });
        taffy::Size {
            width,
            height: known.height.unwrap_or(16.0),
        }
    }

    fn paint(&self, bounds: Rect, list: &mut DisplayList, _text: &mut TextEngine) {
        MiniSlider::paint(self, bounds, list);
    }
}

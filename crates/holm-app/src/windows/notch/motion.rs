//! `NotchWindow` springs, tweens, `TweenOutputs` -> `Scene::set_transform` bridge,
//! hover timers (`140ms`/`300ms`), `Unfold`, `SetView`, `PulseElement`, `AnimateToolSwitch`,
//! `RollClock`, `Breathe`, hover boost, `Jiggle`, and `_stayClosed`.

use std::sync::{Arc, Mutex};

use holm_core::layout::NotchPlacement;
use holm_core::settings::AppSettings;
use holm_core::spring::{SpringConfig, SpringValue};
use holm_ui::display_list::Rect;
use holm_ui::{
    DirtyFlags, MotionScheduler, MotionStepResult, NodeId, NotchShapeTarget, TweenEase,
    TweenSpec, UiEngine,
};
use rustc_hash::FxHashMap;

use crate::host::HostSession;
use crate::state::{MAX_EAR, timers};
use crate::windows::notch::shape::NotchShape;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TweenProp {
    Opacity,
    Scale,
    TranslateY,
    BreathOpacity,
}

#[derive(Debug, Clone, Copy)]
pub struct PendingVisibilityChange {
    pub node: NodeId,
    pub visible: bool,
    pub reset_scale: bool,
}

pub type TweenOutputMap = Arc<Mutex<FxHashMap<(NodeId, TweenProp), f32>>>;
pub type PendingDoneQueue = Arc<Mutex<Vec<PendingVisibilityChange>>>;

/// Manages all `NotchWindow` motion state, springs, tween output flushing, and hover timers.
pub struct NotchMotion {
    pub tween_out: TweenOutputMap,
    pub pending_done: PendingDoneQueue,
    slot_ids: FxHashMap<NodeId, u64>,
    next_slot_id: u64,
    pub motion_running: bool,
    pub shape_animating: bool,
    pub hover_boost: bool,
    pub stay_closed: bool,
    pub suppress_pointer_exit_until_s: f64,
    pub closed_at: [f32; 2],
    pub drag_skew_deg: f32,
    /// The window's left edge at the last step of a position drag: the lean follows each step.
    pub drag_last_left: Option<f64>,
    pub breathe_node: Option<NodeId>,
    pub breathe_active: bool,
    pub breathe_dir_up: bool,
}

impl Default for NotchMotion {
    fn default() -> Self {
        Self::new()
    }
}

impl NotchMotion {
    pub const EXPAND_DELAY_S: f64 = 0.140;
    pub const COLLAPSE_DELAY_S: f64 = 0.300;
    pub const BREATHE_HALF_CYCLE_S: f64 = 0.550;

    pub fn new() -> Self {
        Self {
            tween_out: Arc::new(Mutex::new(FxHashMap::default())),
            pending_done: Arc::new(Mutex::new(Vec::new())),
            slot_ids: FxHashMap::default(),
            next_slot_id: 100,
            motion_running: false,
            shape_animating: false,
            hover_boost: false,
            stay_closed: false,
            suppress_pointer_exit_until_s: 0.0,
            closed_at: [0.0, 0.0],
            drag_skew_deg: 0.0,
            drag_last_left: None,
            breathe_node: None,
            breathe_active: false,
            breathe_dir_up: false,
        }
    }

    /// Initializes the 6 `NotchWindow` springs on `MotionScheduler` with exact C# values/tolerances.
    pub fn init_scheduler(&self, motion: &mut MotionScheduler, now_s: f64) {
        motion.w = SpringValue::with_tolerances(150.0, 0.25, 3.0);
        motion.h = SpringValue::with_tolerances(30.0, 0.25, 3.0);
        motion.r = SpringValue::with_tolerances(15.0, 0.15, 2.0);
        motion.ear = SpringValue::with_tolerances(MAX_EAR, 0.1, 1.5);
        motion.scale = SpringValue::with_tolerances(1.0, 0.0008, 0.015);
        motion.drag_lean = SpringValue::with_tolerances(0.0, 0.08, 0.5);

        motion.set_timer(timers::TIMER_EXPAND_140MS, Self::EXPAND_DELAY_S, false, now_s);
        motion.set_timer(
            timers::TIMER_COLLAPSE_300MS,
            Self::COLLAPSE_DELAY_S,
            false,
            now_s,
        );
    }

    pub fn spring_config(settings: &AppSettings) -> SpringConfig {
        SpringConfig::new(
            if settings.bounce {
                settings.bounce_level
            } else {
                0.0
            },
            settings.jelly,
        )
    }

    fn slot_of(&mut self, node: NodeId) -> u64 {
        if let Some(&id) = self.slot_ids.get(&node) {
            return id;
        }
        let id = self.next_slot_id;
        self.next_slot_id += 1;
        self.slot_ids.insert(node, id);
        id
    }

    pub fn stop_hover_timers(&self, motion: &mut MotionScheduler, now_s: f64) {
        motion.set_timer_enabled(timers::TIMER_EXPAND_140MS, false, now_s);
        motion.set_timer_enabled(timers::TIMER_COLLAPSE_300MS, false, now_s);
    }

    pub fn arm_expand_140ms(&self, motion: &mut MotionScheduler, now_s: f64) {
        motion.set_timer_enabled(timers::TIMER_COLLAPSE_300MS, false, now_s);
        motion.set_timer(timers::TIMER_EXPAND_140MS, Self::EXPAND_DELAY_S, true, now_s);
    }

    pub fn disarm_expand_140ms(&self, motion: &mut MotionScheduler, now_s: f64) {
        motion.set_timer_enabled(timers::TIMER_EXPAND_140MS, false, now_s);
    }

    pub fn arm_collapse_300ms(&self, motion: &mut MotionScheduler, now_s: f64) {
        motion.set_timer(
            timers::TIMER_COLLAPSE_300MS,
            Self::COLLAPSE_DELAY_S,
            true,
            now_s,
        );
    }

    pub fn disarm_collapse_300ms(&self, motion: &mut MotionScheduler, now_s: f64) {
        motion.set_timer_enabled(timers::TIMER_COLLAPSE_300MS, false, now_s);
    }

    pub fn record_closed_at(&mut self, pointer: [f32; 2]) {
        self.stay_closed = true;
        self.closed_at = pointer;
    }

    pub fn hold_open_after_ui_rebuild(&mut self, now_s: f64, ms: f64) {
        let until = now_s + (ms / 1000.0).max(0.0);
        if until > self.suppress_pointer_exit_until_s {
            self.suppress_pointer_exit_until_s = until;
        }
    }

    #[inline]
    pub fn is_pointer_exit_suppressed(&self, now_s: f64) -> bool {
        now_s < self.suppress_pointer_exit_until_s
    }

    pub fn maybe_clear_stay_closed(&mut self, pointer: [f32; 2]) {
        if self.stay_closed {
            let dx = pointer[0] - self.closed_at[0];
            let dy = pointer[1] - self.closed_at[1];
            if dx * dx + dy * dy > 9.0 {
                self.stay_closed = false;
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn move_shape_to(
        &mut self,
        engine: &mut UiEngine,
        shape: &mut NotchShape,
        session: &mut Option<&mut dyn HostSession>,
        settings: &AppSettings,
        dev_top: i32,
        target: NotchShapeTarget,
        grow: bool,
        mini: bool,
        resize_open_height: bool,
        popup_rects: &[Rect],
        popup_bottom: Option<f64>,
    ) {
        self.hover_boost = false;
        self.shape_animating = true;
        let cfg = Self::spring_config(settings);
        let (w_resp, w_damp, h_resp, mut h_damp, r_resp, r_damp, ear_resp, ear_damp, s_resp, s_damp) =
            if mini {
                (0.30, 0.78, 0.27, 1.00, 0.30, 1.00, 0.28, 1.00, 0.30, 0.82)
            } else if grow {
                (0.34, 0.63, 0.38, 0.60, 0.36, 0.64, 0.34, 0.68, 0.36, 0.63)
            } else {
                (0.30, 0.73, 0.33, 0.75, 0.30, 0.75, 0.28, 0.85, 0.30, 0.74)
            };
        if resize_open_height {
            h_damp = 1.0;
        }

        engine.motion.w.retarget_with(target.w, w_resp, w_damp, cfg);
        engine.motion.h.retarget_with(target.h, h_resp, h_damp, cfg);
        engine.motion.r.retarget_with(target.r, r_resp, r_damp, cfg);
        engine
            .motion
            .ear
            .retarget_with(target.ear, ear_resp, ear_damp, cfg);
        engine
            .motion
            .scale
            .retarget_with(target.scale, s_resp, s_damp, cfg);

        shape.ensure_window_height_for_animation(
            engine,
            session,
            target.h.max(engine.motion.h.value),
            target.scale.max(engine.motion.scale.value),
            popup_bottom,
        );
        // While it moves, the mouse region covers both where the shape is and where it is going
        // (as C#): Win32 clips the drawing to it, so it must be there before the first frame.
        shape.update_hit_region(
            engine,
            target.w.max(engine.motion.w.value),
            target.h.max(engine.motion.h.value),
            target.scale.max(engine.motion.scale.value),
            popup_rects,
        );
        // Room for the springs' overshoot before the first frame: a higher Bounce level swings
        // past the usual 12 %, and widening the window mid-animation moved the content sideways.
        // Peak of a spring starting at rest: target + step * exp(-d*pi / sqrt(1 - d^2)).
        let peak = |sp: &holm_core::spring::SpringValue| {
            let d = sp.damping.clamp(0.05, 1.0);
            let over = if d < 1.0 {
                (-d * std::f64::consts::PI / (1.0 - d * d).sqrt()).exp()
            } else {
                0.0
            };
            sp.target.max(sp.value) + (sp.target - sp.value).abs() * over
        };
        let (peak_w, peak_scale) = (peak(&engine.motion.w), peak(&engine.motion.scale));
        shape.fit_window_width(
            engine,
            session,
            settings,
            dev_top,
            (peak_w + 2.0 * MAX_EAR) * peak_scale,
        );
        self.motion_running = true;
    }

    #[allow(clippy::too_many_arguments)]
    pub fn snap_shape(
        &mut self,
        engine: &mut UiEngine,
        shape: &mut NotchShape,
        session: &mut Option<&mut dyn HostSession>,
        settings: &AppSettings,
        dev_top: i32,
        target: NotchShapeTarget,
        popup_rects: &[Rect],
        popup_bottom: Option<f64>,
    ) {
        self.hover_boost = false;
        self.motion_running = false;
        self.shape_animating = false;
        self.drag_skew_deg = 0.0;
        engine.motion.snap_notch(target);
        if let Some(scene) = engine.scene_mut(holm_ui::SurfaceRole::OverlayNotch) {
            shape.set_root_skew_and_scale(scene, 0.0, target.scale);
            shape.apply_shape(scene, target.w, target.h, target.r, target.ear, target.scale);
        }
        shape.fit_window_width(
            engine,
            session,
            settings,
            dev_top,
            (target.w + 2.0 * MAX_EAR) * target.scale,
        );
        shape.fit_window_height(engine, session, target.h, target.scale, popup_bottom);
        shape.update_hit_region(engine, target.w, target.h, target.scale, popup_rects);
    }

    #[allow(clippy::too_many_arguments)]
    pub fn set_hover_boost(
        &mut self,
        engine: &mut UiEngine,
        shape: &mut NotchShape,
        session: &mut Option<&mut dyn HostSession>,
        settings: &AppSettings,
        shape_w: f64,
        shape_h: f64,
        shape_r: f64,
        shape_scale: f64,
        mini: bool,
        on: bool,
        popup_rects: &[Rect],
        popup_bottom: Option<f64>,
    ) {
        if on == self.hover_boost {
            return;
        }
        self.hover_boost = on;
        if !settings.animations {
            return;
        }
        let cfg = Self::spring_config(settings);
        if on {
            self.shape_animating = true;
            let (tw, th, tr, ts) = (shape_w + 8.0, shape_h + 2.0, shape_r + 1.0, shape_scale * 1.03);
            engine.motion.w.retarget_with(tw, 0.28, 0.62, cfg);
            engine.motion.h.retarget_with(th, 0.30, 0.62, cfg);
            engine.motion.r.retarget_with(tr, 0.28, 0.65, cfg);
            engine.motion.scale.retarget_with(ts, 0.28, 0.62, cfg);
            shape.ensure_window_height_for_animation(engine, session, th, ts, popup_bottom);
            shape.update_hit_region(engine, tw, th, ts, popup_rects);
            self.motion_running = true;
        } else {
            // Back to the resting shape, in mini too (C# `SetHoverBoost(false)`).
            let _ = mini;
            self.shape_animating = true;
            engine.motion.w.retarget_with(shape_w, 0.28, 0.62, cfg);
            engine.motion.h.retarget_with(shape_h, 0.30, 0.62, cfg);
            engine.motion.r.retarget_with(shape_r, 0.28, 0.65, cfg);
            engine.motion.scale.retarget_with(shape_scale, 0.28, 0.62, cfg);
            self.motion_running = true;
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn jiggle(
        &mut self,
        engine: &mut UiEngine,
        shape: &mut NotchShape,
        session: &mut Option<&mut dyn HostSession>,
        settings: &AppSettings,
        shape_w: f64,
        shape_h: f64,
        shape_scale: f64,
        popup_rects: &[Rect],
        popup_bottom: Option<f64>,
    ) {
        if !settings.animations {
            return;
        }
        self.shape_animating = true;
        let cfg = Self::spring_config(settings);
        engine.motion.w.kick_with(500.0, Some(0.30), Some(0.58), cfg);
        engine.motion.h.kick_with(-300.0, Some(0.32), Some(0.58), cfg);
        engine.motion.scale.kick_with(0.5, Some(0.30), Some(0.58), cfg);
        shape.ensure_window_height_for_animation(
            engine,
            session,
            shape_h * 1.35,
            shape_scale * 1.15,
            popup_bottom,
        );
        shape.update_hit_region(
            engine,
            shape_w * 1.3,
            shape_h * 1.35,
            shape_scale * 1.15,
            popup_rects,
        );
        self.motion_running = true;
    }

    #[allow(clippy::too_many_arguments)]
    pub fn pulse_notch(
        &mut self,
        engine: &mut UiEngine,
        shape: &mut NotchShape,
        session: &mut Option<&mut dyn HostSession>,
        settings: &AppSettings,
        shape_w: f64,
        shape_h: f64,
        shape_scale: f64,
        w_vel: f64,
        h_vel: f64,
        s_vel: f64,
        popup_rects: &[Rect],
        popup_bottom: Option<f64>,
    ) {
        if !settings.animations {
            return;
        }
        self.shape_animating = true;
        let cfg = Self::spring_config(settings);
        engine.motion.w.kick_with(w_vel, Some(0.30), Some(0.58), cfg);
        engine.motion.h.kick_with(h_vel, Some(0.32), Some(0.58), cfg);
        engine.motion.scale.kick_with(s_vel, Some(0.30), Some(0.58), cfg);
        shape.ensure_window_height_for_animation(
            engine,
            session,
            shape_h + 6.0,
            shape_scale * 1.05,
            popup_bottom,
        );
        shape.update_hit_region(
            engine,
            shape_w + 12.0,
            shape_h + 6.0,
            shape_scale * 1.05,
            popup_rects,
        );
        self.motion_running = true;
    }

    pub fn lean_while_dragging(
        &mut self,
        engine: &mut UiEngine,
        settings: &AppSettings,
        offset: f64,
    ) {
        if !settings.animations {
            return;
        }
        let cfg = Self::spring_config(settings);
        engine.motion.drag_lean.retarget_with(offset, 0.18, 0.65, cfg);
        self.motion_running = true;
    }

    /// Applies the stepped spring state from `MotionStepResult` onto `Scene`, window size, and hit regions.
    #[allow(clippy::too_many_arguments)]
    pub fn step_shape(
        &mut self,
        step: &MotionStepResult,
        engine: &mut UiEngine,
        shape: &mut NotchShape,
        session: &mut Option<&mut dyn HostSession>,
        settings: &AppSettings,
        dev_top: i32,
        shape_w: f64,
        shape_h: f64,
        shape_scale: f64,
        mini: bool,
        popup_rects: &[Rect],
        popup_bottom: Option<f64>,
    ) {
        let h_min = if mini && !self.hover_boost { 1.0 } else { 12.0 };
        let mut h = step.h.max(if shape_h < h_min { 1.0 } else { h_min });
        let w = step.w.max(1.0);
        let mut scale = step.scale.max(0.1);
        let mut skew = 0.0_f64;

        if step.drag_lean.abs() > 1e-6 || self.drag_skew_deg.abs() > 1e-4 {
            let lean_limit = ((shape.window_width / scale - w) / 2.0 - MAX_EAR).clamp(0.0, 18.0);
            let lean = step.drag_lean.clamp(-lean_limit, lean_limit);
            skew = lean.abs();
            let h_floor = h.min(h_min);
            h = h
                .max(h_floor)
                .max(h * (1.0 - (step.drag_lean.abs() / 225.0).min(0.08)));
            self.drag_skew_deg = (lean / h).atan().to_degrees() as f32;
        } else {
            self.drag_skew_deg = 0.0;
        }

        let frame_width = w + 2.0 * (MAX_EAR + skew);
        scale = NotchPlacement::fit_scale(scale, frame_width, shape.screen_width);
        shape.ensure_frame_fits(
            engine,
            session,
            settings,
            dev_top,
            frame_width * scale,
            h,
            scale,
            popup_rects,
            popup_bottom,
        );
        let client_width = shape.window_width / scale.max(0.1);
        let max_width = shape.screen_width.min(client_width.max(frame_width.min(shape.screen_width)));
        scale = NotchPlacement::fit_scale(scale, frame_width, max_width);

        if let Some(scene) = engine.scene_mut(holm_ui::SurfaceRole::OverlayNotch) {
            shape.set_root_skew_and_scale(scene, self.drag_skew_deg, scale);
            shape.apply_shape(
                scene,
                w,
                h,
                step.r.max(0.0),
                step.ear.max(0.0),
                scale,
            );
        }

        let springs_active = engine.motion.any_spring_active();
        if !springs_active && self.motion_running {
            self.on_shape_settled(engine, shape, shape_w, shape_h, shape_scale, popup_rects);
        }
    }

    /// Finalizes a notch shape transition without resizing or moving the overlay window
    /// (`Holm.App/NotchWindow.cs:568-573` `OnShapeSettled`).
    pub fn on_shape_settled(
        &mut self,
        engine: &UiEngine,
        shape: &mut NotchShape,
        shape_w: f64,
        shape_h: f64,
        shape_scale: f64,
        popup_rects: &[Rect],
    ) {
        self.motion_running = false;
        self.shape_animating = false;
        shape.update_hit_region(engine, shape_w, shape_h, shape_scale, popup_rects);
    }

    pub fn start_node_tween(
        &mut self,
        engine: &mut UiEngine,
        node: NodeId,
        prop: TweenProp,
        prop_name: &'static str,
        spec: TweenSpec,
        done: Option<Box<dyn FnOnce() + Send + Sync>>,
    ) {
        let slot = self.slot_of(node);
        let out = Arc::clone(&self.tween_out);
        engine.motion.start_tween(
            slot,
            prop_name,
            spec,
            Box::new(move |val| {
                out.lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .insert((node, prop), val as f32);
            }),
            done,
        );
    }

    pub fn stop_node_tween(&mut self, engine: &mut UiEngine, node: NodeId, prop_name: &'static str) {
        let slot = self.slot_of(node);
        engine.motion.stop_tween(slot, prop_name);
    }

    /// Transitions a view root node in/out (`NotchWindow.Motion.cs:216-253`).
    pub fn set_view(
        &mut self,
        engine: &mut UiEngine,
        node: NodeId,
        is_expanded_view: bool,
        show: bool,
        animate: bool,
        now_s: f64,
    ) {
        let origin = if is_expanded_view {
            [0.5, 0.0]
        } else {
            [0.5, 0.5]
        };

        let shown;
        let (cur_visible, cur_opacity, cur_scale) = {
            let Some(scene) = engine.scene_mut(holm_ui::SurfaceRole::OverlayNotch) else {
                return;
            };
            let Some(n) = scene.nodes.get_mut(node) else {
                return;
            };
            n.transform.origin = origin;
            shown = n.hit_test_visible;
            n.hit_test_visible = show;
            (n.visible, n.transform.opacity as f64, n.transform.scale[0] as f64)
        };

        if !animate {
            self.stop_node_tween(engine, node, "opacity");
            self.stop_node_tween(engine, node, "scale");
            if let Some(scene) = engine.scene_mut(holm_ui::SurfaceRole::OverlayNotch) {
                scene.set_visible(node, show);
                if let Some(mut t) = scene.nodes.get(node).map(|n| n.transform) {
                    t.opacity = if show { 1.0 } else { 0.0 };
                    t.scale = [1.0, 1.0];
                    t.origin = origin;
                    scene.set_transform(node, t);
                }
            }
            return;
        }
        // Already showing, or already gone or on its way out (C# `if (show == shown) return`):
        // a second apply_state while opening restarted the pop and fade from the middle.
        if (show && shown && cur_visible) || (!show && !shown) {
            return;
        }

        if show {
            let reversing = cur_visible && cur_opacity > 0.01;
            if let Some(scene) = engine.scene_mut(holm_ui::SurfaceRole::OverlayNotch) {
                scene.set_visible(node, true);
            }
            let delay = if reversing {
                0.0
            } else if is_expanded_view {
                0.035
            } else {
                0.095
            };
            let start_scale = if reversing {
                cur_scale
            } else if is_expanded_view {
                0.91
            } else {
                0.84
            };
            self.start_node_tween(
                engine,
                node,
                TweenProp::Opacity,
                "opacity",
                TweenSpec {
                    from: cur_opacity,
                    to: 1.0,
                    start_s: now_s,
                    delay_s: delay,
                    duration_s: if is_expanded_view { 0.220 } else { 0.180 },
                    ease: TweenEase::QuadOut,
                },
                None,
            );
            self.start_node_tween(
                engine,
                node,
                TweenProp::Scale,
                "scale",
                TweenSpec {
                    from: start_scale,
                    to: 1.0,
                    start_s: now_s,
                    delay_s: if is_expanded_view { 0.0 } else { delay },
                    duration_s: if is_expanded_view { 0.480 } else { 0.420 },
                    ease: TweenEase::Bouncy,
                },
                None,
            );
        } else {
            if !cur_visible || cur_opacity <= 0.0 {
                if let Some(scene) = engine.scene_mut(holm_ui::SurfaceRole::OverlayNotch) {
                    scene.set_visible(node, false);
                }
                return;
            }
            let pending = Arc::clone(&self.pending_done);
            self.start_node_tween(
                engine,
                node,
                TweenProp::Opacity,
                "opacity",
                TweenSpec {
                    from: cur_opacity,
                    to: 0.0,
                    start_s: now_s,
                    delay_s: 0.0,
                    duration_s: if is_expanded_view { 0.110 } else { 0.100 },
                    ease: TweenEase::QuadIn,
                },
                Some(Box::new(move || {
                    pending
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .push(PendingVisibilityChange {
                            node,
                            visible: false,
                            reset_scale: true,
                        });
                })),
            );
            self.start_node_tween(
                engine,
                node,
                TweenProp::Scale,
                "scale",
                TweenSpec {
                    from: cur_scale,
                    to: if is_expanded_view { 0.95 } else { 0.90 },
                    start_s: now_s,
                    delay_s: 0.0,
                    duration_s: if is_expanded_view { 0.190 } else { 0.150 },
                    ease: TweenEase::QuadIn,
                },
                None,
            );
        }
    }

    /// Cascading top-to-bottom unfold for up to 8 visible parts (`NotchWindow.Motion.cs:259-308`).
    pub fn unfold(&mut self, engine: &mut UiEngine, parts: &[NodeId], now_s: f64) {
        let visible_parts: Vec<NodeId> = {
            let Some(scene) = engine.scene(holm_ui::SurfaceRole::OverlayNotch) else {
                return;
            };
            parts
                .iter()
                .copied()
                .filter(|&id| scene.nodes.get(id).is_some_and(|n| n.visible))
                .take(8)
                .collect()
        };
        for (i, part) in visible_parts.into_iter().enumerate() {
            let start_y = -((8 + 5 * i).min(34) as f64);
            let delay = (i.min(6) as f64) * 0.014;
            // A delayed tween sets its start value only when it begins: without this the lower
            // rows showed in their final place, then jumped up and slid back down.
            if delay > 0.0
                && let Some(scene) = engine.scene_mut(holm_ui::SurfaceRole::OverlayNotch)
                && let Some(mut t) = scene.nodes.get(part).map(|n| n.transform)
            {
                t.translate[1] = start_y as f32;
                scene.set_transform(part, t);
            }
            self.start_node_tween(
                engine,
                part,
                TweenProp::TranslateY,
                "translate_y",
                TweenSpec {
                    from: start_y,
                    to: 0.0,
                    start_s: now_s,
                    delay_s: delay,
                    duration_s: 0.480,
                    ease: TweenEase::Bouncy,
                },
                None,
            );
        }
    }

    pub fn animate_tool_switch(
        &mut self,
        engine: &mut UiEngine,
        node: NodeId,
        animations: bool,
        now_s: f64,
    ) {
        if !animations {
            if let Some(scene) = engine.scene_mut(holm_ui::SurfaceRole::OverlayNotch)
                && let Some(mut t) = scene.nodes.get(node).map(|n| n.transform)
            {
                t.opacity = 1.0;
                t.translate[1] = 0.0;
                scene.set_transform(node, t);
            }
            return;
        }
        self.start_node_tween(
            engine,
            node,
            TweenProp::Opacity,
            "opacity",
            TweenSpec {
                from: 0.15,
                to: 1.0,
                start_s: now_s,
                delay_s: 0.0,
                duration_s: 0.180,
                ease: TweenEase::QuadOut,
            },
            None,
        );
        self.start_node_tween(
            engine,
            node,
            TweenProp::TranslateY,
            "translate_y",
            TweenSpec {
                from: 12.0,
                to: 0.0,
                start_s: now_s,
                delay_s: 0.0,
                duration_s: 0.340,
                ease: TweenEase::Bouncy,
            },
            None,
        );
    }

    pub fn pulse_element(
        &mut self,
        engine: &mut UiEngine,
        node: NodeId,
        animations: bool,
        now_s: f64,
    ) {
        if !animations {
            return;
        }
        if let Some(scene) = engine.scene_mut(holm_ui::SurfaceRole::OverlayNotch)
            && let Some(mut t) = scene.nodes.get(node).map(|n| n.transform)
        {
            t.origin = [0.5, 0.5];
            scene.set_transform(node, t);
        }
        self.start_node_tween(
            engine,
            node,
            TweenProp::Scale,
            "scale",
            TweenSpec {
                from: 0.90,
                to: 1.0,
                start_s: now_s,
                delay_s: 0.0,
                duration_s: 0.280,
                ease: TweenEase::Snappy,
            },
            None,
        );
    }

    pub fn roll_clock(
        &mut self,
        engine: &mut UiEngine,
        clock_node: NodeId,
        animations: bool,
        now_s: f64,
    ) {
        if !animations {
            return;
        }
        self.start_node_tween(
            engine,
            clock_node,
            TweenProp::TranslateY,
            "roll",
            TweenSpec {
                from: 9.0,
                to: 0.0,
                start_s: now_s,
                delay_s: 0.0,
                duration_s: 0.420,
                ease: TweenEase::Bouncy,
            },
            None,
        );
        self.start_node_tween(
            engine,
            clock_node,
            TweenProp::Opacity,
            "roll-fade",
            TweenSpec {
                from: 0.2,
                to: 1.0,
                start_s: now_s,
                delay_s: 0.0,
                duration_s: 0.260,
                ease: TweenEase::Linear,
            },
            None,
        );
    }

    pub fn start_breathe(&mut self, engine: &mut UiEngine, dot_node: NodeId, animations: bool, now_s: f64) {
        self.breathe_node = Some(dot_node);
        self.breathe_active = true;
        self.breathe_dir_up = false;
        if !animations {
            if let Some(scene) = engine.scene_mut(holm_ui::SurfaceRole::OverlayNotch)
                && let Some(mut t) = scene.nodes.get(dot_node).map(|n| n.transform)
            {
                t.opacity = 1.0;
                scene.set_transform(dot_node, t);
            }
            return;
        }
        self.arm_breathe_half(engine, dot_node, now_s);
    }

    pub fn stop_breathe(&mut self, engine: &mut UiEngine) {
        self.breathe_active = false;
        if let Some(node) = self.breathe_node {
            self.stop_node_tween(engine, node, "breathe");
            if let Some(scene) = engine.scene_mut(holm_ui::SurfaceRole::OverlayNotch)
                && let Some(mut t) = scene.nodes.get(node).map(|n| n.transform)
            {
                t.opacity = 1.0;
                scene.set_transform(node, t);
            }
        }
    }

    fn arm_breathe_half(&mut self, engine: &mut UiEngine, dot_node: NodeId, now_s: f64) {
        let (from, to) = if self.breathe_dir_up {
            (0.35, 1.0)
        } else {
            (1.0, 0.35)
        };
        let slot = self.slot_of(dot_node);
        let out = Arc::clone(&self.tween_out);
        let pending = Arc::clone(&self.pending_done);
        engine.motion.start_tween(
            slot,
            "breathe",
            TweenSpec {
                from,
                to,
                start_s: now_s,
                delay_s: 0.0,
                duration_s: Self::BREATHE_HALF_CYCLE_S,
                ease: TweenEase::SineOut,
            },
            Box::new(move |val| {
                out.lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .insert((dot_node, TweenProp::BreathOpacity), val as f32);
            }),
            Some(Box::new(move || {
                pending
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push(PendingVisibilityChange {
                        node: dot_node,
                        visible: true,
                        reset_scale: false,
                    });
            })),
        );
    }

    /// Flushes `TweenOutputs` and `pending_done` visibility updates into `Scene` BEFORE rendering.
    pub fn flush_to_scene(&mut self, engine: &mut UiEngine, animations: bool, now_s: f64) {
        let updates: Vec<((NodeId, TweenProp), f32)> = {
            let mut g = self.tween_out.lock().unwrap_or_else(|e| e.into_inner());
            g.drain().collect()
        };
        if let Some(scene) = engine.scene_mut(holm_ui::SurfaceRole::OverlayNotch) {
            for ((node, prop), val) in updates {
                if let Some(n) = scene.nodes.get_mut(node) {
                    match prop {
                        TweenProp::Opacity | TweenProp::BreathOpacity => {
                            n.transform.opacity = val.clamp(0.0, 1.0);
                        }
                        TweenProp::Scale => {
                            n.transform.scale = [val, val];
                        }
                        TweenProp::TranslateY => {
                            n.transform.translate[1] = val;
                        }
                    }
                    scene.mark_dirty(node, DirtyFlags::TRANSFORM);
                }
            }
        }

        let dones: Vec<PendingVisibilityChange> = {
            let mut g = self.pending_done.lock().unwrap_or_else(|e| e.into_inner());
            g.drain(..).collect()
        };
        let mut rearm_breathe = false;
        for d in dones {
            if Some(d.node) == self.breathe_node && d.visible && !d.reset_scale {
                if self.breathe_active && animations {
                    rearm_breathe = true;
                }
                continue;
            }
            if let Some(scene) = engine.scene_mut(holm_ui::SurfaceRole::OverlayNotch) {
                scene.set_visible(d.node, d.visible);
                if d.reset_scale
                    && let Some(mut t) = scene.nodes.get(d.node).map(|n| n.transform)
                {
                    t.scale = [1.0, 1.0];
                    scene.set_transform(d.node, t);
                }
            }
        }
        if rearm_breathe && let Some(node) = self.breathe_node {
            self.breathe_dir_up = !self.breathe_dir_up;
            self.arm_breathe_half(engine, node, now_s);
        }
    }

    pub fn fade_wing(
        &mut self,
        engine: &mut UiEngine,
        node: NodeId,
        show: bool,
        animate: bool,
        now_s: f64,
    ) {
        let cur_opacity = engine
            .scene(holm_ui::SurfaceRole::OverlayNotch)
            .and_then(|s| s.nodes.get(node))
            .map(|n| n.transform.opacity as f64)
            .unwrap_or(0.0);

        if let Some(scene) = engine.scene_mut(holm_ui::SurfaceRole::OverlayNotch)
            && let Some(n) = scene.nodes.get_mut(node)
        {
            n.hit_test_visible = show;
        }

        if !animate {
            self.stop_node_tween(engine, node, "opacity");
            if let Some(scene) = engine.scene_mut(holm_ui::SurfaceRole::OverlayNotch) {
                scene.set_visible(node, show);
                if let Some(mut t) = scene.nodes.get(node).map(|n| n.transform) {
                    t.opacity = if show { 1.0 } else { 0.0 };
                    scene.set_transform(node, t);
                }
            }
            return;
        }

        if show {
            if let Some(scene) = engine.scene_mut(holm_ui::SurfaceRole::OverlayNotch) {
                scene.set_visible(node, true);
            }
            self.start_node_tween(
                engine,
                node,
                TweenProp::Opacity,
                "opacity",
                TweenSpec {
                    from: cur_opacity,
                    to: 1.0,
                    start_s: now_s,
                    delay_s: 0.120,
                    duration_s: 0.260,
                    ease: TweenEase::QuadOut,
                },
                None,
            );
        } else {
            let pending = Arc::clone(&self.pending_done);
            self.start_node_tween(
                engine,
                node,
                TweenProp::Opacity,
                "opacity",
                TweenSpec {
                    from: cur_opacity,
                    to: 0.0,
                    start_s: now_s,
                    delay_s: 0.0,
                    duration_s: 0.110,
                    ease: TweenEase::QuadIn,
                },
                Some(Box::new(move || {
                    pending
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .push(PendingVisibilityChange {
                            node,
                            visible: false,
                            reset_scale: false,
                        });
                })),
            );
        }
    }
}

pub fn closed_view_margins(ai_left: bool, ai_right: bool, base: [f32; 4]) -> taffy::Rect<taffy::LengthPercentageAuto> {
    let left = base[0] + if ai_left { 48.0 } else { 0.0 };
    let right = base[2] + if ai_right { 48.0 } else { 0.0 };
    taffy::Rect {
        left: taffy::prelude::length(left),
        top: taffy::prelude::length(base[1]),
        right: taffy::prelude::length(right),
        bottom: taffy::prelude::length(base[3]),
    }
}

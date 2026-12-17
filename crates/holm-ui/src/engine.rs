//! `UiEngine`, multi-surface hosting (`6 SurfaceRole`s), `MotionScheduler`
//! (6 `NotchWindow` springs + 2 `Jelly` springs + tweens + gated timers, `0%` idle CPU),
//! even-pixel width snapping, and offscreen PNG export.

use std::collections::BTreeMap;
use std::sync::Arc;

use holm_core::spring::{Spring, SpringConfig, SpringValue};
use rustc_hash::FxHashMap;

use crate::adapters::{
    AnimationTimingLease, HitRect, NativeWindow, NoNotchWindowPlatform, NotchWindowPlatform,
    QueueUiDispatcher, ScreenPlatform, UiDispatcher,
};
use crate::display_list::DisplayList;
use crate::renderer::{ActiveRenderer, CpuRenderer, RenderBackend, RenderError, TextureStore};
use crate::scene::{
    ClipboardBridge, CursorKind, KeyCode, KeyDispatchResult, Modifiers, NodeId, PointerButton,
    Scene,
};
use crate::text::TextEngine;

pub const BASE_WIDTH: f64 = 560.0;
pub const EXPANDED_WIDTH: f64 = 520.0;
pub const MAX_EAR: f64 = 10.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SurfaceRole {
    OverlayNotch,
    HubWindow,
    ColorPickerOverlay,
    StreamViewer,
    StreamBadge,
    CallWindow,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TweenEase {
    Linear,
    QuadOut,
    QuadIn,
    Bouncy,
    Snappy,
    Smooth,
    BackOut,
    SineOut,
}

impl TweenEase {
    pub fn eval(self, t: f64) -> f64 {
        let t = t.clamp(0.0, 1.0);
        match self {
            Self::Linear => t,
            Self::QuadOut => 1.0 - (1.0 - t) * (1.0 - t),
            Self::QuadIn => t * t,
            Self::Bouncy => Spring::bouncy().ease(t),
            Self::Snappy => Spring::snappy().ease(t),
            Self::Smooth => Spring::smooth().ease(t),
            Self::BackOut => {
                const C1: f64 = 1.701_58;
                const C3: f64 = C1 + 1.0;
                1.0 + C3 * (t - 1.0).powi(3) + C1 * (t - 1.0).powi(2)
            }
            Self::SineOut => (t * std::f64::consts::FRAC_PI_2).sin(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NotchShapeTarget {
    pub w: f64,
    pub h: f64,
    pub r: f64,
    pub ear: f64,
    pub scale: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TweenSpec {
    pub from: f64,
    pub to: f64,
    pub start_s: f64,
    pub delay_s: f64,
    pub duration_s: f64,
    pub ease: TweenEase,
}

pub struct Tween {
    pub from: f64,
    pub to: f64,
    pub start_s: f64,
    pub delay_s: f64,
    pub duration_s: f64,
    pub ease: TweenEase,
    pub apply: Box<dyn FnMut(f64) + Send + Sync>,
    pub done: Option<Box<dyn FnOnce() + Send + Sync>>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GatedTimer {
    pub id: u64,
    pub interval_s: f64,
    pub next_deadline_s: f64,
    pub enabled: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ContinuousAnimations {
    pub eq_running: bool,
    pub verity_needs_frames: bool,
    pub gif_active: bool,
}

impl ContinuousAnimations {
    pub fn any(self) -> bool {
        self.eq_running || self.verity_needs_frames || self.gif_active
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MotionStepResult {
    pub still_running: bool,
    pub settled_this_frame: bool,
    pub w: f64,
    pub h: f64,
    pub r: f64,
    pub ear: f64,
    pub scale: f64,
    pub drag_lean: f64,
    pub jelly_lean: f64,
    pub jelly_squash: f64,
}

/// Coordinates the 6 `NotchWindow` springs + 2 `SettingsWindow` Jelly springs,
/// active tweens, gated timers, and continuous frame flags with `0%` idle CPU when settled.
pub struct MotionScheduler {
    pub w: SpringValue,
    pub h: SpringValue,
    pub r: SpringValue,
    pub ear: SpringValue,
    pub scale: SpringValue,
    pub drag_lean: SpringValue,
    pub jelly_lean: SpringValue,
    pub jelly_squash: SpringValue,
    pub tweens: BTreeMap<(u64, &'static str), Tween>,
    pub timers: FxHashMap<u64, GatedTimer>,
    pub continuous: ContinuousAnimations,
    was_running: bool,
}

impl Default for MotionScheduler {
    fn default() -> Self {
        Self::new()
    }
}

impl MotionScheduler {
    pub fn new() -> Self {
        Self {
            w: SpringValue::new(190.0),
            h: SpringValue::new(32.0),
            r: SpringValue::new(10.0),
            ear: SpringValue::new(MAX_EAR),
            scale: SpringValue::with_tolerances(1.0, 0.002, 0.05),
            drag_lean: SpringValue::with_tolerances(0.0, 0.05, 0.5),
            jelly_lean: SpringValue::with_tolerances(0.0, 0.05, 0.5),
            jelly_squash: SpringValue::with_tolerances(1.0, 0.002, 0.05),
            tweens: BTreeMap::new(),
            timers: FxHashMap::default(),
            continuous: ContinuousAnimations::default(),
            was_running: false,
        }
    }

    pub fn any_spring_active(&self) -> bool {
        !self.w.is_settled
            || !self.h.is_settled
            || !self.r.is_settled
            || !self.ear.is_settled
            || !self.scale.is_settled
            || !self.drag_lean.is_settled
            || !self.jelly_lean.is_settled
            || !self.jelly_squash.is_settled
    }

    pub fn needs_animation_frames(&self) -> bool {
        self.any_spring_active() || !self.tweens.is_empty() || self.continuous.any()
    }

    pub fn retarget_notch(
        &mut self,
        shape: NotchShapeTarget,
        response: f64,
        damping: f64,
        config: SpringConfig,
    ) {
        self.w.retarget_with(shape.w, response, damping, config);
        self.h.retarget_with(shape.h, response, damping, config);
        self.r.retarget_with(shape.r, response, damping, config);
        self.ear.retarget_with(shape.ear, response, damping, config);
        self.scale
            .retarget_with(shape.scale, response, damping, config);
    }

    pub fn snap_notch(&mut self, shape: NotchShapeTarget) {
        self.w.snap(shape.w);
        self.h.snap(shape.h);
        self.r.snap(shape.r);
        self.ear.snap(shape.ear);
        self.scale.snap(shape.scale);
        self.drag_lean.snap(0.0);
        self.jelly_lean.snap(0.0);
        self.jelly_squash.snap(1.0);
    }

    pub fn start_tween(
        &mut self,
        target: u64,
        property: &'static str,
        spec: TweenSpec,
        mut apply: Box<dyn FnMut(f64) + Send + Sync>,
        done: Option<Box<dyn FnOnce() + Send + Sync>>,
    ) {
        if spec.delay_s <= 0.0 {
            apply(spec.from);
        }
        self.tweens.insert(
            (target, property),
            Tween {
                from: spec.from,
                to: spec.to,
                start_s: spec.start_s,
                delay_s: spec.delay_s,
                duration_s: spec.duration_s,
                ease: spec.ease,
                apply,
                done,
            },
        );
    }

    pub fn stop_tween(&mut self, target: u64, property: &'static str) {
        self.tweens.remove(&(target, property));
    }

    pub fn set_timer(&mut self, id: u64, interval_s: f64, enabled: bool, now_s: f64) {
        let interval = interval_s.max(0.001);
        self.timers.insert(
            id,
            GatedTimer {
                id,
                interval_s: interval,
                next_deadline_s: now_s + interval,
                enabled,
            },
        );
    }

    pub fn set_timer_enabled(&mut self, id: u64, enabled: bool, now_s: f64) {
        if let Some(t) = self.timers.get_mut(&id)
            && t.enabled != enabled
        {
            t.enabled = enabled;
            if enabled {
                t.next_deadline_s = now_s + t.interval_s;
            }
        }
    }

    pub fn next_timer_deadline_s(&self) -> Option<f64> {
        self.timers
            .values()
            .filter(|t| t.enabled)
            .map(|t| t.next_deadline_s)
            .min_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal))
    }

    pub fn fire_due_timers(&mut self, now_s: f64) -> Vec<u64> {
        let mut fired = Vec::new();
        for timer in self.timers.values_mut() {
            if timer.enabled && now_s >= timer.next_deadline_s {
                fired.push(timer.id);
                while timer.next_deadline_s <= now_s {
                    timer.next_deadline_s += timer.interval_s;
                }
            }
        }
        fired
    }

    pub fn step(&mut self, dt_s: f64, now_s: f64) -> MotionStepResult {
        let clamped_dt = if dt_s > 0.0 {
            dt_s.clamp(0.001, 0.05)
        } else {
            0.0
        };

        if clamped_dt > 0.0 {
            self.w.step(clamped_dt);
            self.h.step(clamped_dt);
            self.r.step(clamped_dt);
            self.ear.step(clamped_dt);
            self.scale.step(clamped_dt);
            self.drag_lean.step(clamped_dt);
            self.jelly_lean.step(clamped_dt);
            self.jelly_squash.step(clamped_dt);
        }

        let mut finished_keys = Vec::new();
        for (&key, tween) in &mut self.tweens {
            let elapsed = now_s - tween.start_s - tween.delay_s;
            if elapsed < 0.0 {
                continue;
            }
            let t = if tween.duration_s <= 0.0 {
                1.0
            } else {
                (elapsed / tween.duration_s).min(1.0)
            };
            if t < 1.0 {
                let v = tween.from + (tween.to - tween.from) * tween.ease.eval(t);
                (tween.apply)(v);
            } else {
                finished_keys.push(key);
            }
        }
        for key in finished_keys {
            if let Some(mut tween) = self.tweens.remove(&key) {
                (tween.apply)(tween.to);
                if let Some(done) = tween.done.take() {
                    done();
                }
            }
        }

        let still_running = self.needs_animation_frames();
        let settled_this_frame = self.was_running && !still_running;
        self.was_running = still_running;

        MotionStepResult {
            still_running,
            settled_this_frame,
            w: self.w.value,
            h: self.h.value,
            r: self.r.value,
            ear: self.ear.value,
            scale: self.scale.value,
            drag_lean: self.drag_lean.value,
            jelly_lean: self.jelly_lean.value,
            jelly_squash: self.jelly_squash.value,
        }
    }

    /// Even-pixel width snap matching `Holm.App/NotchWindow.cs:629`:
    /// `Math.Ceiling(w * RenderScaling / 2 - 1e-9) * 2 / RenderScaling`.
    #[inline]
    pub fn snap_even_width(w: f64, dpr: f64) -> f64 {
        let dpr = dpr.max(0.5);
        ((w * dpr / 2.0 - 1e-9).ceil() * 2.0) / dpr
    }

    /// Overshoot-safe native window height reservation matching `NotchWindow.cs`.
    #[inline]
    pub fn needed_window_height(h: f64, scale: f64) -> i32 {
        (h.max(1.0) * scale.max(0.1) * 1.15).ceil() as i32 + 2
    }
}

/// The timer that wakes the windows while a tooltip waits for the pointer to rest.
pub const TOOLTIP_TIMER: u64 = u64::MAX;
/// How long the pointer rests on a node before its tooltip shows.
const TOOLTIP_DELAY: std::time::Duration = std::time::Duration::from_millis(400);

pub struct SurfaceState {
    pub role: SurfaceRole,
    pub window: NativeWindow,
    pub width: u32,
    pub height: u32,
    pub scale: f64,
    pub scene: Scene,
    pub renderer: ActiveRenderer,
    pub last_display_list: DisplayList,
}

pub struct UiEngine {
    pub backend: RenderBackend,
    pub surfaces: FxHashMap<SurfaceRole, SurfaceState>,
    pub text_engine: TextEngine,
    pub textures: TextureStore,
    pub motion: MotionScheduler,
    pub platform: Arc<dyn NotchWindowPlatform>,
    pub dispatcher: Arc<dyn UiDispatcher>,
    pub screen_platform: Option<Arc<dyn ScreenPlatform>>,
    timing_lease: Option<Box<dyn AnimationTimingLease>>,
    pub animation_frame_active: bool,
}

impl UiEngine {
    pub fn new(
        backend: RenderBackend,
        platform: Arc<dyn NotchWindowPlatform>,
        dispatcher: Arc<dyn UiDispatcher>,
    ) -> Self {
        Self {
            backend,
            surfaces: FxHashMap::default(),
            text_engine: TextEngine::new(true),
            textures: TextureStore::new(),
            motion: MotionScheduler::new(),
            platform,
            dispatcher,
            screen_platform: None,
            timing_lease: None,
            animation_frame_active: false,
        }
    }

    pub fn new_headless(backend: RenderBackend) -> Self {
        Self::new(
            backend,
            Arc::new(NoNotchWindowPlatform),
            Arc::new(QueueUiDispatcher::new()),
        )
    }

    pub fn with_screen_platform(mut self, screen: Arc<dyn ScreenPlatform>) -> Self {
        self.screen_platform = Some(screen);
        self
    }

    pub fn attach_surface(
        &mut self,
        role: SurfaceRole,
        window: NativeWindow,
        width: u32,
        height: u32,
        scale: f64,
    ) -> Result<(), RenderError> {
        if matches!(role, SurfaceRole::OverlayNotch | SurfaceRole::StreamBadge) {
            self.platform.make_overlay(window);
        }
        if role == SurfaceRole::StreamBadge
            && let Some(ref screen) = self.screen_platform
        {
            let _ = screen.hide_from_capture(window, true);
        }
        let renderer = ActiveRenderer::new_for_window(self.backend, window, width, height, scale)?;
        // Real windows only: headless (self-test) surfaces keep the 1x glyphs they compare with.
        if window != NativeWindow::Headless {
            crate::fonts::GlyphAtlas::set_raster_scale(scale);
        }
        self.surfaces.insert(
            role,
            SurfaceState {
                role,
                window,
                width: width.max(1),
                height: height.max(1),
                scale: scale.max(0.5),
                scene: Scene::new(),
                renderer,
                last_display_list: DisplayList::new(),
            },
        );
        Ok(())
    }

    pub fn attach_headless_surface(
        &mut self,
        role: SurfaceRole,
        width: u32,
        height: u32,
        scale: f64,
    ) {
        let renderer = ActiveRenderer::new_headless(width, height, scale);
        self.surfaces.insert(
            role,
            SurfaceState {
                role,
                window: NativeWindow::Headless,
                width: width.max(1),
                height: height.max(1),
                scale: scale.max(0.5),
                scene: Scene::new(),
                renderer,
                last_display_list: DisplayList::new(),
            },
        );
    }

    pub fn detach_surface(&mut self, role: SurfaceRole) {
        self.surfaces.remove(&role);
    }

    pub fn resize_surface(
        &mut self,
        role: SurfaceRole,
        width: u32,
        height: u32,
        scale: f64,
    ) -> Result<(), RenderError> {
        if let Some(surf) = self.surfaces.get_mut(&role) {
            surf.width = width.max(1);
            surf.height = height.max(1);
            surf.scale = scale.max(0.5);
            if surf.window != NativeWindow::Headless {
                crate::fonts::GlyphAtlas::set_raster_scale(scale);
            }
            surf.renderer.resize(width, height, scale)?;
        }
        Ok(())
    }

    pub fn set_hit_regions(&self, role: SurfaceRole, rects: &[HitRect]) {
        if let Some(surf) = self.surfaces.get(&role) {
            self.platform.set_hit_regions(surf.window, rects);
        }
    }

    pub fn set_keyboard(&self, role: SurfaceRole, take: bool) {
        if let Some(surf) = self.surfaces.get(&role) {
            self.platform.set_keyboard(surf.window, take);
        }
    }

    pub fn set_rounded_window_region(&self, role: SurfaceRole, radius: i32) {
        if let Some(surf) = self.surfaces.get(&role) {
            self.platform.set_rounded_window_region(surf.window, radius);
        }
    }

    pub fn keep_on_top(&self, role: SurfaceRole) {
        if let Some(surf) = self.surfaces.get(&role) {
            self.platform.keep_on_top(surf.window);
        }
    }

    /// Drops what can be rebuilt (glyphs, measured sizes, render caches), then lets the
    /// platform return freed memory.
    pub fn trim_memory(&mut self) {
        self.text_engine.trim();
        for surf in self.surfaces.values_mut() {
            surf.last_display_list = DisplayList::new();
            surf.renderer.trim();
        }
        self.platform.trim_memory();
    }

    pub fn has_timing_lease(&self) -> bool {
        self.timing_lease.is_some()
    }

    /// Ensures animation frame scheduling + timing lease match `MotionScheduler`.
    /// When settled (`!needs_animation_frames()`), drops `AnimationTimingLease` and stops
    /// frame requests so idle CPU stays at `0%`.
    pub fn sync_animation_lease(&mut self) {
        let needed = self.motion.needs_animation_frames()
            || self.surfaces.values().any(|s| s.scene.needs_frames());
        if needed {
            if !self.animation_frame_active {
                self.animation_frame_active = true;
                self.timing_lease = self.platform.begin_animation_timing();
            }
        } else {
            self.animation_frame_active = false;
            self.timing_lease = None;
        }
    }

    pub fn step_motion(&mut self, dt_s: f64, now_s: f64) -> MotionStepResult {
        self.sync_animation_lease();
        let result = self.motion.step(dt_s, now_s);
        self.sync_animation_lease();
        result
    }

    pub fn render_surface(&mut self, role: SurfaceRole) -> Result<(), RenderError> {
        let Some(surf) = self.surfaces.get_mut(&role) else {
            return Ok(());
        };
        surf.scene
            .layout(surf.width as f32, surf.height as f32, &mut self.text_engine);
        // Painted into last frame's list, so its buffer is reused.
        let mut list = std::mem::take(&mut surf.last_display_list);
        list.clear();
        surf.scene.paint_into(&mut self.text_engine, &mut list);
        self.text_engine.ensure_glyphs(&list);
        surf.renderer.set_reuse_frames(self.animation_frame_active);
        let rendered = surf
            .renderer
            .render(&list, &self.text_engine.atlas, &self.textures);
        surf.last_display_list = list;
        if !self.animation_frame_active {
            surf.renderer.release_scratch();
        }
        rendered
    }

    pub fn render_offscreen_png(
        &mut self,
        scene: &mut Scene,
        width: u32,
        height: u32,
        scale: f64,
    ) -> Result<Vec<u8>, RenderError> {
        scene.layout(width as f32, height as f32, &mut self.text_engine);
        let list = scene.paint(&mut self.text_engine);
        self.text_engine.ensure_glyphs(&list);
        CpuRenderer::render_offscreen_png(
            &list,
            &self.text_engine.atlas,
            &self.textures,
            width,
            height,
            scale,
        )
    }

    #[inline]
    pub fn scene(&self, role: SurfaceRole) -> Option<&Scene> {
        self.surfaces.get(&role).map(|s| &s.scene)
    }

    #[inline]
    pub fn scene_mut(&mut self, role: SurfaceRole) -> Option<&mut Scene> {
        self.surfaces.get_mut(&role).map(|s| &mut s.scene)
    }

    /// Shows the tooltips whose wait is over. Call once per frame: while one waits for the pointer
    /// to rest, a timer brings the next frame.
    pub fn step_tooltips(&mut self, now_s: f64) {
        let mut waiting = false;
        for surf in self.surfaces.values_mut() {
            surf.scene.show_due_tooltip(TOOLTIP_DELAY);
            waiting |= surf.scene.tooltip_waiting();
        }
        if self.motion.timers.get(&TOOLTIP_TIMER).is_some_and(|t| t.enabled) != waiting {
            self.motion.set_timer(TOOLTIP_TIMER, 0.1, waiting, now_s);
        }
    }

    /// The pointer left the window: its tooltip goes.
    pub fn hide_tooltip(&mut self, role: SurfaceRole) {
        if let Some(surf) = self.surfaces.get_mut(&role) {
            surf.scene.hide_tooltip();
        }
    }

    pub fn dispatch_pointer_move(&mut self, role: SurfaceRole, x: f32, y: f32) -> Option<NodeId> {
        self.surfaces
            .get_mut(&role)?
            .scene
            .dispatch_pointer_move(x, y)
    }

    pub fn dispatch_pointer_down(
        &mut self,
        role: SurfaceRole,
        x: f32,
        y: f32,
        button: PointerButton,
    ) -> Option<NodeId> {
        self.surfaces
            .get_mut(&role)?
            .scene
            .dispatch_pointer_down(x, y, button)
    }

    /// As `dispatch_pointer_down`, with the host's click count and whether Shift is held.
    pub fn dispatch_pointer_down_ex(
        &mut self,
        role: SurfaceRole,
        x: f32,
        y: f32,
        button: PointerButton,
        click_count: u8,
        shift: bool,
    ) -> Option<NodeId> {
        self.surfaces
            .get_mut(&role)?
            .scene
            .dispatch_pointer_down_ex(x, y, button, click_count, shift)
    }

    pub fn dispatch_pointer_up(
        &mut self,
        role: SurfaceRole,
        x: f32,
        y: f32,
        button: PointerButton,
    ) -> Option<NodeId> {
        self.surfaces
            .get_mut(&role)?
            .scene
            .dispatch_pointer_up(x, y, button)
    }

    pub fn dispatch_wheel(
        &mut self,
        role: SurfaceRole,
        x: f32,
        y: f32,
        dx: f32,
        dy: f32,
    ) -> bool {
        self.surfaces
            .get_mut(&role)
            .is_some_and(|s| s.scene.dispatch_wheel(x, y, dx, dy))
    }

    pub fn dispatch_key_down(
        &mut self,
        role: SurfaceRole,
        key: KeyCode,
        modifiers: Modifiers,
        clipboard: &mut dyn ClipboardBridge,
    ) -> KeyDispatchResult {
        self.surfaces
            .get_mut(&role)
            .map(|s| s.scene.dispatch_key_down(key, modifiers, clipboard))
            .unwrap_or_default()
    }

    pub fn dispatch_text_input(&mut self, role: SurfaceRole, text: &str) -> bool {
        self.surfaces
            .get_mut(&role)
            .is_some_and(|s| s.scene.dispatch_text_input(text))
    }

    pub fn resolve_cursor(&self, role: SurfaceRole, x: f32, y: f32) -> CursorKind {
        self.surfaces
            .get(&role)
            .map(|s| s.scene.resolve_cursor(x, y))
            .unwrap_or_default()
    }

    pub fn set_focus(&mut self, role: SurfaceRole, node: Option<NodeId>) -> bool {
        self.surfaces
            .get_mut(&role)
            .is_some_and(|s| s.scene.set_focus(node))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::{NoClipboardBridge, NodeKind, ScrollData, TextInputState};
    use taffy::prelude::*;

    #[test]
    fn ui_engine_scene_and_input_forwarding_wrappers() {
        let mut engine = UiEngine::new_headless(RenderBackend::ForceCpu);

        // Missing surface returns None/false/default cleanly.
        assert!(engine.scene(SurfaceRole::OverlayNotch).is_none());
        assert!(engine.scene_mut(SurfaceRole::OverlayNotch).is_none());
        assert_eq!(
            engine.resolve_cursor(SurfaceRole::OverlayNotch, 10.0, 10.0),
            CursorKind::Default
        );
        assert!(!engine.dispatch_wheel(SurfaceRole::OverlayNotch, 10.0, 10.0, 0.0, 12.0));
        assert!(!engine.dispatch_text_input(SurfaceRole::OverlayNotch, "abc"));
        assert!(!engine.set_focus(SurfaceRole::OverlayNotch, None));
        let mut clip = NoClipboardBridge;
        assert_eq!(
            engine.dispatch_key_down(
                SurfaceRole::OverlayNotch,
                KeyCode::Enter,
                Modifiers::empty(),
                &mut clip
            ),
            KeyDispatchResult::default()
        );

        engine.attach_headless_surface(SurfaceRole::HubWindow, 300, 200, 1.0);
        let (scroll_id, input_id, btn_id) = {
            let scene = engine.scene_mut(SurfaceRole::HubWindow).expect("attached");
            scene.set_style(
                scene.root,
                Style {
                    size: Size {
                        width: length(300.0),
                        height: length(200.0),
                    },
                    flex_direction: FlexDirection::Column,
                    ..Default::default()
                },
            );
            let scroll = scene.add_node(
                scene.root,
                Style {
                    size: Size {
                        width: length(300.0),
                        height: length(100.0),
                    },
                    ..Default::default()
                },
                NodeKind::ScrollView(ScrollData {
                    offset_x: 0.0,
                    offset_y: 0.0,
                    content_width: 300.0,
                    content_height: 300.0,
                }),
            );
            let input = scene.add_node(
                scene.root,
                Style {
                    size: Size {
                        width: length(200.0),
                        height: length(40.0),
                    },
                    ..Default::default()
                },
                NodeKind::TextInput(TextInputState::default()),
            );
            let btn = scene.add_node(
                scene.root,
                Style {
                    size: Size {
                        width: length(100.0),
                        height: length(40.0),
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
            scene.nodes.get_mut(btn).unwrap().cursor = CursorKind::Pointer;
            (scroll, input, btn)
        };
        engine.render_surface(SurfaceRole::HubWindow).unwrap();

        assert_eq!(
            engine.resolve_cursor(SurfaceRole::HubWindow, 20.0, 150.0),
            CursorKind::Pointer
        );
        assert_eq!(
            engine.resolve_cursor(SurfaceRole::HubWindow, 20.0, 110.0),
            CursorKind::Text
        );
        assert_eq!(
            engine.dispatch_pointer_move(SurfaceRole::HubWindow, 20.0, 150.0),
            Some(btn_id)
        );
        assert_eq!(
            engine.dispatch_pointer_down(
                SurfaceRole::HubWindow,
                20.0,
                150.0,
                PointerButton::Left
            ),
            Some(btn_id)
        );
        assert_eq!(
            engine.dispatch_pointer_up(SurfaceRole::HubWindow, 20.0, 150.0, PointerButton::Left),
            Some(btn_id)
        );
        assert!(engine.dispatch_wheel(SurfaceRole::HubWindow, 20.0, 20.0, 0.0, 24.0));
        if let Some(NodeKind::ScrollView(sv)) = engine
            .scene(SurfaceRole::HubWindow)
            .and_then(|s| s.nodes.get(scroll_id))
            .map(|n| &n.kind)
        {
            assert!(sv.offset_y > 0.0);
        } else {
            panic!("expected ScrollView");
        }

        assert!(engine.set_focus(SurfaceRole::HubWindow, Some(input_id)));
        assert!(engine.dispatch_text_input(SurfaceRole::HubWindow, "holm"));
        let res = engine.dispatch_key_down(
            SurfaceRole::HubWindow,
            KeyCode::Backspace,
            Modifiers::empty(),
            &mut clip,
        );
        assert!(res.handled);
        assert!(res.text_changed);
        if let Some(NodeKind::TextInput(ti)) = engine
            .scene(SurfaceRole::HubWindow)
            .and_then(|s| s.nodes.get(input_id))
            .map(|n| &n.kind)
        {
            assert_eq!(ti.text, "hol");
        } else {
            panic!("expected TextInput");
        }
    }
}

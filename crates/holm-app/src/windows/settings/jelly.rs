//! Secret `"jelly"` Easter egg spring wobble (`Holm.App/SettingsWindow.Jelly.cs`).

use holm_core::settings::AppSettings;
use holm_core::spring::{SpringConfig, SpringValue};
use holm_ui::{MotionScheduler, NodeId, NodeTransform, Scene};

#[derive(Debug, Clone, Default)]
pub struct JellyController {
    last_window_pos: Option<(i32, i32)>,
}

impl JellyController {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn init_springs(motion: &mut MotionScheduler) {
        motion.jelly_lean = SpringValue::with_tolerances(0.0, 0.01, 0.05);
        motion.jelly_squash = SpringValue::with_tolerances(0.0, 0.01, 0.05);
    }

    pub fn snap_zero(motion: &mut MotionScheduler, scene: &mut Scene, surface_node: NodeId) {
        Self::init_springs(motion);
        if scene
            .nodes
            .get(surface_node)
            .is_some_and(|n| !n.transform.is_identity())
        {
            scene.set_transform(surface_node, NodeTransform::default());
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn wobble(
        &mut self,
        motion: &mut MotionScheduler,
        settings: &AppSettings,
        dialog_open: bool,
        visible: bool,
        lean: f64,
        squash: f64,
    ) {
        if !settings.jelly
            || !settings.animations
            || dialog_open
            || !visible
            || (lean == 0.0 && squash == 0.0)
        {
            return;
        }
        if motion.jelly_squash.target.abs() > 1e-6 {
            Self::init_springs(motion);
        }
        let cfg = SpringConfig::new(settings.bounce_level, true);
        let lean_vel = (motion.jelly_lean.velocity + lean * 25.0).clamp(-35.0, 35.0);
        let squash_vel = (motion.jelly_squash.velocity + squash * 24.0).clamp(-34.0, 34.0);
        motion.jelly_lean.kick_with(
            lean_vel - motion.jelly_lean.velocity,
            Some(0.34),
            Some(0.65),
            cfg,
        );
        motion.jelly_squash.kick_with(
            squash_vel - motion.jelly_squash.velocity,
            Some(0.29),
            Some(0.65),
            cfg,
        );
    }

    pub fn on_pointer_release(
        &mut self,
        motion: &mut MotionScheduler,
        settings: &AppSettings,
        dialog_open: bool,
        visible: bool,
        x: f64,
        client_width: f64,
    ) {
        let lean = (x / client_width.max(1.0) - 0.5).clamp(-0.5, 0.5);
        self.wobble(motion, settings, dialog_open, visible, lean, 1.0);
    }

    #[allow(clippy::too_many_arguments)]
    pub fn on_window_moved(
        &mut self,
        motion: &mut MotionScheduler,
        settings: &AppSettings,
        dialog_open: bool,
        visible: bool,
        active: bool,
        new_x: i32,
        new_y: i32,
        scale: f64,
    ) {
        let prev = self.last_window_pos.replace((new_x, new_y));
        if !active {
            return;
        }
        let Some((px, py)) = prev else {
            return;
        };
        let s = scale.max(0.5);
        let dx = (new_x - px) as f64 / s;
        let dy = (new_y - py) as f64 / s;
        let lean = (-dx / 8.0).clamp(-1.0, 1.0);
        let squash = ((dy + dx.abs() * 0.25) / 10.0).clamp(-1.0, 1.0);
        self.wobble(motion, settings, dialog_open, visible, lean, squash);
    }

    pub fn on_navigate(
        &mut self,
        motion: &mut MotionScheduler,
        settings: &AppSettings,
        dialog_open: bool,
        visible: bool,
    ) {
        self.wobble(motion, settings, dialog_open, visible, 0.0, 0.60);
    }

    pub fn on_apply(
        &mut self,
        motion: &mut MotionScheduler,
        settings: &AppSettings,
        dialog_open: bool,
        visible: bool,
    ) {
        self.wobble(motion, settings, dialog_open, visible, 0.0, 0.80);
    }

    pub fn compute_transform(
        lean_val: f64,
        squash_val: f64,
        surface_w: f64,
        surface_h: f64,
    ) -> NodeTransform {
        let squash = squash_val.tanh() * 0.15;
        let angle = lean_val.tanh() * 9.0;
        let skew_width =
            (angle * std::f64::consts::PI / 180.0).tan().abs() * surface_h.max(1.0);
        let w = surface_w.max(1.0);
        let scale_x = (1.0 + squash.min(0.0)) * w / (w + skew_width);
        let scale_y = 1.0 - squash.max(0.0);
        NodeTransform {
            scale: [scale_x as f32, scale_y as f32],
            translate: [0.0, 0.0],
            skew_x_deg: angle as f32,
            rotation_deg: 0.0,
            origin: [0.5, 0.5],
            opacity: 1.0,
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn sync_to_scene(
        &mut self,
        motion: &mut MotionScheduler,
        scene: &mut Scene,
        surface_node: NodeId,
        settings: &AppSettings,
        dialog_open: bool,
        visible: bool,
        fallback_w: f64,
        fallback_h: f64,
    ) {
        if !settings.jelly || !settings.animations || dialog_open || !visible {
            Self::snap_zero(motion, scene, surface_node);
            return;
        }
        if motion.jelly_squash.target.abs() > 1e-6 {
            Self::init_springs(motion);
        }
        let (sw, sh) = scene
            .nodes
            .get(surface_node)
            .filter(|n| n.layout.width > 1.0 && n.layout.height > 1.0)
            .map(|n| (f64::from(n.layout.width), f64::from(n.layout.height)))
            .unwrap_or((fallback_w, fallback_h));
        let tr = Self::compute_transform(
            motion.jelly_lean.value,
            motion.jelly_squash.value,
            sw,
            sh,
        );
        if scene
            .nodes
            .get(surface_node)
            .is_some_and(|n| n.transform != tr)
        {
            scene.set_transform(surface_node, tr);
        }
    }
}

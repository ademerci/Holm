//! `VerityFace`, `VerityLane`, `free_stretches_in_scene`, `VerityRoom` (`+24px`),
//! and pet/drag/throw/feed interactions (`Holm.App/NotchWindow.Verity.cs`).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use holm_core::settings::AppSettings;
use holm_core::tools::verity::Verity;
use holm_ui::{
    DirtyFlags, Look, MotionScheduler, NodeId, NodeKind, PointerButton, Scene, VerityCue,
    VerityFace, VerityLane,
};
use jiff::Timestamp;
use taffy::prelude::*;

use crate::state::{NotchState, VERITY_CLOSED_ROOM, timers};

/// Controls Verity across closed (`VerityFace` in Idle/Compact) and open (`VerityLane`) views.
pub struct VerityController {
    pub lane: VerityLane,
    pub idle_face: VerityFace,
    pub compact_face: VerityFace,
    pub lane_node: NodeId,
    pub idle_face_node: NodeId,
    pub compact_face_node: NodeId,
    pub tool_row_node: NodeId,
    pub media_head_node: NodeId,
    pub media_seat_node: NodeId,
    pub petted_at: Option<Timestamp>,
    pub fed_at: Option<Timestamp>,
    pub petted_flag: Arc<AtomicBool>,
    pub ate_flag: Arc<AtomicBool>,
    pub last_step_s: f64,
    pub hovered_lane_height: Arc<Mutex<f64>>,
    pub lane_in_media: bool,
    /// Her switch as last seen: turning it on unlocks her achievement (`SwitchVerity`).
    pub was_on: bool,
    /// The volume she last heard (`_verityHeardVolume`).
    heard_volume: f32,
}

/// Her own right-click menu (`Verity.cs`): "Feed Verity", "Pet Verity".
pub fn verity_menu() -> Vec<crate::host::MenuItemSpec> {
    [("verity_feed", "Feed Verity"), ("verity_pet", "Pet Verity")]
        .into_iter()
        .map(|(id, label)| crate::host::MenuItemSpec::Action {
            id: id.into(),
            label: label.into(),
            enabled: true,
            checked: None,
        })
        .collect()
}

impl super::NotchWindow {
    /// Something happened (a new message, an achievement): she reacts if she is home.
    pub fn verity_react(&self, settings: &AppSettings, cue: VerityCue, now_s: f64) {
        if settings.show_verity {
            self.verity.react_with(cue, settings.animations, now_s);
        }
    }

    /// The volume changed: loud (90 % or more, from below) makes her start.
    pub fn verity_hears_volume(&mut self, settings: &AppSettings, level: f32, muted: bool, now_s: f64) {
        if settings.show_verity {
            self.verity.hears_volume(level, muted, settings.animations, now_s);
        }
    }
}

impl VerityController {
    #[allow(clippy::too_many_arguments)]
    pub fn build(
        scene: &mut Scene,
        look: &Look,
        settings: &AppSettings,
        idle_right_stack: NodeId,
        compact_right_stack: NodeId,
        tool_row_node: NodeId,
        media_head_node: NodeId,
        now_s: f64,
    ) -> Self {
        let idle_face = VerityFace::new(look.ink);
        let compact_face = VerityFace::new(look.ink);
        let lane = VerityLane::new(look.ink, 0x5645_5249_5459);

        let petted_flag = Arc::new(AtomicBool::new(false));
        let ate_flag = Arc::new(AtomicBool::new(false));
        let pf = Arc::clone(&petted_flag);
        lane.set_on_petted(Some(Arc::new(move || {
            pf.store(true, Ordering::Release);
        })));
        let af = Arc::clone(&ate_flag);
        lane.set_on_ate(Some(Arc::new(move || {
            af.store(true, Ordering::Release);
        })));

        let idle_face_node = scene.add_node(
            idle_right_stack,
            Style {
                size: Size {
                    width: length(16.0),
                    height: length(16.0),
                },
                margin: taffy::Rect {
                    left: length(8.0),
                    top: length(0.0),
                    right: length(0.0),
                    bottom: length(0.0),
                },
                flex_shrink: 0.0,
                display: Display::None,
                ..Default::default()
            },
            NodeKind::Custom(Box::new(idle_face.clone())),
        );

        let compact_face_node = scene.add_node(
            compact_right_stack,
            Style {
                size: Size {
                    width: length(16.0),
                    height: length(16.0),
                },
                margin: taffy::Rect {
                    left: length(0.0),
                    top: length(0.0),
                    right: length(8.0),
                    bottom: length(0.0),
                },
                flex_shrink: 0.0,
                display: Display::None,
                ..Default::default()
            },
            NodeKind::Custom(Box::new(compact_face.clone())),
        );
        // Ensure compact_face sits first in compact_right_stack (index 0)
        let mut reorder: Option<(taffy::NodeId, Vec<NodeId>)> = None;
        if let Some(parent) = scene.nodes.get_mut(compact_right_stack)
            && parent.children.len() > 1
        {
            parent.children.retain(|&c| c != compact_face_node);
            parent.children.insert(0, compact_face_node);
            reorder = Some((parent.taffy_node, parent.children.clone()));
        }
        if let Some((p_taffy, child_ids)) = reorder {
            let ordered: Vec<taffy::NodeId> = child_ids
                .iter()
                .filter_map(|&cid| scene.nodes.get(cid).map(|n| n.taffy_node))
                .collect();
            let _ = scene.taffy.set_children(p_taffy, &ordered);
        }

        // VeritySeat inside media_head column 2 (44px wide)
        let media_seat_node = scene.add_node(
            media_head_node,
            Style {
                size: Size {
                    width: length(44.0),
                    height: length((VerityLane::SIZE + VerityLane::FLOOR) as f32),
                },
                align_self: Some(AlignSelf::CENTER),
                justify_content: JustifyContent::CENTER,
                align_items: AlignItems::FLEX_END,
                flex_shrink: 0.0,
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

        // VerityLane initially lives inside tool_row_top spanning full width
        let lane_node = scene.add_node(
            tool_row_node,
            Style {
                position: Position::Absolute,
                inset: taffy::Rect {
                    left: length(0.0),
                    right: length(0.0),
                    top: auto(),
                    bottom: length(0.0),
                },
                size: Size {
                    width: percent(1.0),
                    height: length((VerityLane::SIZE + VerityLane::FLOOR) as f32),
                },
                display: Display::None,
                ..Default::default()
            },
            NodeKind::Custom(Box::new(lane.clone())),
        );
        move_child_to_front(scene, tool_row_node, lane_node);

        let hovered_lane_height = Arc::new(Mutex::new(VerityLane::SIZE + VerityLane::FLOOR));
        {
            let lane_down = lane.clone();
            let lane_move = lane.clone();
            let lane_up = lane.clone();
            let lane_h = Arc::clone(&hovered_lane_height);
            // The pointer handlers run between frames: they read the clock themselves, in the
            // host's time base, so a throw has a real speed (a fixed time made every throw a drop).
            let clock_start = std::time::Instant::now();
            let clock = Arc::new(move || now_s + clock_start.elapsed().as_secs_f64());
            let nr_down = Arc::clone(&clock);
            let nr_move = Arc::clone(&clock);
            let nr_up = Arc::clone(&clock);
            if let Some(n) = scene.nodes.get_mut(lane_node) {
                n.cursor = holm_ui::CursorKind::Grab;
                n.handlers.on_pointer_down = Some(Arc::new(move |_, ev| {
                    let t = nr_down();
                    if ev.button == Some(PointerButton::Left) {
                        let lx = (ev.x - ev.target_rect.x) as f64;
                        let ly = (ev.y - ev.target_rect.y) as f64;
                        lane_down.pointer_down(lx, ly, t);
                        ev.capture = Some(true);
                        ev.handled = true;
                    } else if ev.button == Some(PointerButton::Right) {
                        let w = ev.target_rect.width.max(48.0) as f64;
                        lane_down.feed(w);
                        ev.handled = true;
                    }
                }));
                n.handlers.on_pointer_move = Some(Arc::new(move |_, ev| {
                    let t = nr_move();
                    let lx = (ev.x - ev.target_rect.x) as f64;
                    let ly = (ev.y - ev.target_rect.y) as f64;
                    let h = *lane_h.lock().unwrap_or_else(|e| e.into_inner());
                    lane_move.pointer_move(lx, ly, h, t);
                }));
                n.handlers.on_pointer_up = Some(Arc::new(move |_, ev| {
                    if ev.button == Some(PointerButton::Left) {
                        let t = nr_up();
                        lane_up.pointer_up(t);
                        ev.capture = Some(false);
                        ev.handled = true;
                    }
                }));
            }
        }

        let fed_at = settings
            .verity_fed_at
            .as_deref()
            .and_then(|s| s.parse::<Timestamp>().ok());

        Self {
            lane,
            idle_face,
            compact_face,
            lane_node,
            idle_face_node,
            compact_face_node,
            tool_row_node,
            media_head_node,
            media_seat_node,
            petted_at: None,
            fed_at,
            petted_flag,
            ate_flag,
            last_step_s: now_s,
            hovered_lane_height,
            lane_in_media: false,
            was_on: settings.show_verity,
            heard_volume: 0.0,
        }
    }

    pub fn verity_room(state: NotchState, mini: bool, settings: &AppSettings) -> f64 {
        let closed_on = settings.show_verity && settings.verity_in_closed_notch;
        if closed_on && !mini && matches!(state, NotchState::Idle | NotchState::Media) {
            VERITY_CLOSED_ROOM
        } else {
            0.0
        }
    }

    pub fn place_verity_lane(&mut self, scene: &mut Scene, media_visible: bool) {
        if self.lane_in_media == media_visible {
            scene.set_visible(self.media_seat_node, media_visible);
            return;
        }
        self.lane_in_media = media_visible;
        let target_parent = if media_visible {
            self.media_seat_node
        } else {
            self.tool_row_node
        };
        reparent_node(scene, self.lane_node, target_parent);
        scene.set_visible(self.media_seat_node, media_visible);
        if media_visible {
            scene.set_style(
                self.lane_node,
                Style {
                    size: Size {
                        width: length(44.0),
                        height: length((VerityLane::SIZE + VerityLane::FLOOR) as f32),
                    },
                    ..Default::default()
                },
            );
        } else {
            move_child_to_front(scene, self.tool_row_node, self.lane_node);
            scene.set_style(
                self.lane_node,
                Style {
                    position: Position::Absolute,
                    inset: taffy::Rect {
                        left: length(0.0),
                        right: length(0.0),
                        top: auto(),
                        bottom: length(0.0),
                    },
                    size: Size {
                        width: percent(1.0),
                        height: length((VerityLane::SIZE + VerityLane::FLOOR) as f32),
                    },
                    ..Default::default()
                },
            );
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn show(
        &mut self,
        scene: &mut Scene,
        settings: &AppSettings,
        state: NotchState,
        mini: bool,
        is_playing: bool,
        now_utc: Timestamp,
        now_s: f64,
    ) {
        let local_dt = now_utc.to_zoned(jiff::tz::TimeZone::system()).datetime();
        let pet_dt = self
            .petted_at
            .map(|t| t.to_zoned(jiff::tz::TimeZone::system()).datetime());
        let fed_dt = self
            .fed_at
            .map(|t| t.to_zoned(jiff::tz::TimeZone::system()).datetime());

        let mood = Verity::mood(local_dt, is_playing, pet_dt, fed_dt);
        let sleepy = Verity::sleepy(local_dt);
        let closed_on = settings.show_verity && settings.verity_in_closed_notch;

        let show_idle = closed_on && !mini && state == NotchState::Idle;
        let show_compact = closed_on && !mini && state == NotchState::Media;
        let show_open = settings.show_verity && state == NotchState::Expanded;

        scene.set_visible(self.idle_face_node, show_idle);
        self.idle_face.set_mood(mood, now_s);
        self.idle_face.set_sleepy(sleepy, now_s);
        self.idle_face.set_animate(settings.animations, now_s);
        self.idle_face.set_active(show_idle, now_s);

        scene.set_visible(self.compact_face_node, show_compact);
        self.compact_face.set_mood(mood, now_s);
        self.compact_face.set_sleepy(sleepy, now_s);
        self.compact_face.set_animate(settings.animations, now_s);
        self.compact_face.set_active(show_compact, now_s);

        scene.set_visible(self.lane_node, show_open);
        self.lane.set_mood(mood, now_s);
        self.lane.face.set_sleepy(sleepy, now_s);
        self.lane.set_animate(settings.animations, now_s);
        self.lane.set_active(show_open, now_s);
    }

    /// Dresses Verity for winter (`NotchWindow.Winter.cs`): Santa hat on every face, paw prints
    /// and the snowball toss on the open-notch lane.
    pub fn apply_winter(&self, santa_hat: bool, paw_prints: bool, snowball: bool) {
        for face in [&self.idle_face, &self.compact_face, &self.lane.face] {
            if face.wears_santa_hat() != santa_hat {
                face.set_wears_santa_hat(santa_hat);
            }
        }
        self.lane.dress_for_winter(paw_prints, snowball);
    }

    pub fn pet(&mut self, motion: &mut MotionScheduler, now_utc: Timestamp, now_s: f64) {
        self.petted_at = Some(now_utc);
        self.idle_face.pet(now_s);
        self.compact_face.pet(now_s);
        self.lane.face.pet(now_s);
        self.lane.toss_snowball();
        motion.set_timer(timers::TIMER_VERITY_CALM, 2.5, true, now_s);
    }

    pub fn feed(&self, scene: &Scene) {
        let w = scene
            .nodes
            .get(self.lane_node)
            .map(|n| n.window_rect.width as f64)
            .unwrap_or(480.0);
        self.lane.feed(w.max(48.0));
    }

    /// Something happened: whichever of her shows reacts and hops (`VerityReact`).
    pub fn react(&self, cue: VerityCue, now_s: f64) {
        self.react_with(cue, true, now_s);
    }

    pub fn react_with(&self, cue: VerityCue, animations: bool, now_s: f64) {
        for face in [&self.idle_face, &self.compact_face] {
            if !face.is_active() {
                continue;
            }
            face.express(cue, now_s);
            if animations {
                face.hop(now_s);
            }
        }
        if self.lane.is_timer_active() {
            self.lane.react(cue, now_s);
        }
    }

    /// The volume turned loud (90 % or more, from below): she starts (`VerityHearsVolume`).
    pub fn hears_volume(&mut self, level: f32, muted: bool, animations: bool, now_s: f64) {
        let loud = !muted && level >= 0.9;
        if loud && self.heard_volume < 0.9 {
            self.react_with(VerityCue::Surprised, animations, now_s);
        }
        self.heard_volume = if muted { 0.0 } else { level };
    }

    /// The point (window coordinates) is on her in the open notch: her own menu, not the notch's.
    pub fn face_hit(&self, scene: &Scene, x: f32, y: f32) -> bool {
        let Some(n) = scene.nodes.get(self.lane_node).filter(|n| n.visible) else {
            return false;
        };
        let r = n.window_rect;
        let (roam_x, _, _, _) = self.lane.position();
        let cx = r.x as f64 + roam_x;
        (x as f64 - cx).abs() <= VerityLane::SIZE * 0.6 && y >= r.y && y <= r.y + r.height
    }

    pub fn on_pointer_move_expanded(&self, scene: &Scene, window_x: f64) {
        if !self.lane.is_timer_active() {
            return;
        }
        if let Some(n) = scene.nodes.get(self.lane_node)
            && n.visible
        {
            let local_x = window_x - (n.window_rect.x as f64);
            self.lane.notice(Some(local_x));
        }
    }

    pub fn on_pointer_exit_expanded(&self) {
        self.lane.notice(None);
    }

    /// Steps Verity at 30fps (`VerityLane::FRAME_INTERVAL_S = 0.033`) and handles pet/ate callbacks.
    /// Returns `(needs_frames, save_settings)`.
    pub fn step(
        &mut self,
        scene: &mut Scene,
        motion: &mut MotionScheduler,
        settings: &mut AppSettings,
        now_utc: Timestamp,
        now_s: f64,
    ) -> (bool, bool) {
        let mut save_settings = false;
        if self.petted_flag.swap(false, Ordering::AcqRel) {
            self.pet(motion, now_utc, now_s);
        }
        if self.ate_flag.swap(false, Ordering::AcqRel) {
            self.fed_at = Some(now_utc);
            settings.verity_fed_at = Some(now_utc.to_string());
            self.lane.face.express(VerityCue::Cheer, now_s);
            save_settings = true;
        }

        let dt = now_s - self.last_step_s;
        if dt >= VerityLane::FRAME_INTERVAL_S || self.last_step_s == 0.0 {
            let step_dt = if self.last_step_s == 0.0 {
                VerityLane::FRAME_INTERVAL_S
            } else {
                dt.clamp(0.001, 0.1)
            };
            self.last_step_s = now_s;

            if self.lane.is_timer_active()
                && let Some(lane_rect) = scene.nodes.get(self.lane_node).map(|n| n.window_rect)
            {
                *self
                    .hovered_lane_height
                    .lock()
                    .unwrap_or_else(|e| e.into_inner()) = lane_rect.height as f64;
                let parent_id = scene.nodes.get(self.lane_node).and_then(|n| n.parent);
                let siblings: Vec<holm_ui::display_list::Rect> = parent_id
                    .and_then(|pid| scene.nodes.get(pid))
                    .map(|p| {
                        p.children
                            .iter()
                            .filter(|&&cid| cid != self.lane_node)
                            .filter_map(|&cid| scene.nodes.get(cid))
                            .filter(|n| n.visible)
                            .map(|n| n.window_rect)
                            .collect()
                    })
                    .unwrap_or_default();
                self.lane.tick(step_dt, now_s, lane_rect, &siblings);
                scene.mark_dirty(self.lane_node, DirtyFlags::PAINT);
            }

            if self.idle_face.is_active() && self.idle_face.step(now_s) {
                scene.mark_dirty(self.idle_face_node, DirtyFlags::PAINT);
            }
            if self.compact_face.is_active() && self.compact_face.step(now_s) {
                scene.mark_dirty(self.compact_face_node, DirtyFlags::PAINT);
            }
        }

        let needs_frames = self.lane.is_timer_active()
            || self.idle_face.needs_frames_at(now_s)
            || self.compact_face.needs_frames_at(now_s)
            || self.lane.face.needs_frames_at(now_s);

        (needs_frames, save_settings)
    }

    pub fn free_stretches(&self, scene: &Scene) -> Vec<(f64, f64)> {
        VerityLane::free_stretches_in_scene(scene, self.lane_node)
    }
}

fn move_child_to_front(scene: &mut Scene, parent: NodeId, child: NodeId) {
    let mut reorder: Option<(taffy::NodeId, Vec<NodeId>)> = None;
    if let Some(p) = scene.nodes.get_mut(parent)
        && p.children.len() > 1
        && p.children.first().copied() != Some(child)
        && p.children.contains(&child)
    {
        p.children.retain(|&c| c != child);
        p.children.insert(0, child);
        reorder = Some((p.taffy_node, p.children.clone()));
    }
    if let Some((p_taffy, child_ids)) = reorder {
        let ordered: Vec<taffy::NodeId> = child_ids
            .iter()
            .filter_map(|&cid| scene.nodes.get(cid).map(|n| n.taffy_node))
            .collect();
        let _ = scene.taffy.set_children(p_taffy, &ordered);
        scene.mark_dirty(parent, DirtyFlags::LAYOUT | DirtyFlags::PAINT);
    }
}

pub fn reparent_node(scene: &mut Scene, child: NodeId, new_parent: NodeId) {
    let Some(c_node) = scene.nodes.get(child) else {
        return;
    };
    if c_node.parent == Some(new_parent) {
        return;
    }
    let old_parent = c_node.parent;
    let c_taffy = c_node.taffy_node;
    if let Some(op) = old_parent {
        let rem_children: Vec<NodeId> = if let Some(op_node) = scene.nodes.get_mut(op) {
            op_node.children.retain(|&id| id != child);
            op_node.children.clone()
        } else {
            Vec::new()
        };
        if let Some(op_taffy) = scene.nodes.get(op).map(|n| n.taffy_node) {
            let remaining: Vec<taffy::NodeId> = rem_children
                .iter()
                .filter_map(|&id| scene.nodes.get(id).map(|n| n.taffy_node))
                .collect();
            let _ = scene.taffy.set_children(op_taffy, &remaining);
        }
        scene.mark_dirty(op, DirtyFlags::LAYOUT | DirtyFlags::PAINT);
    }
    if let Some(c_mut) = scene.nodes.get_mut(child) {
        c_mut.parent = Some(new_parent);
    }
    if let Some(np_node) = scene.nodes.get_mut(new_parent)
        && !np_node.children.contains(&child)
    {
        np_node.children.push(child);
        let np_taffy = np_node.taffy_node;
        let _ = scene.taffy.add_child(np_taffy, c_taffy);
    }
    scene.mark_dirty(new_parent, DirtyFlags::LAYOUT | DirtyFlags::PAINT);
}

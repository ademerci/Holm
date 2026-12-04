//! Scene builders & view switchers for all 15 `NotchState`s (`Holm.App/NotchWindow.Views.cs`,
//! `NotchWindow.Popups.cs`, `NotchWindow.Beam.cs`), building `Phone` (`132x132` QR) and
//! `Share` drag-drop targets, wiring `BigClockFlags`, and coordinating `NotchMotion::set_view`.

use std::sync::{Arc, Mutex};

use holm_ui::display_list::{Brush, Rect};
use holm_ui::text::{TextStyle, TextTrimming};
use holm_ui::{
    Color32, DirtyFlags, ImageNodeData, Look, NodeId, NodeKind, NotchButton, Scene,
    TextureFilter, TextureId, TextureStore, UiEngine,
};
use taffy::prelude::*;

use crate::qr::QrCode;
use crate::state::{NotchState, SharingHooks};
use crate::windows::notch::ai_wings::wire_notch_button;
use crate::windows::notch::home::{BigClockFlags, HomeController};
use crate::windows::notch::media_eq::MediaEqController;
use crate::windows::notch::motion::NotchMotion;
use crate::windows::notch::notify_center::NotifyCenterController;

/// Actions triggered from Phone / Share / BigClock view controls.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ViewAction {
    StopPhone,
    CopyPhoneLink,
    PhoneAnswer(bool),
    CancelShare,
    CloseBigClock,
    OpenSettingsBigClock,
    SaveSettings,
}

/// Retained `Phone` and `Share` overlay view subtrees on `island_content`.
#[derive(Debug, Clone, Copy)]
pub struct ExtraStateViews {
    pub phone_view: NodeId,
    pub phone_qr_image: NodeId,
    pub phone_title: NodeId,
    pub phone_subtitle: NodeId,
    pub phone_status: NodeId,
    pub phone_hint: NodeId,
    pub phone_buttons: NodeId,
    pub phone_ask_buttons: NodeId,
    pub phone_done_btn: NodeId,
    pub phone_copy_btn: NodeId,
    pub phone_accept_btn: NodeId,
    pub phone_decline_btn: NodeId,
    pub phone_hook_slot: NodeId,
    pub share_view: NodeId,
    pub share_title: NodeId,
    pub share_hint: NodeId,
    pub share_targets: NodeId,
    pub share_hook_slot: NodeId,
}

/// Manages `Phone` QR, `Share` drop target, `BigClockFlags`, and transitions across all 15 `NotchState`s.
pub struct ViewsController {
    pub extra: Option<ExtraStateViews>,
    pending_actions: Arc<Mutex<Vec<ViewAction>>>,
    qr_texture: Option<TextureId>,
    last_qr_payload: String,
    pub active_state: NotchState,
    pub big_clock_flags: Arc<Mutex<BigClockFlags>>,
}

impl Default for ViewsController {
    fn default() -> Self {
        Self::new()
    }
}

impl ViewsController {
    pub fn new() -> Self {
        Self {
            extra: None,
            pending_actions: Arc::new(Mutex::new(Vec::new())),
            qr_texture: None,
            last_qr_payload: String::new(),
            active_state: NotchState::Idle,
            big_clock_flags: Arc::new(Mutex::new(BigClockFlags::default())),
        }
    }

    pub fn take_actions(&self) -> Vec<ViewAction> {
        std::mem::take(
            &mut *self
                .pending_actions
                .lock()
                .unwrap_or_else(|p| p.into_inner()),
        )
    }

    /// Builds `phone_view` (`132x132` QR) and `share_view` inside `island_content`, and wires
    /// `HomeController::set_big_clock_callbacks` + `SharingHooks::build_phone_view/build_share_view`.
    pub fn build(
        &mut self,
        scene: &mut Scene,
        textures: &mut TextureStore,
        island_content: NodeId,
        look: &Look,
        home: &mut HomeController,
        sharing: &mut dyn SharingHooks,
    ) -> ExtraStateViews {
        let overlay_style = |pad_v: f32| Style {
            position: Position::Absolute,
            inset: taffy::Rect {
                left: length(0.0),
                right: length(0.0),
                top: length(0.0),
                bottom: length(0.0),
            },
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::CENTER,
            justify_content: JustifyContent::CENTER,
            padding: taffy::Rect {
                left: length(16.0),
                right: length(16.0),
                top: length(pad_v),
                bottom: length(pad_v),
            },
            gap: Size {
                width: length(0.0),
                height: length(8.0),
            },
            display: Display::None,
            ..Default::default()
        };
        let ts = |size: f32, weight: u16, color: Color32| TextStyle {
            font_family: look.font_key().to_string(),
            font_size: size,
            weight,
            color,
            trimming: TextTrimming::CharacterEllipsis,
            ..TextStyle::default()
        };

        // Phone QR receive view (420x160 horizontal grid matching `NotchWindow.Views.cs`)
        let phone_view = scene.add_node(
            island_content,
            Style {
                position: Position::Absolute,
                inset: taffy::Rect {
                    left: length(0.0),
                    right: length(0.0),
                    top: length(0.0),
                    bottom: length(0.0),
                },
                display: Display::Grid,
                grid_template_columns: vec![auto(), fr(1.0)],
                padding: taffy::Rect {
                    left: length(16.0),
                    right: length(16.0),
                    top: length(14.0),
                    bottom: length(14.0),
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
        scene.set_visible(phone_view, false);

        let qr_box = scene.add_node(
            phone_view,
            Style {
                size: Size {
                    width: length(132.0),
                    height: length(132.0),
                },
                align_self: Some(AlignSelf::CENTER),
                align_items: AlignItems::CENTER,
                justify_content: JustifyContent::CENTER,
                ..Default::default()
            },
            NodeKind::Container {
                bg: Some(Brush::Solid(Color32::WHITE)),
                border: None,
                radii: [10.0; 4],
                shadow: None,
            },
        );
        let phone_qr_image = scene.add_node(
            qr_box,
            Style {
                size: Size {
                    width: length(132.0),
                    height: length(132.0),
                },
                ..Default::default()
            },
            NodeKind::Image(ImageNodeData {
                texture: TextureId(0),
                intrinsic_size: [132.0, 132.0],
                uv: Rect::new(0.0, 0.0, 1.0, 1.0),
                tint: Color32::WHITE,
                filter: TextureFilter::Nearest,
                radii: [10.0; 4],
            }),
        );

        let phone_words = scene.add_node(
            phone_view,
            Style {
                display: Display::Grid,
                grid_template_rows: vec![auto(), auto(), fr(1.0), auto()],
                margin: taffy::Rect {
                    left: length(16.0),
                    top: length(0.0),
                    right: length(0.0),
                    bottom: length(0.0),
                },
                min_size: Size {
                    width: length(0.0),
                    height: length(0.0),
                },
                size: Size {
                    width: percent(1.0),
                    height: percent(1.0),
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

        let mut title_ts = ts(13.5, 600, look.ink);
        title_ts.max_lines = Some(1);
        let phone_title = scene.add_node(
            phone_words,
            Style {
                min_size: Size {
                    width: length(0.0),
                    height: length(0.0),
                },
                size: Size {
                    width: percent(1.0),
                    height: auto(),
                },
                ..Default::default()
            },
            NodeKind::Text(Box::new(holm_ui::TextNodeData::new(
                "Scan with your phone's camera",
                title_ts,
            ))),
        );

        let mut sub_ts = ts(11.5, 400, look.dim_notch);
        sub_ts.max_lines = Some(1);
        let phone_subtitle = scene.add_node(
            phone_words,
            Style {
                margin: taffy::Rect {
                    left: length(0.0),
                    top: length(4.0),
                    right: length(0.0),
                    bottom: length(0.0),
                },
                min_size: Size {
                    width: length(0.0),
                    height: length(0.0),
                },
                size: Size {
                    width: percent(1.0),
                    height: auto(),
                },
                ..Default::default()
            },
            NodeKind::Text(Box::new(holm_ui::TextNodeData::new("", sub_ts))),
        );
        scene.set_visible(phone_subtitle, false);

        let phone_status_wrap = scene.add_node(
            phone_words,
            Style {
                flex_direction: FlexDirection::Column,
                margin: taffy::Rect {
                    left: length(0.0),
                    top: length(4.0),
                    right: length(0.0),
                    bottom: length(0.0),
                },
                min_size: Size {
                    width: length(0.0),
                    height: length(0.0),
                },
                size: Size {
                    width: percent(1.0),
                    height: percent(1.0),
                },
                overflow: taffy::Point {
                    x: taffy::Overflow::Clip,
                    y: taffy::Overflow::Clip,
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
        let mut status_ts = ts(11.5, 400, look.dim_notch);
        status_ts.max_lines = Some(3);
        let phone_status = scene.add_node(
            phone_status_wrap,
            Style {
                min_size: Size {
                    width: length(0.0),
                    height: length(0.0),
                },
                size: Size {
                    width: percent(1.0),
                    height: auto(),
                },
                ..Default::default()
            },
            NodeKind::Text(Box::new(holm_ui::TextNodeData::new(
                "Choose a file or folder on your phone.",
                status_ts,
            ))),
        );
        let phone_hint = phone_status;

        let phone_hook_slot = scene.add_node(
            phone_status_wrap,
            Style {
                flex_direction: FlexDirection::Column,
                min_size: Size {
                    width: length(0.0),
                    height: length(0.0),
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
        sharing.build_phone_view(scene, phone_hook_slot);

        let phone_actions_row = scene.add_node(
            phone_words,
            Style {
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::CENTER,
                margin: taffy::Rect {
                    left: length(0.0),
                    top: length(10.0),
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

        let phone_buttons = scene.add_node(
            phone_actions_row,
            Style {
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::CENTER,
                gap: Size {
                    width: length(8.0),
                    height: length(0.0),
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
        let phone_done = NotchButton::pill(look, "Done", None);
        {
            let act_p = Arc::clone(&self.pending_actions);
            phone_done.set_on_click(Some(Arc::new(move || {
                act_p
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .push(ViewAction::StopPhone);
            })));
        }
        let phone_done_btn = scene.add_node(
            phone_buttons,
            Style::default(),
            NodeKind::Custom(Box::new(phone_done.clone())),
        );
        wire_notch_button(scene, phone_done_btn, &phone_done);

        let phone_copy = NotchButton::pill(look, "Copy link", None);
        {
            let act_p = Arc::clone(&self.pending_actions);
            phone_copy.set_on_click(Some(Arc::new(move || {
                act_p
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .push(ViewAction::CopyPhoneLink);
            })));
        }
        let phone_copy_btn = scene.add_node(
            phone_buttons,
            Style::default(),
            NodeKind::Custom(Box::new(phone_copy.clone())),
        );
        wire_notch_button(scene, phone_copy_btn, &phone_copy);

        let phone_ask_buttons = scene.add_node(
            phone_actions_row,
            Style {
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::CENTER,
                gap: Size {
                    width: length(8.0),
                    height: length(0.0),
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
        scene.set_visible(phone_ask_buttons, false);
        let phone_accept = NotchButton::pill(look, "Accept", None);
        {
            let act_p = Arc::clone(&self.pending_actions);
            phone_accept.set_on_click(Some(Arc::new(move || {
                act_p
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .push(ViewAction::PhoneAnswer(true));
            })));
        }
        let phone_accept_btn = scene.add_node(
            phone_ask_buttons,
            Style::default(),
            NodeKind::Custom(Box::new(phone_accept.clone())),
        );
        wire_notch_button(scene, phone_accept_btn, &phone_accept);

        let phone_decline = NotchButton::pill(look, "Decline", None);
        {
            let act_p = Arc::clone(&self.pending_actions);
            phone_decline.set_on_click(Some(Arc::new(move || {
                act_p
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .push(ViewAction::PhoneAnswer(false));
            })));
        }
        let phone_decline_btn = scene.add_node(
            phone_ask_buttons,
            Style::default(),
            NodeKind::Custom(Box::new(phone_decline.clone())),
        );
        wire_notch_button(scene, phone_decline_btn, &phone_decline);

        // Share drag-drop view (340x210..420)
        let mut share_style = overlay_style(14.0);
        share_style.inset.bottom = auto();
        let share_view = scene.add_node(
            island_content,
            share_style,
            NodeKind::Container {
                bg: None,
                border: None,
                radii: [0.0; 4],
                shadow: None,
            },
        );
        let share_title = scene.add_node(
            share_view,
            Style::default(),
            NodeKind::Text(Box::new(holm_ui::TextNodeData::new(
                "Drop files to Beam",
                ts(13.5, 600, look.ink),
            ))),
        );
        let share_hint = scene.add_node(
            share_view,
            Style::default(),
            NodeKind::Text(Box::new(holm_ui::TextNodeData::new(
                "Send to a friend, nearby device, or get a code",
                ts(11.0, 400, look.dim_notch),
            ))),
        );
        let share_targets = scene.add_node(
            share_view,
            Style {
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::CENTER,
                gap: Size {
                    width: length(0.0),
                    height: length(6.0),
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
        let share_hook_slot = scene.add_node(
            share_targets,
            Style {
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
        sharing.build_share_view(scene, share_hook_slot);

        let share_cancel = NotchButton::pill(look, "Cancel", None);
        let act_s = Arc::clone(&self.pending_actions);
        share_cancel.set_on_click(Some(Arc::new(move || {
            act_s
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .push(ViewAction::CancelShare);
        })));
        let share_cancel_id = scene.add_node(
            share_view,
            Style {
                size: Size {
                    width: length(84.0),
                    height: length(26.0),
                },
                ..Default::default()
            },
            NodeKind::Custom(Box::new(share_cancel.clone())),
        );
        wire_notch_button(scene, share_cancel_id, &share_cancel);

        let bc_flags = self.big_clock_flags.lock().unwrap_or_else(|e| e.into_inner());
        home.set_big_clock_callbacks(scene, &bc_flags);
        drop(bc_flags);

        // Pre-seed Phone QR texture so switching to Phone renders an immediate valid QR
        self.ensure_phone_qr(scene, textures, phone_qr_image, "https://holm.local/beam");

        let extra = ExtraStateViews {
            phone_view,
            phone_qr_image,
            phone_title,
            phone_subtitle,
            phone_status,
            phone_hint,
            phone_buttons,
            phone_ask_buttons,
            phone_done_btn,
            phone_copy_btn,
            phone_accept_btn,
            phone_decline_btn,
            phone_hook_slot,
            share_view,
            share_title,
            share_hint,
            share_targets,
            share_hook_slot,
        };
        self.extra = Some(extra);
        extra
    }

    pub fn ensure_phone_qr(
        &mut self,
        scene: &mut Scene,
        textures: &mut TextureStore,
        qr_image: NodeId,
        payload: &str,
    ) {
        if payload.is_empty() || payload == self.last_qr_payload {
            return;
        }
        if let Ok(code) = QrCode::encode_str(payload) {
            static NEXT_QR_TEX: std::sync::atomic::AtomicU64 =
                std::sync::atomic::AtomicU64::new(0x5152_0001);
            let (w, h, rgba) = code.to_rgba(132, 2, [0, 0, 0, 255], [255, 255, 255, 255]);
            if let Some(old) = self.qr_texture.take() {
                textures.remove(old);
            }
            let tex = TextureId(NEXT_QR_TEX.fetch_add(1, std::sync::atomic::Ordering::Relaxed));
            textures.insert_rgba_straight(tex, w, h, &rgba);
            self.qr_texture = Some(tex);
            self.last_qr_payload = payload.to_string();
            if let Some(n) = scene.nodes.get_mut(qr_image)
                && let NodeKind::Image(ref mut img) = n.kind
            {
                img.texture = tex;
                scene.mark_dirty(qr_image, DirtyFlags::PAINT);
            }
        }
    }

    /// Resolves the root `NodeId` displayed for a given `NotchState`.
    pub fn view_node_for_state(
        &self,
        state: NotchState,
        home: &HomeController,
        media_eq: &MediaEqController,
        notify: &NotifyCenterController,
    ) -> Option<NodeId> {
        let extra = self.extra?;
        let nn = notify.nodes?;
        match state {
            NotchState::Expanded => Some(home.expanded_view),
            NotchState::Share => Some(extra.share_view),
            NotchState::Phone => Some(extra.phone_view),
            NotchState::Task => Some(nn.task_view),
            NotchState::Volume => Some(nn.volume_view),
            NotchState::Message => Some(nn.message_view),
            NotchState::Peek => Some(nn.peek_view),
            NotchState::Dictation => Some(nn.dictation_view),
            NotchState::Call => Some(nn.call_view),
            NotchState::Download => Some(nn.download_view),
            NotchState::Media => Some(media_eq.compact_view),
            NotchState::Timer => Some(nn.timer_view),
            NotchState::Focumon => Some(home.focumon_view),
            NotchState::Badge => Some(nn.badge_view),
            NotchState::Idle => Some(home.idle_view),
        }
    }

    /// Switches visible notch view across all 15 states using `NotchMotion::set_view`.
    #[allow(clippy::too_many_arguments)]
    pub fn apply_active_view(
        &mut self,
        state: NotchState,
        mini: bool,
        engine: &mut UiEngine,
        motion: &mut NotchMotion,
        home: &HomeController,
        media_eq: &MediaEqController,
        notify: &NotifyCenterController,
        animate: bool,
        now_s: f64,
    ) {
        let Some(extra) = self.extra else { return };
        let Some(nn) = notify.nodes else { return };

        let all_views: [NodeId; 15] = [
            home.idle_view,
            home.focumon_view,
            home.expanded_view,
            media_eq.compact_view,
            extra.phone_view,
            extra.share_view,
            nn.badge_view,
            nn.message_view,
            nn.download_view,
            nn.call_view,
            nn.dictation_view,
            nn.volume_view,
            nn.peek_view,
            nn.task_view,
            nn.timer_view,
        ];

        let target = if mini && state == NotchState::Idle {
            None
        } else {
            self.view_node_for_state(state, home, media_eq, notify)
        };

        self.active_state = state;
        for id in all_views {
            let show = Some(id) == target;
            motion.set_view(
                engine,
                id,
                id == home.expanded_view || id == extra.share_view || id == extra.phone_view,
                show,
                animate,
                now_s,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::host::headless::HeadlessHostDriver;
    use crate::host::{HostBackendKind, HostSession, HostWindowSpec};
    use crate::state::NoSharingHooks;
    use crate::windows::notch::shape::NotchShape;
    use holm_core::settings::AppSettings;
    use holm_platform::{PlatformServices, UiDispatcher};
    use holm_ui::{RenderBackend, SurfaceRole};

    struct TestDispatcher;
    impl UiDispatcher for TestDispatcher {
        fn check_access(&self) -> bool {
            true
        }
        fn post(&self, job: Box<dyn FnOnce() + Send>) {
            job();
        }
        fn invoke(&self, job: Box<dyn FnOnce() + Send>) {
            job();
        }
    }

    #[test]
    fn views_controller_builds_all_15_states_and_switches_exclusively() {
        let settings = AppSettings::default();
        let look = Look::from_settings(&settings);
        let platform = PlatformServices::default();
        let disp: Arc<dyn UiDispatcher> = Arc::new(TestDispatcher);

        let mut driver = HeadlessHostDriver::new();
        let native = driver
            .session_concrete_mut()
            .create_window(HostWindowSpec::for_role(SurfaceRole::OverlayNotch, 560, 120))
            .unwrap();
        let mut engine = UiEngine::new(
            RenderBackend::ForceCpu,
            platform.notch_window.clone(),
            disp.clone(),
        );
        engine
            .attach_surface(SurfaceRole::OverlayNotch, native, 560, 120, 1.0)
            .unwrap();

        let (home, mut media_eq, notify, mut views_ctrl, shape) = {
            let surf = engine.surfaces.get_mut(&SurfaceRole::OverlayNotch).unwrap();
            let scene = &mut surf.scene;
            let shape = NotchShape::build(scene, &look, HostBackendKind::Headless, 1.0);
            let mut home = HomeController::build(scene, shape.nodes.island_content, &look, &settings);
            let media_eq = MediaEqController::build(
                scene,
                &platform,
                disp,
                shape.nodes.island_content,
                home.main_section,
                home.tool_row_right,
                &look,
                0.0,
            );
            let mut notify = NotifyCenterController::new();
            notify.build_views(scene, shape.nodes.island_content, home.live_section, &look);
            let mut sharing = NoSharingHooks;
            let mut views_ctrl = ViewsController::new();
            views_ctrl.build(
                scene,
                &mut engine.textures,
                shape.nodes.island_content,
                &look,
                &mut home,
                &mut sharing,
            );
            (home, media_eq, notify, views_ctrl, shape)
        };
        let _ = shape;
        assert!(views_ctrl.qr_texture.is_some());

        let mut motion = NotchMotion::new();
        motion.init_scheduler(&mut engine.motion, 0.0);

        for (idx, st) in NotchState::ALL.iter().enumerate() {
            views_ctrl.apply_active_view(
                *st,
                false,
                &mut engine,
                &mut motion,
                &home,
                &media_eq,
                &notify,
                false,
                idx as f64 + 1.0,
            );
            let target = views_ctrl
                .view_node_for_state(*st, &home, &media_eq, &notify)
                .unwrap();
            let scene = engine.scene(SurfaceRole::OverlayNotch).unwrap();
            assert!(
                scene.nodes.get(target).unwrap().visible,
                "state {st:?} should make its subtree visible"
            );
            if *st != NotchState::Expanded {
                assert!(!scene.nodes.get(home.expanded_view).unwrap().visible);
            }
        }
        let _ = &mut media_eq;
    }
}

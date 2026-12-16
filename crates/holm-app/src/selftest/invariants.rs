//! All 11 `NotchWindow.SelfTest.cs` invariants and PNG corner-alpha assertions.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use holm_core::layout::HomeLayout;
use holm_core::settings::{AppSettings, ReadToast};
use holm_core::system::ai_usage::{
    AiLocalUsage, AiSession, AiTool, AiUsageLimit, AiUsageSnapshot, LocalAiTool,
    LocalAiUsageSnapshot,
};
use holm_core::tools::countdown::Countdown;
use holm_core::system::focumon::{FocumonPhase, FocumonStatus};
use holm_core::winter::{Winter, WinterFeature};
use holm_platform::{NotificationSnapshot, SystemNotification};
use holm_ui::display_list::{Brush, Color32, LineCap, LineJoin, Rect};
use holm_ui::{
    BASE_WIDTH, Look, MediaInfo, NodeId, NodeKind, NotchButton, NotchButtonContent, Scene,
    SurfaceRole, TextEngine, VectorNodeData, VerityLane,
};
use jiff::{SignedDuration, Timestamp};
use taffy::prelude::*;

use crate::host::HostSession;
use crate::l10n::{L10n, L10nArg};
use crate::state::{ActiveTool, NotchState, timers};
use crate::windows::WindowRegistry;
use crate::windows::notch::ai_usage::{LocalAiBundle, format_thousands};
use crate::windows::notch::ai_wings::AiSnapshotBundle;
use crate::windows::notch::media_eq::{
    NEXT_SVG, PAUSE_SVG, PLAY_SVG, PREV_SVG, fit_icon_vector_path_in,
};
use crate::windows::notch::notify_center::Inbox;
use crate::windows::notch::winter::WINTER_RIBBON_COLOR;
use crate::windows::notch::{NotchWindow, is_node_effectively_visible};
use crate::windows::settings::switches::SettingKey;

/// Invariant 1: Closed notch must not lay out the expanded view.
pub fn check_closed_notch_visibility(registry: &WindowRegistry) -> Result<(), String> {
    let notch = registry
        .notch
        .as_ref()
        .ok_or_else(|| "NotchWindow is not open".to_string())?;
    let scene = registry
        .engine
        .scene(SurfaceRole::OverlayNotch)
        .ok_or_else(|| "OverlayNotch scene missing".to_string())?;
    if registry.state.notch_state == NotchState::Expanded {
        return Err(format!(
            "Expected closed notch state, got {:?}",
            registry.state.notch_state
        ));
    }
    if scene
        .nodes
        .get(notch.home.expanded_view)
        .is_some_and(|n| n.visible)
    {
        return Err("The closed notch still lays out the expanded view.".to_string());
    }
    Ok(())
}

/// Invariant 2: `CheckNotificationRestart` (`NotchWindow.SelfTest.cs:183-213`).
pub fn check_notification_restart() -> Result<(), String> {
    let now = Timestamp::now();
    let yesterday = SystemNotification {
        id: 1,
        app_id: Some("Discord".to_string()),
        app_name: Some("Discord".to_string()),
        lines: vec![
            "Example sender".to_string(),
            "Yesterday's message".to_string(),
        ],
        time: now - SignedDuration::from_hours(24),
    };
    let another = SystemNotification {
        id: 2,
        ..yesterday.clone()
    };

    // One look at the notifications: whether anything arrived, and the message that pops out.
    let look_at = |inbox: &mut Inbox, snap: &NotificationSnapshot, reads: &[ReadToast]| {
        let update = inbox.apply_snapshot(snap, true, &[], reads);
        (update.arrived.is_some() || update.other.is_some(), update.arrived)
    };
    let mut settings = AppSettings::default();
    let mut inbox = Inbox::new();
    inbox.start_watching(now);

    let (arrived_empty, popped_empty) = look_at(
        &mut inbox,
        &NotificationSnapshot {
            toasts: None,
            badges: Some(Default::default()),
            revisions: None,
        },
        &settings.read_toasts,
    );
    if arrived_empty || popped_empty.is_some() {
        return Err("An empty baseline badge snapshot should not pop.".to_string());
    }

    let (arrived_late, popped_late) = look_at(
        &mut inbox,
        &NotificationSnapshot {
            toasts: Some(vec![yesterday.clone()]),
            badges: None,
            revisions: None,
        },
        &settings.read_toasts,
    );
    if arrived_late || popped_late.is_some() || inbox.unread_count() != 1 {
        return Err("A late startup toast should count silently.".to_string());
    }

    inbox.mark_read(Some("discord"), &[], Some(&mut settings.read_toasts));
    let saved = serde_json::to_string(&settings.read_toasts)
        .map_err(|e| format!("Failed to serialize read receipts: {e}"))?;
    if saved.is_empty()
        || saved.contains("Example sender")
        || saved.contains("Yesterday's message")
    {
        return Err("The read receipt did not save correctly.".to_string());
    }

    let restored_reads: Vec<ReadToast> = serde_json::from_str(&saved)
        .map_err(|e| format!("Failed to deserialize read receipts: {e}"))?;
    let mut restarted = Inbox::new();
    restarted.start_watching(now + SignedDuration::from_secs(1));

    let (_, popped_restarted) = look_at(
        &mut restarted,
        &NotificationSnapshot {
            toasts: Some(vec![yesterday.clone(), another.clone()]),
            badges: None,
            revisions: None,
        },
        &restored_reads,
    );
    if popped_restarted.is_some()
        || restarted.unread_count() != 1
        || restarted.items().first().and_then(|i| i.toast_id) != Some(another.id)
    {
        return Err("Restarting should keep read Discord notifications dismissed.".to_string());
    }

    let incoming = SystemNotification {
        time: now + SignedDuration::from_secs(2),
        lines: vec!["Example sender".to_string(), "New message".to_string()],
        ..yesterday
    };
    let (arrived_new, popped_new) = look_at(
        &mut restarted,
        &NotificationSnapshot {
            toasts: Some(vec![incoming, another]),
            badges: None,
            revisions: None,
        },
        &restored_reads,
    );
    let body_ok = popped_new.as_ref().is_some_and(|p| p.text == "New message");
    if !arrived_new || !body_ok || restarted.unread_count() != 2 {
        return Err(
            "A new Discord notification should pop out when its ID is reused.".to_string(),
        );
    }
    Ok(())
}

/// Invariant 3: `CheckMediaButtonAlignment` (`NotchWindow.SelfTest.cs:429-443`).
pub fn check_media_button_alignment() -> Result<(), String> {
    let look = Look::from_settings(&AppSettings::default());
    let mut text_engine = TextEngine::new(false);
    for (name, svg, w, h) in [
        ("prev", PREV_SVG, 21.0_f32, 15.0_f32),
        ("next", NEXT_SVG, 21.0_f32, 15.0_f32),
        ("play", PLAY_SVG, 18.0_f32, 20.0_f32),
        ("pause", PAUSE_SVG, 18.0_f32, 20.0_f32),
    ] {
        let mut scene = Scene::new();
        let btn = NotchButton::default_round(&look, NotchButtonContent::None);
        let btn_node = scene.add_node(
            scene.root,
            Style {
                size: Size {
                    width: length(42.0),
                    height: length(42.0),
                },
                align_items: AlignItems::CENTER,
                justify_content: JustifyContent::CENTER,
                ..Default::default()
            },
            NodeKind::Custom(Box::new(btn)),
        );
        let path = fit_icon_vector_path_in(svg, w, h, 42.0, 42.0);
        let vec_bounds = path.bounds();
        if vec_bounds.width <= 0.0 || vec_bounds.height <= 0.0 {
            return Err(format!("Media icon geometry `{name}` is empty."));
        }
        let icon_node = scene.add_node(
            btn_node,
            Style {
                size: Size {
                    width: length(42.0),
                    height: length(42.0),
                },
                ..Default::default()
            },
            NodeKind::Vector(Box::new(VectorNodeData {
                path,
                fill: Some(Brush::Solid(look.ink)),
                even_odd: false,
                stroke: Some((Brush::Solid(look.ink), 1.6, LineCap::Round, LineJoin::Round)),
                glow: None,
            })),
        );
        scene.layout(42.0, 42.0, &mut text_engine);

        let btn_rect = scene
            .nodes
            .get(btn_node)
            .map(|n| n.window_rect)
            .ok_or_else(|| "Media button node missing".to_string())?;
        let icon_rect = scene
            .nodes
            .get(icon_node)
            .map(|n| n.window_rect)
            .ok_or_else(|| "Media icon node missing".to_string())?;
        let center_x = (icon_rect.x - btn_rect.x) + vec_bounds.x + vec_bounds.width * 0.5;
        let center_y = (icon_rect.y - btn_rect.y) + vec_bounds.y + vec_bounds.height * 0.5;
        if (center_x - 21.0).abs() > 0.1 || (center_y - 21.0).abs() > 0.1 {
            return Err(format!(
                "Media icon `{name}` is drawn at ({center_x:.3}, {center_y:.3}) within a 42x42 button."
            ));
        }
    }
    Ok(())
}

/// Invariant 4: `CheckPhoneActionsFit` (`NotchWindow.SelfTest.cs:403-427`).
pub fn check_phone_actions_fit(
    registry: &mut WindowRegistry,
    session: &mut dyn HostSession,
    now_s: f64,
) -> Result<(), String> {
    let extra = {
        let notch = registry
            .notch
            .as_ref()
            .ok_or_else(|| "NotchWindow is not open".to_string())?;
        notch
            .views
            .extra
            .ok_or_else(|| "ExtraStateViews missing".to_string())?
    };

    let mut result = Ok(());
    {
        let surf = registry
            .engine
            .surfaces
            .get_mut(&SurfaceRole::OverlayNotch)
            .ok_or_else(|| "OverlayNotch surface missing".to_string())?;
        let notch = registry.notch.as_mut().unwrap();
        let scene = &mut surf.scene;
        let text_engine = &mut registry.engine.text_engine;

        scene.set_visible(extra.phone_view, true);
        scene.set_text(
            extra.phone_status,
            format!("Receiving {}.jpg · 20%", "a".repeat(240)),
        );
        notch.shape.apply_shape(scene, 420.0, 160.0, 26.0, 10.0, 1.0);

        for (label, actions_id, other_id) in [
            ("Done/Copy link", extra.phone_buttons, extra.phone_ask_buttons),
            (
                "Accept/Decline",
                extra.phone_ask_buttons,
                extra.phone_buttons,
            ),
        ] {
            scene.set_visible(actions_id, true);
            scene.set_visible(other_id, false);
            scene.layout(BASE_WIDTH as f32, 200.0, text_engine);

            let phone_rect = scene
                .nodes
                .get(extra.phone_view)
                .map(|n| n.window_rect)
                .ok_or_else(|| "phone_view missing".to_string())?;
            let act_rect = scene
                .nodes
                .get(actions_id)
                .map(|n| n.window_rect)
                .ok_or_else(|| "phone actions missing".to_string())?;
            let bottom_y = act_rect.y + act_rect.height - phone_rect.y;
            if act_rect.height < 25.0 || bottom_y > phone_rect.height + 0.5 {
                result = Err(format!(
                    "Phone {label} actions have bounds {act_rect:?} and end at y={bottom_y:.2} inside card {phone_rect:?}."
                ));
                break;
            }
        }

        scene.set_text(
            extra.phone_status,
            "Choose a file or folder on your phone.",
        );
        scene.set_visible(extra.phone_buttons, true);
        scene.set_visible(extra.phone_ask_buttons, false);
        scene.set_visible(extra.phone_view, false);
    }

    registry.apply_notch_state(Some(session), false, now_s);
    result
}

/// Invariant 5: Open notch shows `expanded_view` and hides `phone_view` (`NotchWindow.SelfTest.cs:96-97`).
pub fn check_open_notch_visibility(registry: &WindowRegistry) -> Result<(), String> {
    let notch = registry
        .notch
        .as_ref()
        .ok_or_else(|| "NotchWindow is not open".to_string())?;
    let extra = notch
        .views
        .extra
        .ok_or_else(|| "ExtraStateViews missing".to_string())?;
    let scene = registry
        .engine
        .scene(SurfaceRole::OverlayNotch)
        .ok_or_else(|| "OverlayNotch scene missing".to_string())?;
    let exp_vis = scene
        .nodes
        .get(notch.home.expanded_view)
        .is_some_and(|n| n.visible);
    let phone_vis = scene
        .nodes
        .get(extra.phone_view)
        .is_some_and(|n| n.visible);
    if registry.state.notch_state != NotchState::Expanded || !exp_vis || phone_vis {
        return Err("The open notch has the wrong views in layout.".to_string());
    }
    Ok(())
}

/// Invariant 6: `CheckWeatherLocationWhilePlaying` (`NotchWindow.SelfTest.cs:153-181`).
pub fn check_weather_location_while_playing(
    registry: &mut WindowRegistry,
    session: &mut dyn HostSession,
    now_s: f64,
) -> Result<(), String> {
    let (saved_info, saved_weather, saved_media_controls) = {
        let notch = registry
            .notch
            .as_ref()
            .ok_or_else(|| "NotchWindow is not open".to_string())?;
        (
            notch.media_eq.info.clone(),
            registry.state.settings.weather,
            registry.state.settings.media_controls,
        )
    };

    let outcome = (|| -> Result<(), String> {
        let synthetic = Arc::new(MediaInfo {
            title: "Playing for the weather check".to_string(),
            is_playing: true,
            ..Default::default()
        });
        registry.state.settings.weather = true;
        registry.state.settings.media_controls = true;
        {
            let surf = registry
                .engine
                .surfaces
                .get_mut(&SurfaceRole::OverlayNotch)
                .ok_or_else(|| "OverlayNotch surface missing".to_string())?;
            let notch = registry.notch.as_mut().unwrap();
            notch.media_eq.apply_media_info(
                &mut surf.scene,
                &mut registry.engine.textures,
                &registry.state.look,
                &registry.state.settings,
                Some(synthetic),
                notch.home.choosing_place,
            );
        }
        registry.apply_notch_state(Some(session), false, now_s);

        {
            let mut sess_opt: Option<&mut dyn HostSession> = Some(session);
            let notch = registry.notch.as_mut().unwrap();
            notch.choose_place(
                &mut registry.engine,
                &mut registry.state,
                &registry.platform,
                &mut *registry.sharing,
                &mut sess_opt,
                registry.dev_top,
                false,
                now_s,
            );
        }
        {
            let scene = registry
                .engine
                .scene(SurfaceRole::OverlayNotch)
                .ok_or_else(|| "OverlayNotch scene missing".to_string())?;
            let notch = registry.notch.as_ref().unwrap();
            let setup_eff_vis = is_node_effectively_visible(scene, notch.home.weather_setup);
            let media_vis = scene
                .nodes
                .get(notch.media_eq.media_panel)
                .is_some_and(|n| n.visible);
            if !setup_eff_vis || media_vis {
                return Err(
                    "The weather location field is hidden behind the media view.".to_string(),
                );
            }
        }

        {
            let mut sess_opt: Option<&mut dyn HostSession> = Some(session);
            let notch = registry.notch.as_mut().unwrap();
            notch.end_choosing_place(
                &mut registry.engine,
                &mut registry.state,
                &registry.platform,
                &mut *registry.sharing,
                &mut sess_opt,
                registry.dev_top,
                false,
                now_s,
            );
        }
        {
            let scene = registry
                .engine
                .scene(SurfaceRole::OverlayNotch)
                .ok_or_else(|| "OverlayNotch scene missing".to_string())?;
            let notch = registry.notch.as_ref().unwrap();
            let media_vis = scene
                .nodes
                .get(notch.media_eq.media_panel)
                .is_some_and(|n| n.visible);
            let setup_vis = scene
                .nodes
                .get(notch.home.weather_setup)
                .is_some_and(|n| n.visible);
            if !media_vis || setup_vis {
                return Err(
                    "Closing the location picker did not restore the media view.".to_string(),
                );
            }
        }
        Ok(())
    })();

    // Always restore original state
    registry.state.settings.weather = saved_weather;
    registry.state.settings.media_controls = saved_media_controls;
    {
        let mut sess_opt: Option<&mut dyn HostSession> = Some(session);
        let notch = registry.notch.as_mut().unwrap();
        notch.home.choosing_place = false;
        notch.tools.end_typing(&mut registry.engine, &mut registry.state);
        if let Some(surf) = registry.engine.surfaces.get_mut(&SurfaceRole::OverlayNotch) {
            notch.media_eq.apply_media_info(
                &mut surf.scene,
                &mut registry.engine.textures,
                &registry.state.look,
                &registry.state.settings,
                saved_info,
                false,
            );
            notch.home.update_weather_ui(
                &mut surf.scene,
                &registry.state.settings,
                &registry.state.look,
            );
        }
        notch.apply_state(
            &mut registry.engine,
            &mut registry.state,
            &registry.platform,
            &mut *registry.sharing,
            &mut sess_opt,
            registry.dev_top,
            false,
            now_s,
        );
    }
    outcome
}

/// Invariant 7: `CheckExpandedVolumeFeedback` (`NotchWindow.SelfTest.cs:390-401`).
pub fn check_expanded_volume_feedback(
    registry: &mut WindowRegistry,
    session: &mut dyn HostSession,
    now_s: f64,
) -> Result<(), String> {
    let status_section = registry
        .notch
        .as_ref()
        .map(|n| n.home.status_section)
        .ok_or_else(|| "NotchWindow is not open".to_string())?;
    let status_shown = registry
        .engine
        .scene(SurfaceRole::OverlayNotch)
        .and_then(|s| s.nodes.get(status_section))
        .map(|n| n.visible)
        .unwrap_or(true);

    if let Some(surf) = registry.engine.surfaces.get_mut(&SurfaceRole::OverlayNotch) {
        surf.scene.set_visible(status_section, false);
    }

    let outcome = (|| -> Result<(), String> {
        let mut sess_opt: Option<&mut dyn HostSession> = Some(session);
        let notch = registry.notch.as_mut().unwrap();
        notch.on_volume_changed(
            &mut registry.engine,
            &mut registry.state,
            &registry.platform,
            &mut *registry.sharing,
            &mut sess_opt,
            registry.dev_top,
            0.6,
            false,
            false,
            now_s,
        );
        let scene = registry
            .engine
            .scene(SurfaceRole::OverlayNotch)
            .ok_or_else(|| "OverlayNotch scene missing".to_string())?;
        let exp_vol_vis = scene
            .nodes
            .get(notch.home.expanded_volume_view)
            .is_some_and(|n| n.visible);
        if !exp_vol_vis || registry.state.notch_state != NotchState::Expanded {
            return Err(
                "The open notch did not show the volume with Status hidden.".to_string(),
            );
        }
        Ok(())
    })();

    // Restore volume timer & status_section visibility
    if let Some(notch) = registry.notch.as_mut() {
        notch.notify.volume_until_s = 0.0;
    }
    registry
        .engine
        .motion
        .set_timer_enabled(timers::TIMER_VOLUME_1600MS, false, now_s);
    if let Some(surf) = registry.engine.surfaces.get_mut(&SurfaceRole::OverlayNotch) {
        surf.scene.set_visible(status_section, status_shown);
    }
    registry.apply_notch_state(Some(session), false, now_s);
    outcome
}

/// Helper matching C# `CheckNotchWidth` (`NotchWindow.SelfTest.cs:378-388`).
pub fn check_notch_width(notch: &NotchWindow, scene: &Scene) -> Result<(), String> {
    let rect = scene
        .nodes
        .get(notch.shape.nodes.backdrop)
        .map(|n| n.window_rect)
        .ok_or_else(|| "Notch backdrop node missing".to_string())?;
    let root_rect = scene
        .nodes
        .get(notch.shape.nodes.root)
        .map(|n| n.window_rect)
        .ok_or_else(|| "Notch root node missing".to_string())?;
    let scale = root_scale(notch, scene).max(0.1);
    let root_cx = root_rect.x as f64 + (root_rect.width as f64) * 0.5;
    let left = root_cx + (rect.x as f64 - root_cx) * scale;
    let right = root_cx + ((rect.x + rect.width) as f64 - root_cx) * scale;
    let win_w = notch.shape.window_width;
    let hit_w = notch.shape.effective_hit_region_width();
    if left < -0.5
        || right > win_w + 0.5
        || left < (win_w - hit_w) * 0.5 - 0.5
        || right > (win_w + hit_w) * 0.5 + 0.5
    {
        return Err(format!(
            "Notch edges at {left:.2} and {right:.2}, client width {win_w:.2}, hit region width {hit_w:.2}."
        ));
    }
    Ok(())
}

fn root_scale(notch: &NotchWindow, scene: &Scene) -> f64 {
    scene
        .nodes
        .get(notch.shape.nodes.root)
        .map(|n| n.transform.scale[0] as f64)
        .unwrap_or(1.0)
}

/// Invariant 8: `CheckWideSpringFrameAsync` (`NotchWindow.SelfTest.cs:225-272`).
pub fn check_wide_spring_frame(
    registry: &mut WindowRegistry,
    session: &mut dyn HostSession,
    now_s: f64,
) -> Result<(), String> {
    let mut t = now_s;
    let resting_width = registry
        .notch
        .as_ref()
        .ok_or_else(|| "NotchWindow is not open".to_string())?
        .shape
        .window_width;

    // 1. Snap width spring past target (1.25x) as Jelly can do when opening
    {
        let target_w = registry.notch.as_ref().unwrap().last_resolved.width;
        let cfg = crate::windows::notch::motion::NotchMotion::spring_config(&registry.state.settings);
        registry.engine.motion.w.snap(target_w * 1.25);
        registry
            .engine
            .motion
            .w
            .retarget_with(target_w, 0.34, 0.63, cfg);
        let notch = registry.notch.as_mut().unwrap();
        notch.motion.motion_running = true;
        t += 1.0 / 60.0;
        let step = registry.engine.step_motion(1.0 / 60.0, t);
        let mut sess_opt: Option<&mut dyn HostSession> = Some(session);
        let popup_rects = notch.context_menu.popup_rects();
        let popup_bottom = notch.context_menu.popup_bottom();
        notch.motion.step_shape(
            &step,
            &mut registry.engine,
            &mut notch.shape,
            &mut sess_opt,
            &registry.state.settings,
            registry.dev_top,
            notch.last_resolved.width,
            notch.last_resolved.height,
            notch.last_resolved.scale,
            notch.last_resolved.mini,
            &popup_rects,
            popup_bottom,
        );
        notch.motion.motion_running = false;
    }

    if let Some(surf) = registry.engine.surfaces.get_mut(&SurfaceRole::OverlayNotch) {
        let notch = registry.notch.as_ref().unwrap();
        surf.scene.layout(
            notch.shape.window_width as f32,
            notch.shape.window_height as f32,
            &mut registry.engine.text_engine,
        );
        check_notch_width(notch, &surf.scene)?;
    }

    let (reserved_w, reserved_h) = {
        let notch = registry.notch.as_mut().unwrap();
        let rw = notch.shape.window_width;
        let rh = notch.shape.window_height;
        let popup_rects = notch.context_menu.popup_rects();
        notch.motion.on_shape_settled(
            &registry.engine,
            &mut notch.shape,
            notch.last_resolved.width,
            notch.last_resolved.height,
            notch.last_resolved.scale,
            &popup_rects,
        );
        if (notch.shape.window_width - rw).abs() > 1e-6
            || (notch.shape.window_height - rh).abs() > 1e-6
        {
            return Err("The animated overlay resized at the end of opening.".to_string());
        }
        (rw, rh)
    };
    let _ = (reserved_w, reserved_h);

    // 2. Drive a complete close without pointer events interrupting it
    {
        let notch = registry.notch.as_mut().unwrap();
        notch.hovered = false;
        notch.expanded_request = false;
    }
    registry.apply_notch_state(Some(session), true, t);
    let closing_surface = {
        let notch = registry.notch.as_ref().unwrap();
        let left = notch.current_window_left_logical(Some(session), &registry.state.settings);
        (notch.shape.window_width, notch.shape.window_height, left)
    };

    for _ in 0..240 {
        let notch_running = registry
            .notch
            .as_ref()
            .is_some_and(|n| n.motion.motion_running);
        if !notch_running && !registry.engine.motion.any_spring_active() {
            break;
        }
        t += 1.0 / 60.0;
        let step = registry.engine.step_motion(1.0 / 60.0, t);
        let mut sess_opt: Option<&mut dyn HostSession> = Some(session);
        let notch = registry.notch.as_mut().unwrap();
        notch.step_frame(
            &mut registry.engine,
            &mut registry.state,
            &registry.platform,
            &mut *registry.sharing,
            &mut sess_opt,
            registry.dev_top,
            &step,
            t,
        );
    }

    {
        let notch = registry.notch.as_ref().unwrap();
        if notch.motion.motion_running
            || notch.motion.shape_animating
            || registry.state.notch_state == NotchState::Expanded
        {
            return Err("The closing notch did not settle.".to_string());
        }
        let left = notch.current_window_left_logical(Some(session), &registry.state.settings);
        let now_surface = (notch.shape.window_width, notch.shape.window_height, left);
        if (now_surface.0 - closing_surface.0).abs() > 1e-6
            || (now_surface.1 - closing_surface.1).abs() > 1e-6
            || (now_surface.2 - closing_surface.2).abs() > 1e-6
        {
            return Err(
                "The animated overlay resized or moved at the end of closing.".to_string(),
            );
        }
        let expected_hit_h =
            notch.last_resolved.height * notch.last_resolved.scale * 1.15 + 2.0;
        let hit_h = notch.shape.effective_hit_region_height();
        if (hit_h - expected_hit_h).abs() > 1e-4 || hit_h >= notch.shape.window_height {
            return Err(
                "The closed notch did not release its reserved input area.".to_string(),
            );
        }
    }

    // 3. Narrow display (400px) clamp & restore resting width
    {
        let notch = registry.notch.as_mut().unwrap();
        notch.hovered = true;
        notch.screen_width_override = Some(400.0);
    }
    registry.apply_notch_state(Some(session), false, t);
    if let Some(surf) = registry.engine.surfaces.get_mut(&SurfaceRole::OverlayNotch) {
        let notch = registry.notch.as_ref().unwrap();
        surf.scene.layout(
            notch.shape.window_width as f32,
            notch.shape.window_height as f32,
            &mut registry.engine.text_engine,
        );
        check_notch_width(notch, &surf.scene)?;
        if notch.shape.window_width > 400.0 {
            return Err("The notch window is wider than its display.".to_string());
        }
    }

    {
        let notch = registry.notch.as_mut().unwrap();
        notch.screen_width_override = None;
    }
    registry.apply_notch_state(Some(session), false, t);
    let restored_w = registry.notch.as_ref().unwrap().shape.window_width;
    if (restored_w - resting_width).abs() > 0.5 {
        return Err(format!(
            "The notch window did not return to its resting width ({restored_w:.1} vs {resting_width:.1})."
        ));
    }
    Ok(())
}

/// Invariant 9: `CheckOpeningContentSteady` (`NotchWindow.SelfTest.cs:276-295`).
pub fn check_opening_content_steady(
    registry: &mut WindowRegistry,
    session: &mut dyn HostSession,
    now_s: f64,
) -> Result<(), String> {
    let mut t = now_s;
    {
        let notch = registry.notch.as_mut().unwrap();
        notch.hovered = false;
        notch.expanded_request = false;
    }
    registry.apply_notch_state(Some(session), false, t);
    {
        let notch = registry.notch.as_mut().unwrap();
        notch.hovered = true;
    }
    registry.apply_notch_state(Some(session), true, t);

    let mut centers: Vec<f64> = Vec::new();
    for _ in 0..240 {
        let notch_running = registry
            .notch
            .as_ref()
            .is_some_and(|n| n.motion.motion_running);
        if !notch_running {
            break;
        }
        t += 1.0 / 60.0;
        let step = registry.engine.step_motion(1.0 / 60.0, t);
        {
            let mut sess_opt: Option<&mut dyn HostSession> = Some(session);
            let notch = registry.notch.as_mut().unwrap();
            notch.step_frame(
                &mut registry.engine,
                &mut registry.state,
                &registry.platform,
                &mut *registry.sharing,
                &mut sess_opt,
                registry.dev_top,
                &step,
                t,
            );
        }
        if let Some(surf) = registry.engine.surfaces.get_mut(&SurfaceRole::OverlayNotch) {
            let notch = registry.notch.as_ref().unwrap();
            surf.scene.layout(
                notch.shape.window_width as f32,
                notch.shape.window_height as f32,
                &mut registry.engine.text_engine,
            );
            if let Some(node) = surf.scene.nodes.get(notch.home.expanded_view) {
                let cx = (node.window_rect.x + node.window_rect.width * 0.5) as f64;
                centers.push(cx);
            }
        }
    }
    registry.apply_notch_state(Some(session), false, t);

    if centers.is_empty() {
        return Err("No opening animation frames recorded for expanded_view.".to_string());
    }
    let min_x = centers.iter().copied().fold(f64::INFINITY, f64::min);
    let max_x = centers.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    if max_x - min_x > 0.01 {
        return Err(format!(
            "The open notch's content moved sideways while opening: min={min_x:.3}, max={max_x:.3}."
        ));
    }
    Ok(())
}

fn check_verity_off_buttons(
    registry: &mut WindowRegistry,
    session: &mut dyn HostSession,
    when: &str,
    now_s: f64,
) -> Result<(), String> {
    {
        let notch = registry.notch.as_mut().unwrap();
        notch.hovered = true;
    }
    registry.apply_notch_state(Some(session), false, now_s);

    let (lane_node, expected_parent) = {
        let surf = registry
            .engine
            .surfaces
            .get_mut(&SurfaceRole::OverlayNotch)
            .ok_or_else(|| "OverlayNotch surface missing".to_string())?;
        let notch = registry.notch.as_ref().unwrap();
        surf.scene.layout(
            notch.shape.window_width as f32,
            notch.shape.window_height as f32,
            &mut registry.engine.text_engine,
        );
        let expected_parent = if notch.verity.lane_in_media {
            notch.verity.media_seat_node
        } else {
            notch.verity.tool_row_node
        };
        let row_rect = surf
            .scene
            .nodes
            .get(expected_parent)
            .map(|n| n.window_rect)
            .ok_or_else(|| "Verity floor row missing".to_string())?;
        let lane = surf
            .scene
            .nodes
            .get(notch.verity.lane_node)
            .ok_or_else(|| "Verity lane_node missing".to_string())?;
        let lane_rect = lane.window_rect;
        if !notch.verity.lane.is_timer_active() || lane.parent != Some(expected_parent) {
            return Err(format!("Verity isn't on her floor {when}."));
        }
        if lane_rect.width <= 0.0
            || lane_rect.height <= 0.0
            || lane_rect.x < row_rect.x - 0.5
            || lane_rect.right() > row_rect.right() + 0.5
            || lane_rect.y < row_rect.y - 0.5
            || lane_rect.bottom() > row_rect.bottom() + 0.5
        {
            return Err(format!(
                "Verity lane {lane_rect:?} is outside her floor {row_rect:?} {when}."
            ));
        }
        let sib_rects: Vec<Rect> = surf
            .scene
            .nodes
            .get(expected_parent)
            .map(|p| {
                p.children
                    .iter()
                    .copied()
                    .filter(|&cid| cid != notch.verity.lane_node)
                    .filter_map(|cid| surf.scene.nodes.get(cid))
                    .filter(|n| n.visible && n.window_rect.width > 0.0)
                    .map(|n| n.window_rect)
                    .collect()
            })
            .unwrap_or_default();
        let free = VerityLane::free_stretches(lane_rect, &sib_rects);
        if free.is_empty() || !free.iter().any(|(a, b)| b - a >= VerityLane::SIZE) {
            return Err(format!(
                "Verity has no free stretch >= {}px on her floor {when} (lane={lane_rect:?}, row={row_rect:?}, free={free:?}).",
                VerityLane::SIZE
            ));
        }
        (notch.verity.lane_node, expected_parent)
    };

    let mut t = now_s;
    for frame in 0..(30 * 20) {
        t += 1.0 / 30.0;
        let scene = registry
            .engine
            .scene(SurfaceRole::OverlayNotch)
            .ok_or_else(|| "OverlayNotch scene missing".to_string())?;
        let notch = registry.notch.as_ref().unwrap();
        let row_rect = scene
            .nodes
            .get(expected_parent)
            .map(|n| n.window_rect)
            .ok_or_else(|| "Verity floor row missing".to_string())?;
        let lane = scene
            .nodes
            .get(lane_node)
            .ok_or_else(|| "Verity lane_node missing".to_string())?;
        let lane_rect = lane.window_rect;
        let siblings: Vec<(NodeId, Rect)> = lane
            .parent
            .and_then(|pid| scene.nodes.get(pid))
            .map(|p| {
                p.children
                    .iter()
                    .copied()
                    .filter(|&cid| cid != lane_node)
                    .filter_map(|cid| {
                        scene
                            .nodes
                            .get(cid)
                            .filter(|n| n.visible && n.window_rect.width > 0.0)
                            .map(|n| (cid, n.window_rect))
                    })
                    .collect()
            })
            .unwrap_or_default();
        let sib_rects: Vec<Rect> = siblings.iter().map(|(_, r)| *r).collect();
        notch.verity.lane.tick(1.0 / 30.0, t, lane_rect, &sib_rects);
        if frame < 90 || !lane.visible {
            continue;
        }
        let (x, lift, _, _) = notch.verity.lane.position();
        let lane_h = if lane_rect.height > 0.0 {
            lane_rect.height
        } else {
            (VerityLane::SIZE + VerityLane::FLOOR) as f32
        };
        let floor_y = lane_rect.y + lane_h - VerityLane::FLOOR as f32;
        let face_rect = Rect::new(
            lane_rect.x + x as f32 - (VerityLane::SIZE * 0.5) as f32 + 1.0,
            floor_y - VerityLane::SIZE as f32 - lift as f32 + 1.0,
            (VerityLane::SIZE as f32) - 2.0,
            (VerityLane::SIZE as f32) - 2.0,
        );
        if face_rect.x < row_rect.x - 0.5
            || face_rect.right() > row_rect.right() + 0.5
            || face_rect.y < row_rect.y - VerityLane::HEADROOM as f32 - 0.5
            || face_rect.bottom() > row_rect.bottom() + 0.5
        {
            return Err(format!(
                "Verity face {face_rect:?} moved outside floor {row_rect:?} {when}."
            ));
        }
        for (sib_id, sib) in &siblings {
            let overlaps = face_rect.x < sib.right()
                && face_rect.right() > sib.x
                && face_rect.y < sib.bottom()
                && face_rect.bottom() > sib.y;
            if overlaps {
                return Err(format!(
                    "Verity stood on sibling {sib_id:?} {when} (her {face_rect:?}, it {sib:?})."
                ));
            }
        }
    }
    Ok(())
}

/// Invariant 10: `CheckVerityPlacementAsync` (`NotchWindow.SelfTest.cs:299-332`).
/// Invokes `snap_cb` with `("verity-open.png", "verity-open-music.png")` when rendering.
pub fn check_verity_placement<F>(
    registry: &mut WindowRegistry,
    session: &mut dyn HostSession,
    now_s: f64,
    mut snap_cb: F,
) -> Result<(), String>
where
    F: FnMut(&mut WindowRegistry, &str) -> Result<(), String>,
{
    let (saved_verity, saved_media, saved_info) = {
        let notch = registry
            .notch
            .as_ref()
            .ok_or_else(|| "NotchWindow is not open".to_string())?;
        (
            registry.state.settings.show_verity,
            registry.state.settings.media_controls,
            notch.media_eq.info.clone(),
        )
    };
    registry.state.settings.show_verity = true;

    let outcome = (|| -> Result<(), String> {
        // Without music
        if let Some(surf) = registry.engine.surfaces.get_mut(&SurfaceRole::OverlayNotch) {
            let notch = registry.notch.as_mut().unwrap();
            notch.media_eq.apply_media_info(
                &mut surf.scene,
                &mut registry.engine.textures,
                &registry.state.look,
                &registry.state.settings,
                None,
                notch.home.choosing_place,
            );
        }
        check_verity_off_buttons(registry, session, "without music", now_s)?;
        snap_cb(registry, "verity-open.png")?;

        // With playing music
        registry.state.settings.media_controls = true;
        let playing = Arc::new(MediaInfo {
            title: "Playing for Verity".to_string(),
            is_playing: true,
            ..Default::default()
        });
        if let Some(surf) = registry.engine.surfaces.get_mut(&SurfaceRole::OverlayNotch) {
            let notch = registry.notch.as_mut().unwrap();
            notch.media_eq.apply_media_info(
                &mut surf.scene,
                &mut registry.engine.textures,
                &registry.state.look,
                &registry.state.settings,
                Some(playing),
                notch.home.choosing_place,
            );
        }
        check_verity_off_buttons(registry, session, "with music", now_s + 30.0)?;
        {
            let notch = registry.notch.as_mut().unwrap();
            notch.hovered = true;
        }
        registry.apply_notch_state(Some(session), false, now_s + 30.0);
        snap_cb(registry, "verity-open-music.png")?;
        Ok(())
    })();

    // Restore original settings & media
    registry.state.settings.show_verity = saved_verity;
    registry.state.settings.media_controls = saved_media;
    if let Some(surf) = registry.engine.surfaces.get_mut(&SurfaceRole::OverlayNotch) {
        let notch = registry.notch.as_mut().unwrap();
        notch.media_eq.apply_media_info(
            &mut surf.scene,
            &mut registry.engine.textures,
            &registry.state.look,
            &registry.state.settings,
            saved_info,
            notch.home.choosing_place,
        );
    }
    registry.apply_notch_state(Some(session), false, now_s + 31.0);
    outcome
}

/// Invariant 11: `CheckReminderListScrolls` (`NotchWindow.SelfTest.cs:354-376`).
pub fn check_reminder_list_scrolls(
    registry: &mut WindowRegistry,
    session: &mut dyn HostSession,
    now_s: f64,
) -> Result<(), String> {
    let now_utc = Timestamp::now();
    let due = now_utc + SignedDuration::from_hours(24);
    let mut added: Vec<String> = Vec::with_capacity(8);
    {
        let notch = registry
            .notch
            .as_mut()
            .ok_or_else(|| "NotchWindow is not open".to_string())?;
        for i in 1..=8 {
            let r = notch
                .tools
                .reminders
                .add(format!("Test reminder {i}"), due + SignedDuration::from_mins(i));
            added.push(r.id.clone());
        }
    }

    let outcome = (|| -> Result<(), String> {
        {
            let mut sess_opt: Option<&mut dyn HostSession> = Some(session);
            let notch = registry.notch.as_mut().unwrap();
            notch.hovered = true;
            notch.tools.show_tool(
                &mut registry.engine,
                &mut registry.state,
                &mut notch.motion,
                &registry.platform,
                &mut *registry.sharing,
                &notch.ai_wings,
                &mut sess_opt,
                ActiveTool::Reminders,
                now_utc,
                now_s,
            );
        }
        registry.apply_notch_state(Some(session), false, now_s);

        let surf = registry
            .engine
            .surfaces
            .get_mut(&SurfaceRole::OverlayNotch)
            .ok_or_else(|| "OverlayNotch surface missing".to_string())?;
        let notch = registry.notch.as_ref().unwrap();
        surf.scene.layout(
            notch.shape.window_width as f32,
            notch.shape.window_height as f32,
            &mut registry.engine.text_engine,
        );

        let scroll_id = notch.tools.reminders_scroll;
        let expected_rows = notch.tools.reminders.items().len();
        let (row_count, content_h, viewport_h) = {
            let node = surf
                .scene
                .nodes
                .get(scroll_id)
                .ok_or_else(|| "reminders_scroll node missing".to_string())?;
            let ch = match node.kind {
                NodeKind::ScrollView(sd) => sd.content_height,
                _ => return Err("reminders_scroll is not a ScrollView".to_string()),
            };
            (node.children.len(), ch, node.layout.height)
        };
        if row_count != expected_rows || content_h <= viewport_h {
            return Err(format!(
                "Additional reminders cannot be reached by scrolling (rows {row_count}/{expected_rows}, content_h={content_h:.1}, viewport_h={viewport_h:.1})."
            ));
        }

        let _ = surf.scene.set_scroll_offset(scroll_id, 0.0, content_h);
        let offset_y = surf
            .scene
            .nodes
            .get(scroll_id)
            .and_then(|n| match n.kind {
                NodeKind::ScrollView(sd) => Some(sd.offset_y),
                _ => None,
            })
            .unwrap_or(0.0);
        if offset_y <= 0.0 {
            return Err("The reminder list would not scroll.".to_string());
        }
        Ok(())
    })();

    // Clean up test reminders and return to ActiveTool::None
    {
        let mut sess_opt: Option<&mut dyn HostSession> = Some(session);
        let notch = registry.notch.as_mut().unwrap();
        for id in &added {
            let _ = notch.tools.reminders.remove(id);
        }
        notch.tools.show_tool(
            &mut registry.engine,
            &mut registry.state,
            &mut notch.motion,
            &registry.platform,
            &mut *registry.sharing,
            &notch.ai_wings,
            &mut sess_opt,
            ActiveTool::None,
            now_utc,
            now_s,
        );
        if let Some(surf) = registry.engine.surfaces.get_mut(&SurfaceRole::OverlayNotch) {
            notch.tools.rebuild_reminder_rows(
                &mut surf.scene,
                &registry.state.look,
                now_utc,
            );
        }
    }
    registry.apply_notch_state(Some(session), false, now_s);
    outcome
}

/// Verifies `closed.png` top corners (`A == 0`) and `open.png` outer/center alpha invariants,
/// returning the `corners:` string formatted identically to `NotchWindow.SelfTest.cs:447-466`.
pub fn verify_png_corners(
    closed_png: &std::path::Path,
    open_png: &std::path::Path,
) -> Result<String, String> {
    let closed = image::ImageReader::open(closed_png)
        .map_err(|e| format!("open {}: {e}", closed_png.display()))?
        .decode()
        .map_err(|e| format!("decode {}: {e}", closed_png.display()))?
        .to_rgba8();
    let cw = closed.width();
    let ch = closed.height();
    if cw < 16 || ch < 16 {
        return Err(format!("closed.png too small: {cw}x{ch}"));
    }
    for (x, y) in [(0, 0), (cw - 1, 0), (5, 2)] {
        let px = closed.get_pixel(x, y);
        if px[3] != 0 {
            return Err(format!(
                "closed.png corner ({x},{y}) expected A=0, got A={}",
                px[3]
            ));
        }
    }

    let open = image::ImageReader::open(open_png)
        .map_err(|e| format!("open {}: {e}", open_png.display()))?
        .decode()
        .map_err(|e| format!("decode {}: {e}", open_png.display()))?
        .to_rgba8();
    let ow = open.width();
    let oh = open.height();
    if ow < 16 || oh < 16 {
        return Err(format!("open.png too small: {ow}x{oh}"));
    }
    let sample = |x: u32, y: u32| -> (u8, u8, u8, u8) {
        let p = open.get_pixel(x, y);
        (p[3], p[0], p[1], p[2])
    };
    let left = sample(5, oh / 2);
    let right = sample(ow - 6, oh / 2);
    let mid = sample(ow / 2, oh / 2);
    let top_left = sample(5, 2);

    if left.0 != 0 || right.0 != 0 || top_left.0 != 0 {
        return Err(format!(
            "open.png outer pixels expected A=0: left={left:?} right={right:?} top_left={top_left:?}"
        ));
    }
    if mid.0 == 0 {
        return Err("open.png center pixel expected A>0, got A=0".to_string());
    }

    Ok(format!(
        "(5,{})={},{},{},{} ({},{})={},{},{},{} ({},{})={},{},{},{} (5,2)={},{},{},{}",
        oh / 2,
        left.0,
        left.1,
        left.2,
        left.3,
        ow - 6,
        oh / 2,
        right.0,
        right.1,
        right.2,
        right.3,
        ow / 2,
        oh / 2,
        mid.0,
        mid.1,
        mid.2,
        mid.3,
        top_left.0,
        top_left.1,
        top_left.2,
        top_left.3
    ))
}

fn collect_node_texts(scene: &Scene, root: NodeId, out: &mut Vec<String>) {
    let mut stack = vec![root];
    while let Some(id) = stack.pop() {
        let Some(node) = scene.nodes.get(id) else {
            continue;
        };
        if let NodeKind::Text(ref td) = node.kind {
            out.push(td.text.clone());
        }
        for &child in node.children.iter().rev() {
            stack.push(child);
        }
    }
}

fn find_first_scroll_view(scene: &Scene, root: NodeId) -> Option<(NodeId, f32, f32, f32)> {
    let mut stack = vec![root];
    while let Some(id) = stack.pop() {
        let Some(node) = scene.nodes.get(id) else {
            continue;
        };
        if let NodeKind::ScrollView(sd) = node.kind {
            return Some((id, sd.content_height, node.layout.height, sd.offset_y));
        }
        for &child in node.children.iter().rev() {
            stack.push(child);
        }
    }
    None
}

/// 2.9.1 Invariant: `CheckColorPickerShortcut` + 12 Start-page tools toolbar reachability.
pub fn check_color_picker_shortcut(registry: &mut WindowRegistry) -> Result<(), String> {
    let layout = HomeLayout::read(&registry.state.settings);
    if layout.tool_order.len() != 12 {
        return Err(format!(
            "Expected 12 Start page tools, found {}",
            layout.tool_order.len()
        ));
    }
    if layout.is_hidden(HomeLayout::TOOLS) {
        return Ok(());
    }

    let expected_color =
        registry.state.settings.color_picker && !layout.is_tool_hidden(HomeLayout::COLOR_PICKER);
    let notch = registry
        .notch
        .as_ref()
        .ok_or_else(|| "NotchWindow is not open".to_string())?;
    let has_color = notch
        .tools
        .tool_buttons
        .iter()
        .any(|(k, _, _)| k == HomeLayout::COLOR_PICKER);
    if has_color != expected_color {
        return Err(
            "The toolbar color picker does not follow the start page settings.".to_string(),
        );
    }

    let surf = registry
        .engine
        .surfaces
        .get_mut(&SurfaceRole::OverlayNotch)
        .ok_or_else(|| "OverlayNotch surface missing".to_string())?;
    surf.scene.layout(
        notch.shape.window_width as f32,
        notch.shape.window_height as f32,
        &mut registry.engine.text_engine,
    );

    for (key, node_id, _) in &notch.tools.tool_buttons {
        if !is_node_effectively_visible(&surf.scene, *node_id) {
            continue;
        }
        let rect = surf
            .scene
            .nodes
            .get(*node_id)
            .map(|n| n.window_rect)
            .ok_or_else(|| format!("Toolbar button '{key}' node missing"))?;
        if rect.width <= 0.0 || rect.height <= 0.0 {
            return Err(format!("Toolbar button '{key}' has empty bounds {rect:?}"));
        }
        let cx = rect.x + rect.width * 0.5;
        let cy = rect.y + rect.height * 0.5;
        let hit = surf.scene.hit_test(cx, cy);
        if hit.is_none() {
            return Err(format!(
                "The toolbar button '{key}' at ({cx:.1}, {cy:.1}) cannot receive a click."
            ));
        }
    }
    Ok(())
}

/// 2.9.1 Invariant + Snapshots: `SnapshotAiUsageAsync` (`NotchWindow.SelfTest.cs:635-720`).
pub fn check_and_snapshot_ai_usage(
    registry: &mut WindowRegistry,
    session: &mut dyn HostSession,
    out_dir: &Path,
    now_s: f64,
    generated_pngs: &mut Vec<PathBuf>,
) -> Result<(), String> {
    let now_utc = Timestamp::now();
    let (prev_enabled, prev_snaps, prev_local) = {
        let notch = registry
            .notch
            .as_ref()
            .ok_or_else(|| "NotchWindow is not open".to_string())?;
        (
            registry.state.settings.ai_usage,
            notch.ai_wings.snapshots.clone(),
            notch.ai_wings.local_bundle.clone(),
        )
    };

    let outcome = (|| -> Result<(), String> {
        registry.state.settings.ai_usage = true;

        let antigravity_snap = AiUsageSnapshot {
            tool: AiTool::ClaudeCode,
            percent: None,
            label: String::new(),
            resets_at: None,
            tokens_in_window: 0,
            active: Vec::new(),
            is_limit: true,
            limits: vec![
                AiUsageLimit::new(8.0, Some(10080), Some(now_utc + SignedDuration::from_hours(144)))
                    .with_group("Gemini Models"),
                AiUsageLimit::new(23.0, Some(300), Some(now_utc + SignedDuration::from_hours(4)))
                    .with_group("Gemini Models"),
                AiUsageLimit::new(50.0, Some(10080), Some(now_utc + SignedDuration::from_hours(144)))
                    .with_group("Claude and GPT models"),
                AiUsageLimit::new(100.0, Some(300), Some(now_utc + SignedDuration::from_hours(4)))
                    .with_group("Claude and GPT models"),
            ],
            reported_at: None,
            is_stale: false,
            week_percent: None,
            busiest_tokens: 0,
        };
        let claude_snap = AiUsageSnapshot {
            tool: AiTool::ClaudeCode,
            percent: Some(24.0),
            label: String::new(),
            resets_at: Some(now_utc + SignedDuration::from_hours(3)),
            tokens_in_window: 1200,
            active: Vec::new(),
            is_limit: false,
            limits: Vec::new(),
            reported_at: None,
            is_stale: false,
            week_percent: None,
            busiest_tokens: 0,
        };
        let codex_snap = AiUsageSnapshot {
            tool: AiTool::Codex,
            percent: Some(15.0),
            label: String::new(),
            resets_at: Some(now_utc + SignedDuration::from_hours(72)),
            tokens_in_window: 0,
            active: vec![AiSession {
                tool: AiTool::Codex,
                project: "WinNotch".to_string(),
                step: None,
                last_active: now_utc,
            }],
            is_limit: true,
            limits: vec![AiUsageLimit::new(
                15.0,
                Some(10080),
                Some(now_utc + SignedDuration::from_hours(72)),
            )],
            reported_at: None,
            is_stale: false,
            week_percent: None,
            busiest_tokens: 0,
        };
        let local_bundle = LocalAiBundle {
            items: vec![
                LocalAiUsageSnapshot {
                    tool: LocalAiTool::ClaudeCode,
                    local_usage: None,
                    snapshot: Some(claude_snap.clone()),
                },
                LocalAiUsageSnapshot {
                    tool: LocalAiTool::Codex,
                    local_usage: None,
                    snapshot: Some(codex_snap.clone()),
                },
                LocalAiUsageSnapshot {
                    tool: LocalAiTool::Antigravity,
                    local_usage: Some(AiLocalUsage {
                        tokens: 102_200,
                        prompts: 8,
                        sessions: 7,
                    }),
                    snapshot: Some(antigravity_snap.clone()),
                },
                LocalAiUsageSnapshot {
                    tool: LocalAiTool::GeminiCli,
                    local_usage: Some(AiLocalUsage {
                        tokens: 4800,
                        prompts: 0,
                        sessions: 1,
                    }),
                    snapshot: None,
                },
                LocalAiUsageSnapshot {
                    tool: LocalAiTool::GitHubCopilot,
                    local_usage: Some(AiLocalUsage {
                        tokens: 9200,
                        prompts: 2,
                        sessions: 1,
                    }),
                    snapshot: None,
                },
                LocalAiUsageSnapshot {
                    tool: LocalAiTool::Pi,
                    local_usage: Some(AiLocalUsage {
                        tokens: 2600,
                        prompts: 1,
                        sessions: 1,
                    }),
                    snapshot: None,
                },
            ],
        };

        {
            let mut sess_opt: Option<&mut dyn HostSession> = Some(session);
            let notch = registry.notch.as_mut().unwrap();
            notch.hovered = true;
            notch.ai_wings.local_bundle = local_bundle;
            let surf = registry
                .engine
                .surfaces
                .get_mut(&SurfaceRole::OverlayNotch)
                .ok_or_else(|| "OverlayNotch surface missing".to_string())?;
            notch.ai_wings.set_snapshots(
                &mut surf.scene,
                &registry.state.look,
                &registry.state.settings,
                AiSnapshotBundle {
                    claude: Some(claude_snap),
                    codex: Some(codex_snap),
                },
            );
            notch.tools.show_tool(
                &mut registry.engine,
                &mut registry.state,
                &mut notch.motion,
                &registry.platform,
                &mut *registry.sharing,
                &notch.ai_wings,
                &mut sess_opt,
                ActiveTool::Ai,
                now_utc,
                now_s,
            );
        }
        registry.apply_notch_state(Some(session), false, now_s);
        super::freeze_for_picture(registry, now_s);
        let ai_png = out_dir.join("ai-usage.png");
        super::snapshot_notch_to_png(registry, &ai_png)?;
        generated_pngs.push(ai_png);

        let (labels, scroll_id, content_h) = {
            let notch = registry.notch.as_ref().unwrap();
            let surf = registry
                .engine
                .surfaces
                .get_mut(&SurfaceRole::OverlayNotch)
                .unwrap();
            surf.scene.layout(
                notch.shape.window_width as f32,
                notch.shape.window_height as f32,
                &mut registry.engine.text_engine,
            );
            let mut labels = Vec::new();
            collect_node_texts(&surf.scene, notch.ai_wings.ai_page_node, &mut labels);
            let (scroll_id, content_h, viewport_h, _) =
                find_first_scroll_view(&surf.scene, notch.ai_wings.ai_page_node)
                    .ok_or_else(|| "AI usage page missing ScrollView".to_string())?;
            if content_h <= viewport_h {
                return Err(format!(
                    "AI usage page must scroll when 6 providers are present (content={content_h:.1}, viewport={viewport_h:.1})"
                ));
            }
            (labels, scroll_id, content_h)
        };

        let weekly_lbl = L10n::t("Weekly limit");
        let five_hr_lbl = L10n::t("5-hour limit");
        let used_100 = L10n::format("{0:0}% used", &[L10nArg::Int(100)]);
        if !labels.iter().any(|t| t == &L10n::t("Gemini Models"))
            || !labels.iter().any(|t| t == &L10n::t("Claude and GPT models"))
            || labels
                .iter()
                .filter(|t| t.eq_ignore_ascii_case(&weekly_lbl))
                .count()
                != 3
            || labels
                .iter()
                .filter(|t| t.eq_ignore_ascii_case(&five_hr_lbl))
                .count()
                != 2
            || !labels.iter().any(|t| t == &used_100)
        {
            return Err(format!(
                "AI usage must display each reported limit group and percentage (labels={labels:?})"
            ));
        }

        let expected_gemini_tokens = format!("{} tokens · 24 h", format_thousands(4800));
        let quota_provider_tokens = format_thousands(102_200);
        if !labels.iter().any(|t| t == &expected_gemini_tokens)
            || labels.iter().any(|t| t.contains(&quota_provider_tokens))
        {
            return Err(
                "The token count belongs in the header only when quota information is unavailable."
                    .to_string(),
            );
        }

        {
            let surf = registry
                .engine
                .surfaces
                .get_mut(&SurfaceRole::OverlayNotch)
                .unwrap();
            let _ = surf.scene.set_scroll_offset(scroll_id, 0.0, content_h);
            let offset_y = surf
                .scene
                .nodes
                .get(scroll_id)
                .and_then(|n| match n.kind {
                    NodeKind::ScrollView(sd) => Some(sd.offset_y),
                    _ => None,
                })
                .unwrap_or(0.0);
            if offset_y <= 0.0 {
                return Err("The AI usage page did not scroll.".to_string());
            }
        }
        super::freeze_for_picture(registry, now_s);
        let ai_scrolled = out_dir.join("ai-usage-scrolled.png");
        super::snapshot_notch_to_png(registry, &ai_scrolled)?;
        generated_pngs.push(ai_scrolled);

        // Local-only Antigravity without live limits explains unavailable live limits
        {
            let notch = registry.notch.as_mut().unwrap();
            notch.ai_wings.local_bundle = LocalAiBundle {
                items: vec![LocalAiUsageSnapshot {
                    tool: LocalAiTool::Antigravity,
                    local_usage: Some(AiLocalUsage {
                        tokens: 102_200,
                        prompts: 8,
                        sessions: 7,
                    }),
                    snapshot: Some(AiUsageSnapshot {
                        is_limit: false,
                        limits: Vec::new(),
                        ..antigravity_snap
                    }),
                }],
            };
            let surf = registry
                .engine
                .surfaces
                .get_mut(&SurfaceRole::OverlayNotch)
                .unwrap();
            notch.ai_wings.build_ai_page(&mut surf.scene, &registry.state.look);
            let mut local_labels = Vec::new();
            collect_node_texts(&surf.scene, notch.ai_wings.ai_page_node, &mut local_labels);
            if !local_labels
                .iter()
                .any(|t| t == &L10n::t("Live limits unavailable"))
                || local_labels.iter().any(|t| t == &five_hr_lbl)
            {
                return Err(
                    "AI usage must explain unavailable live limits without drawing quota bars from token counts."
                        .to_string(),
                );
            }
        }

        Ok(())
    })();

    // Always restore AI state & ActiveTool::None
    registry.state.settings.ai_usage = prev_enabled;
    {
        let mut sess_opt: Option<&mut dyn HostSession> = Some(session);
        let notch = registry.notch.as_mut().unwrap();
        notch.ai_wings.local_bundle = prev_local;
        if let Some(surf) = registry.engine.surfaces.get_mut(&SurfaceRole::OverlayNotch) {
            notch.ai_wings.set_snapshots(
                &mut surf.scene,
                &registry.state.look,
                &registry.state.settings,
                prev_snaps,
            );
        }
        notch.tools.show_tool(
            &mut registry.engine,
            &mut registry.state,
            &mut notch.motion,
            &registry.platform,
            &mut *registry.sharing,
            &notch.ai_wings,
            &mut sess_opt,
            ActiveTool::None,
            now_utc,
            now_s,
        );
    }
    registry.apply_notch_state(Some(session), false, now_s);
    outcome
}

/// 2.9.1 Snapshots & Checks: Search tool page + 4 Calculator keypad/scientific modes.
pub fn check_and_snapshot_search_and_calculator(
    registry: &mut WindowRegistry,
    session: &mut dyn HostSession,
    out_dir: &Path,
    now_s: f64,
    generated_pngs: &mut Vec<PathBuf>,
) -> Result<(), String> {
    let now_utc = Timestamp::now();
    let prev_web_search = registry.state.settings.web_search;
    let prev_keypad = registry.state.settings.calculator_keypad;
    let prev_scientific = registry.state.settings.calculator_scientific;

    let outcome = (|| -> Result<(), String> {
        // 1. Search tool page -> search.png
        registry.state.settings.web_search = true;
        {
            let mut sess_opt: Option<&mut dyn HostSession> = Some(session);
            let notch = registry.notch.as_mut().unwrap();
            let layout = HomeLayout::read(&registry.state.settings);
            if let Some(surf) = registry.engine.surfaces.get_mut(&SurfaceRole::OverlayNotch) {
                notch.tools.rebuild_toolbar(
                    &mut surf.scene,
                    &registry.state.look,
                    &registry.state.settings,
                    &layout,
                    false,
                );
            }
            notch.hovered = true;
            notch.tools.show_tool(
                &mut registry.engine,
                &mut registry.state,
                &mut notch.motion,
                &registry.platform,
                &mut *registry.sharing,
                &notch.ai_wings,
                &mut sess_opt,
                ActiveTool::Search,
                now_utc,
                now_s,
            );
        }
        registry.apply_notch_state(Some(session), false, now_s);
        {
            let notch = registry.notch.as_ref().unwrap();
            let scene = registry.engine.scene(SurfaceRole::OverlayNotch).unwrap();
            if !is_node_effectively_visible(scene, notch.tools.search.page_node) {
                return Err("Search tool page is not visible.".to_string());
            }
        }
        super::freeze_for_picture(registry, now_s);
        let search_png = out_dir.join("search.png");
        super::snapshot_notch_to_png(registry, &search_png)?;
        generated_pngs.push(search_png);

        // 2. Calculator: typed & keypad x normal & scientific
        {
            let notch = registry.notch.as_mut().unwrap();
            let surf = registry
                .engine
                .surfaces
                .get_mut(&SurfaceRole::OverlayNotch)
                .unwrap();
            let calc_input = notch.tools.calc_input;
            let calc_hint = notch.tools.calc_hint;
            if let Some(n) = surf.scene.nodes.get_mut(calc_input)
                && let NodeKind::TextInput(ref mut ti) = n.kind
            {
                ti.text = "sqrt(2) × 3! + 15%".to_string();
                ti.caret_index = ti.text.len();
                ti.cached_layout = None;
            }
            notch
                .tools
                .on_calc_input_changed(&mut surf.scene, &registry.state.look, "sqrt(2) × 3! + 15%");
            for key in ["1", "2", "+", "3", "*"] {
                notch
                    .tools
                    .calc_extra
                    .press(&mut surf.scene, &registry.state.look, key, calc_hint);
            }
        }

        for (file_name, pad, sci) in [
            ("calculator.png", false, false),
            ("calculator-scientific.png", false, true),
            ("calculator-keypad.png", true, false),
            ("calculator-keypad-scientific.png", true, true),
        ] {
            registry.state.settings.calculator_keypad = pad;
            registry.state.settings.calculator_scientific = sci;
            {
                let mut sess_opt: Option<&mut dyn HostSession> = Some(session);
                let notch = registry.notch.as_mut().unwrap();
                if notch.tools.active_tool != ActiveTool::None {
                    notch.tools.show_tool(
                        &mut registry.engine,
                        &mut registry.state,
                        &mut notch.motion,
                        &registry.platform,
                        &mut *registry.sharing,
                        &notch.ai_wings,
                        &mut sess_opt,
                        ActiveTool::None,
                        now_utc,
                        now_s,
                    );
                }
                notch.tools.show_tool(
                    &mut registry.engine,
                    &mut registry.state,
                    &mut notch.motion,
                    &registry.platform,
                    &mut *registry.sharing,
                    &notch.ai_wings,
                    &mut sess_opt,
                    ActiveTool::Calculator,
                    now_utc,
                    now_s,
                );
            }
            registry.apply_notch_state(Some(session), false, now_s);
            {
                let notch = registry.notch.as_ref().unwrap();
                let scene = registry.engine.scene(SurfaceRole::OverlayNotch).unwrap();
                let panel_vis = is_node_effectively_visible(scene, notch.tools.calc_extra.keypad_panel);
                let sci_vis =
                    is_node_effectively_visible(scene, notch.tools.calc_extra.keypad_scientific);
                let typed_sci_vis =
                    is_node_effectively_visible(scene, notch.tools.calc_extra.typed_scientific_row);
                if panel_vis != pad || sci_vis != (pad && sci) || typed_sci_vis != (!pad && sci) {
                    return Err(format!(
                        "Calculator layout mismatch for {file_name}: keypad_panel={panel_vis}, keypad_sci={sci_vis}, typed_sci={typed_sci_vis}"
                    ));
                }
            }
            super::freeze_for_picture(registry, now_s);
            let p = out_dir.join(file_name);
            super::snapshot_notch_to_png(registry, &p)?;
            generated_pngs.push(p);
        }

        Ok(())
    })();

    // Restore settings & clear calculator state
    registry.state.settings.web_search = prev_web_search;
    registry.state.settings.calculator_keypad = prev_keypad;
    registry.state.settings.calculator_scientific = prev_scientific;
    {
        let mut sess_opt: Option<&mut dyn HostSession> = Some(session);
        let notch = registry.notch.as_mut().unwrap();
        let layout = HomeLayout::read(&registry.state.settings);
        if let Some(surf) = registry.engine.surfaces.get_mut(&SurfaceRole::OverlayNotch) {
            if let Some(n) = surf.scene.nodes.get_mut(notch.tools.calc_input)
                && let NodeKind::TextInput(ref mut ti) = n.kind
            {
                ti.text.clear();
                ti.caret_index = 0;
                ti.cached_layout = None;
            }
            let calc_hint = notch.tools.calc_hint;
            notch
                .tools
                .calc_extra
                .press(&mut surf.scene, &registry.state.look, "C", calc_hint);
            notch.tools.rebuild_toolbar(
                &mut surf.scene,
                &registry.state.look,
                &registry.state.settings,
                &layout,
                false,
            );
        }
        notch.tools.show_tool(
            &mut registry.engine,
            &mut registry.state,
            &mut notch.motion,
            &registry.platform,
            &mut *registry.sharing,
            &notch.ai_wings,
            &mut sess_opt,
            ActiveTool::None,
            now_utc,
            now_s,
        );
    }
    registry.apply_notch_state(Some(session), false, now_s);
    outcome
}

fn sync_winter_at(
    registry: &mut WindowRegistry,
    now_dt: jiff::civil::DateTime,
) {
    let settings_hide = registry.state.settings.hide_over_browsers;
    let hidden_for_fullscreen = registry
        .notch
        .as_ref()
        .is_some_and(|n| !n.selftest_mode && settings_hide && n.notify.foreground_fullscreen);
    let state = registry.state.notch_state;
    let look = registry.state.look.clone();
    let settings = &mut registry.state.settings;
    let notch = registry.notch.as_mut().unwrap();
    notch.winter.self_test_winter_now = Some(now_dt);
    let weather_kind = notch.home.weather.as_ref().map(|w| w.kind());
    let _ = notch.winter.refresh(
        settings,
        true,
        now_dt,
        state,
        notch.hot_key.window_visible,
        hidden_for_fullscreen,
        weather_kind,
    );
    if let Some(surf) = registry.engine.surfaces.get_mut(&SurfaceRole::OverlayNotch) {
        let scene = &mut surf.scene;
        notch.home.apply_winter(scene, &notch.winter);
        let ws = notch.winter.notch_scene;
        let next = holm_ui::WinterScene {
            flakes: ws.flakes,
            animate: ws.animate,
            snow_trim: ws.snow_trim,
            lights: ws.lights,
            sleigh: ws.sleigh,
            sparkle: ws.sparkle,
        };
        if notch.shape.snowfall.scene() != next {
            notch.shape.snowfall.set_scene(next);
            scene.set_visible(notch.shape.nodes.snowfall_node, next.is_visible());
            scene.mark_dirty(
                notch.shape.nodes.snowfall_node,
                holm_ui::DirtyFlags::PAINT,
            );
        }
        notch.media_eq.apply_winter_colors(
            scene,
            &look,
            notch.winter.media_uses_ice(),
            notch.winter.progress_frosted(),
        );
        notch.verity.apply_winter(
            notch.winter.verity_hat(),
            notch.winter.verity_paw_prints(),
            notch.winter.verity_snowball(),
        );
        notch.home.update_big_clock(scene, settings, now_dt);
    }
}

/// 2.9.1 Invariant + Snapshots: `SnapshotWinterAsync` + `CheckWinterSettingsAsync`.
pub fn check_and_snapshot_winter(
    registry: &mut WindowRegistry,
    session: &mut dyn HostSession,
    out_dir: &Path,
    now_s: f64,
    generated_pngs: &mut Vec<PathBuf>,
) -> Result<(), String> {
    let (
        prev_media,
        prev_media_enabled,
        prev_animations,
        prev_hovered,
        prev_verity,
        prev_closed_verity,
        prev_timer,
        prev_focumon,
        prev_focumon_enabled,
        prev_winter_hat,
        prev_winter_features,
        prev_sleigh_seen,
    ) = {
        let notch = registry
            .notch
            .as_ref()
            .ok_or_else(|| "NotchWindow is not open".to_string())?;
        (
            notch.media_eq.info.clone(),
            registry.state.settings.media_controls,
            registry.state.settings.animations,
            notch.hovered,
            registry.state.settings.show_verity,
            registry.state.settings.verity_in_closed_notch,
            notch.notify.countdown.clone(),
            notch.home.focumon.clone(),
            registry.state.settings.focumon,
            registry.state.settings.winter_sidebar_hat,
            registry.state.settings.winter_features,
            registry.state.settings.winter_sleigh_seen.clone(),
        )
    };

    let outcome = (|| -> Result<(), String> {
        let nye_dt = jiff::civil::date(2026, 12, 31).at(23, 59, 12, 0);
        registry.state.settings.winter_sidebar_hat = true;
        registry.state.settings.winter_features = Winter::DEFAULTS.bits();
        registry.state.settings.media_controls = true;
        registry.state.settings.animations = true;
        registry.state.settings.show_verity = true;

        // 1. Snow over expanded media player + frosted bar + Verity Santa hat -> snow.png
        let winter_media = Arc::new(MediaInfo {
            title: "Winter Lights".to_string(),
            is_playing: true,
            can_play_pause: true,
            can_previous: true,
            can_next: true,
            accent: Color32::from_argb(255, 78, 148, 212),
            position: SignedDuration::from_secs(64),
            duration: SignedDuration::from_secs(192),
            ..Default::default()
        });
        {
            let notch = registry.notch.as_mut().unwrap();
            let surf = registry
                .engine
                .surfaces
                .get_mut(&SurfaceRole::OverlayNotch)
                .unwrap();
            notch.media_eq.apply_media_info(
                &mut surf.scene,
                &mut registry.engine.textures,
                &registry.state.look,
                &registry.state.settings,
                Some(winter_media),
                notch.home.choosing_place,
            );
            notch.hovered = true;
        }
        registry.apply_notch_state(Some(session), false, now_s);
        sync_winter_at(registry, nye_dt);
        {
            let notch = registry.notch.as_ref().unwrap();
            let scene = registry.engine.scene(SurfaceRole::OverlayNotch).unwrap();
            let snow_vis = is_node_effectively_visible(scene, notch.shape.nodes.snowfall_node);
            let ws = notch.winter.notch_scene;
            if !snow_vis || ws.flakes == 0 || !ws.lights || !ws.snow_trim || !ws.animate {
                return Err(format!(
                    "Snow should be visible and animated over the expanded player (snow_vis={snow_vis}, ws={ws:?})."
                ));
            }
            if !notch.media_eq.progress_slider.is_frosted()
                || !notch.verity.lane.face.wears_santa_hat()
            {
                return Err(
                    "The winter player is missing its frosted bar or Verity's Santa hat."
                        .to_string(),
                );
            }
        }
        super::freeze_for_picture(registry, now_s);
        let snow_png = out_dir.join("snow.png");
        super::snapshot_notch_to_png(registry, &snow_png)?;
        generated_pngs.push(snow_png);

        // 2. Closed Verity with Santa hat & animations off -> winter-verity-compact.png
        registry.state.settings.animations = false;
        registry.state.settings.verity_in_closed_notch = true;
        registry.notch.as_mut().unwrap().hovered = false;
        registry.apply_notch_state(Some(session), false, now_s);
        sync_winter_at(registry, nye_dt);
        {
            let notch = registry.notch.as_ref().unwrap();
            if !notch.verity.compact_face.wears_santa_hat() {
                return Err("Verity should also wear the Santa hat in the closed player.".to_string());
            }
        }
        super::freeze_for_picture(registry, now_s);
        let verity_compact_png = out_dir.join("winter-verity-compact.png");
        super::snapshot_notch_to_png(registry, &verity_compact_png)?;
        generated_pngs.push(verity_compact_png);

        // 3. Winter clock with village + New Year countdown + still snowfall -> winter-clock.png
        {
            let notch = registry.notch.as_mut().unwrap();
            notch.hovered = true;
            notch.notify.countdown = Countdown::new(
                SignedDuration::from_mins(25),
                Timestamp::now(),
            )
            .ok();
            let surf = registry
                .engine
                .surfaces
                .get_mut(&SurfaceRole::OverlayNotch)
                .unwrap();
            notch.media_eq.apply_media_info(
                &mut surf.scene,
                &mut registry.engine.textures,
                &registry.state.look,
                &registry.state.settings,
                None,
                notch.home.choosing_place,
            );
            notch.home.set_clock_view(
                &mut surf.scene,
                &registry.state.settings,
                &registry.state.look,
                true,
                None,
            );
        }
        registry.apply_notch_state(Some(session), false, now_s);
        sync_winter_at(registry, nye_dt);
        {
            let notch = registry.notch.as_ref().unwrap();
            let scene = registry.engine.scene(SurfaceRole::OverlayNotch).unwrap();
            let village_vis = scene
                .nodes
                .get(notch.home.winter_village_node)
                .is_some_and(|n| n.visible);
            let cd_vis = scene
                .nodes
                .get(notch.home.winter_countdown_node)
                .is_some_and(|n| n.visible);
            if !village_vis
                || !cd_vis
                || notch.winter.countdown_text != "New Year in 00:00:48"
            {
                return Err(format!(
                    "The winter clock is missing its village/countdown (village={village_vis}, cd={cd_vis}, text={:?}).",
                    notch.winter.countdown_text
                ));
            }
            if !notch.winter.notch_scene.visible() || notch.winter.notch_scene.animate {
                return Err(
                    "Winter decorations should be still when animations are off.".to_string(),
                );
            }
        }
        super::freeze_for_picture(registry, now_s);
        let clock_png = out_dir.join("winter-clock.png");
        super::snapshot_notch_to_png(registry, &clock_png)?;
        generated_pngs.push(clock_png);

        // Close clock view before Jan 1 / Dec 24 checks
        {
            let notch = registry.notch.as_mut().unwrap();
            if let Some(surf) = registry.engine.surfaces.get_mut(&SurfaceRole::OverlayNotch) {
                notch.home.set_clock_view(
                    &mut surf.scene,
                    &registry.state.settings,
                    &registry.state.look,
                    false,
                    None,
                );
            }
            notch.home.focumon = Some(FocumonStatus {
                monster: "Emberfox".to_string(),
                image_url: None,
                phase: FocumonPhase::Focus,
                counts_down: true,
                anchor: Timestamp::now() + SignedDuration::from_mins(5),
                received: Timestamp::now(),
            });
            registry.state.settings.focumon = true;
        }

        // 4. Jan 1 midnight sparkle
        let jan1_dt = jiff::civil::date(2027, 1, 1).at(0, 0, 3, 0);
        sync_winter_at(registry, jan1_dt);
        {
            let ws = registry.notch.as_ref().unwrap().winter.notch_scene;
            if !ws.sparkle || ws.flakes != 0 {
                return Err("The new year should start with a sparkle.".to_string());
            }
        }

        // 5. Dec 24 Christmas Eve sleigh runs once
        let dec24_dt = jiff::civil::date(2026, 12, 24).at(18, 0, 0, 0);
        registry.state.settings.winter_sleigh_seen = None;
        sync_winter_at(registry, dec24_dt);
        {
            let notch = registry.notch.as_ref().unwrap();
            if notch.winter.sleigh_until.is_none()
                || registry.state.settings.winter_sleigh_seen.as_deref() != Some("2026-12-24")
            {
                return Err("The Christmas Eve sleigh didn't run.".to_string());
            }
        }
        registry.notch.as_mut().unwrap().hovered = false;
        registry.apply_notch_state(Some(session), false, now_s);
        sync_winter_at(registry, dec24_dt);
        registry.notch.as_mut().unwrap().hovered = true;
        registry.apply_notch_state(Some(session), false, now_s);
        sync_winter_at(registry, dec24_dt);
        if registry.notch.as_ref().unwrap().winter.sleigh_until.is_some() {
            return Err("The Christmas Eve sleigh ran twice.".to_string());
        }

        // 6. Beam transfer ribbon color
        {
            let notch = registry.notch.as_mut().unwrap();
            notch.winter.beam_transfer_progress = true;
            if notch.winter.task_progress_color(Color32(0xFF0A_84FF)) != WINTER_RIBBON_COLOR {
                return Err("The Beam transfer is missing its ribbon.".to_string());
            }
            notch.winter.beam_transfer_progress = false;
        }

        // 7. Winter Settings page (16 switches + independent apply) -> winter-settings.png
        registry
            .open_settings(session, Some("winter"))
            .map_err(|e| format!("Winter settings didn't open: {e}"))?;
        let winter_hub_png = out_dir.join("winter-settings.png");
        super::snapshot_hub_page(registry, session, "winter", &winter_hub_png)?;
        generated_pngs.push(winter_hub_png);

        {
            let mut hub = registry.hub.take().ok_or_else(|| "Hub missing".to_string())?;
            let winter_keys = [
                SettingKey::WinterSidebarHat,
                SettingKey::WinterFeature(WinterFeature::SNOWFALL),
                SettingKey::WinterFeature(WinterFeature::SNOW_TRIM),
                SettingKey::WinterFeature(WinterFeature::LOCAL_WEATHER),
                SettingKey::WinterFeature(WinterFeature::LIGHTS),
                SettingKey::WinterFeature(WinterFeature::VERITY_HAT),
                SettingKey::WinterFeature(WinterFeature::PAW_PRINTS),
                SettingKey::WinterFeature(WinterFeature::SNOWBALL),
                SettingKey::WinterFeature(WinterFeature::VILLAGE),
                SettingKey::WinterFeature(WinterFeature::NEW_YEAR_COUNTDOWN),
                SettingKey::WinterFeature(WinterFeature::MIDNIGHT_SPARKLE),
                SettingKey::WinterFeature(WinterFeature::SLEIGH),
                SettingKey::WinterFeature(WinterFeature::MEDIA_COLORS),
                SettingKey::WinterFeature(WinterFeature::FROSTED_PROGRESS),
                SettingKey::WinterFeature(WinterFeature::BEAM_RIBBON),
                SettingKey::WinterFeature(WinterFeature::TIMER_CANDLE),
            ];
            for k in winter_keys {
                if hub.switches.get_draft(k) != Some(true) {
                    return Err(format!("Winter switch {k:?} expected ON by default"));
                }
            }

            // Toggle Falling snow + Sidebar Santa hat + Verity hat + Lights independently
            hub.switches
                .toggle_key(SettingKey::WinterFeature(WinterFeature::SNOWFALL), false, now_s);
            hub.switches
                .toggle_key(SettingKey::WinterSidebarHat, false, now_s);
            hub.apply_changes(
                &mut registry.engine,
                &mut registry.state.settings,
                &registry.platform,
                now_s,
            );
            let wf = WinterFeature::from_bits_truncate(registry.state.settings.winter_features);
            if wf.contains(WinterFeature::SNOWFALL)
                || registry.state.settings.winter_sidebar_hat
                || !wf.contains(WinterFeature::VERITY_HAT)
            {
                return Err(
                    "The falling snow and sidebar hat switches must leave Verity's Santa hat on."
                        .to_string(),
                );
            }

            hub.switches
                .toggle_key(SettingKey::WinterFeature(WinterFeature::VERITY_HAT), false, now_s);
            hub.switches
                .toggle_key(SettingKey::WinterFeature(WinterFeature::LIGHTS), false, now_s);
            hub.apply_changes(
                &mut registry.engine,
                &mut registry.state.settings,
                &registry.platform,
                now_s,
            );
            let wf2 = WinterFeature::from_bits_truncate(registry.state.settings.winter_features);
            if wf2.contains(WinterFeature::VERITY_HAT)
                || wf2.contains(WinterFeature::LIGHTS)
                || !wf2.contains(WinterFeature::SNOW_TRIM)
            {
                return Err(
                    "Turning off Verity hat and lights should leave snow trim on.".to_string(),
                );
            }
            registry.hub = Some(hub);
        }
        registry.close_surface(session, SurfaceRole::HubWindow);

        Ok(())
    })();

    // Always restore original state
    registry.close_surface(session, SurfaceRole::HubWindow);
    registry.state.settings.winter_sidebar_hat = prev_winter_hat;
    registry.state.settings.winter_features = prev_winter_features;
    registry.state.settings.winter_sleigh_seen = prev_sleigh_seen;
    registry.state.settings.show_verity = prev_verity;
    registry.state.settings.verity_in_closed_notch = prev_closed_verity;
    registry.state.settings.focumon = prev_focumon_enabled;
    registry.state.settings.media_controls = prev_media_enabled;
    registry.state.settings.animations = prev_animations;
    {
        let notch = registry.notch.as_mut().unwrap();
        notch.winter.self_test_winter_now = None;
        notch.winter.beam_transfer_progress = false;
        notch.notify.countdown = prev_timer;
        notch.home.focumon = prev_focumon;
        notch.hovered = prev_hovered;
        if let Some(surf) = registry.engine.surfaces.get_mut(&SurfaceRole::OverlayNotch) {
            notch.home.set_clock_view(
                &mut surf.scene,
                &registry.state.settings,
                &registry.state.look,
                false,
                prev_media.as_deref(),
            );
            notch.media_eq.apply_media_info(
                &mut surf.scene,
                &mut registry.engine.textures,
                &registry.state.look,
                &registry.state.settings,
                prev_media,
                notch.home.choosing_place,
            );
        }
    }
    registry.apply_notch_state(Some(session), false, now_s);
    outcome
}

/// 2.9.1 Invariant: Verify Settings Hub pages (`language`, `totp`, `start` 12 tools, `winter`, `lock`).
pub fn check_hub_pages_291(
    registry: &mut WindowRegistry,
    session: &mut dyn HostSession,
) -> Result<(), String> {
    let outcome = (|| -> Result<(), String> {
        registry
            .open_settings(session, Some("language"))
            .map_err(|e| format!("open_settings(language) failed: {e}"))?;
        if registry
            .hub
            .as_ref()
            .and_then(|h| h.language_page.as_ref())
            .is_none()
        {
            return Err("Settings Language page controller missing.".to_string());
        }

        registry
            .open_settings(session, Some("totp"))
            .map_err(|e| format!("open_settings(totp) failed: {e}"))?;
        if registry
            .hub
            .as_ref()
            .and_then(|h| h.totp_page.as_ref())
            .is_none()
        {
            return Err("Settings Authenticator (TOTP) page controller missing.".to_string());
        }

        registry
            .open_settings(session, Some("start"))
            .map_err(|e| format!("open_settings(start) failed: {e}"))?;
        if registry
            .hub
            .as_ref()
            .and_then(|h| h.start_page.as_ref())
            .is_none()
            || HomeLayout::USUAL_TOOLS.len() != 12
        {
            return Err("Settings Start page missing or tool count != 12.".to_string());
        }

        registry
            .open_settings(session, Some("lock"))
            .map_err(|e| format!("open_settings(lock) failed: {e}"))?;
        if registry
            .hub
            .as_ref()
            .and_then(|h| h.lock_page.as_ref())
            .is_none()
        {
            return Err("Settings Lock page controller missing.".to_string());
        }
        Ok(())
    })();
    registry.close_surface(session, SurfaceRole::HubWindow);
    outcome
}

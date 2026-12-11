//! Cross-OS `HOLM_SELFTEST` runner (`Holm.App/NotchWindow.SelfTest.cs` parity).

pub mod invariants;

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::atomic::{AtomicU64, Ordering};

use holm_core::notify::Messengers;
use holm_core::settings::AppSettings;
use holm_core::tools::verity::{VerityMood, VerityRoam};
use holm_ui::display_list::{Brush, Color32, Rect};
use holm_ui::{
    BASE_WIDTH, DirtyFlags, ImageNodeData, NodeKind, Scene, SurfaceRole, TextureFilter, TextureId,
    UpdateBadge, VectorNodeData, VerityCue, VerityFace, ai_launcher_png,
};
use taffy::prelude::*;

use crate::host::HostEventLoop;
use crate::state::{ActiveTool, timers};
use crate::windows::WindowRegistry;
use crate::windows::notch::media_eq::fit_icon_vector_path;

/// Messenger logo SVG paths from Simple Icons (CC0), matching `Holm.App/NotchWindow.Messages.cs:363-368`.
const MESSENGER_MARKS: &[(&str, &str)] = &[
    (
        "discord",
        "M20.317 4.3698a19.7913 19.7913 0 0 0 -4.8851-1.5152.0741.0741 0 0 0 -.0785.0371c-.211.3753-.4447.8648-.6083 1.2495-1.8447-.2762-3.68-.2762-5.4868 0-.1636-.3933-.4058-.8742-.6177-1.2495a.077.077 0 0 0 -.0785-.037 19.7363 19.7363 0 0 0 -4.8852 1.515.0699.0699 0 0 0 -.0321.0277C.5334 9.0458-.319 13.5799.0992 18.0578a.0824.0824 0 0 0 .0312.0561c2.0528 1.5076 4.0413 2.4228 5.9929 3.0294a.0777.077 0 0 0 .0842-.0276c.4616-.6304.8731-1.2952 1.226-1.9942a.076.076 0 0 0 -.0416-.1057c-.6528-.2476-1.2743-.5495-1.8722-.8923a.077.077 0 0 1 -.0076-.1277c.1258-.0943.2517-.1923.3718-.2914a.0743.0743 0 0 1 .0776-.0105c3.9278 1.7933 8.18 1.7933 12.0614 0a.0739.0739 0 0 1 .0785.0095c.1202.099.246.1981.3728.2924a.077.077 0 0 1 -.0066.1276 12.2986 12.2986 0 0 1 -1.873.8914.0766.0766 0 0 0 -.0407.1067c.3604.698.7719 1.3628 1.225 1.9932a.076.076 0 0 0 .0842.0286c1.961-.6067 3.9495-1.5219 6.0023-3.0294a.077.077 0 0 0 .0313-.0552c.5004-5.177-.8382-9.6739-3.5485-13.6604a.061.061 0 0 0 -.0312-.0286zM8.02 15.3312c-1.1825 0-2.1569-1.0857-2.1569-2.419 0-1.3332.9555-2.4189 2.157-2.4189 1.2108 0 2.1757 1.0952 2.1568 2.419 0 1.3332-.9555 2.4189-2.1569 2.4189zm7.9748 0c-1.1825 0-2.1569-1.0857-2.1569-2.419 0-1.3332.9554-2.4189 2.1569-2.4189 1.2108 0 2.1757 1.0952 2.1568 2.419 0 1.3332-.946 2.4189-2.1568 2.4189Z",
    ),
    (
        "whatsapp",
        "M17.472 14.382c-.297-.149-1.758-.867-2.03-.967-.273-.099-.471-.148-.67.15-.197.297-.767.966-.94 1.164-.173.199-.347.223-.644.075-.297-.15-1.255-.463-2.39-1.475-.883-.788-1.48-1.761-1.653-2.059-.173-.297-.018-.458.13-.606.134-.133.298-.347.446-.52.149-.174.198-.298.298-.497.099-.198.05-.371-.025-.52-.075-.149-.669-1.612-.916-2.207-.242-.579-.487-.5-.669-.51-.173-.008-.371-.01-.57-.01-.198 0-.52.074-.792.372-.272.297-1.04 1.016-1.04 2.479 0 1.462 1.065 2.875 1.213 3.074.149.198 2.096 3.2 5.077 4.487.709.306 1.262.489 1.694.625.712.227 1.36.195 1.871.118.571-.085 1.758-.719 2.006-1.413.248-.694.248-1.289.173-1.413-.074-.124-.272-.198-.57-.347m-5.421 7.403h-.004a9.87 9.87 0 01-5.031-1.378l-.361-.214-3.741.982.998-3.648-.235-.374a9.86 9.86 0 01-1.51-5.26c.001-5.45 4.436-9.884 9.888-9.884 2.64 0 5.122 1.03 6.988 2.898a9.825 9.825 0 012.893 6.994c-.003 5.45-4.437 9.884-9.885 9.884m8.413-18.297A11.815 11.815 0 0012.05 0C5.495 0 .16 5.335.157 11.892c0 2.096.547 4.142 1.588 5.945L.057 24l6.305-1.654a11.882 11.882 0 005.683 1.448h.005c6.554 0 11.89-5.335 11.893-11.893a11.821 11.821 0 00-3.48-8.413Z",
    ),
    (
        "outlook",
        "M7.88 12.04q0 .45-.11.87-.1.41-.33.74-.22.33-.58.52-.37.2-.87.2t-.85-.2q-.35-.21-.57-.55-.22-.33-.33-.75-.1-.42-.1-.86t.1-.87q.1-.43.34-.76.22-.34.59-.54.36-.2.87-.2t.86.2q.35.21.57.55.22.34.31.77.1.43.1.88zM24 12v9.38q0 .46-.33.8-.33.32-.8.32H7.13q-.46 0-.8-.33-.32-.33-.32-.8V18H1q-.41 0-.7-.3-.3-.29-.3-.7V7q0-.41.3-.7Q.58 6 1 6h6.5V2.55q0-.44.3-.75.3-.3.75-.3h12.9q.44 0 .75.3.3.3.3.75V10.85l1.24.72h.01q.1.07.18.18.07.12.07.25zm-6-8.25v3h3v-3zm0 4.5v3h3v-3zm0 4.5v1.83l3.05-1.83zm-5.25-9v3h3.75v-3zm0 4.5v3h3.75v-3zm0 4.5v2.03l2.41 1.5 1.34-.8v-2.73zM9 3.75V6h2l.13.01.12.04v-2.3zM5.98 15.98q.9 0 1.6-.3.7-.32 1.19-.86.48-.55.73-1.28.25-.74.25-1.61 0-.83-.25-1.55-.24-.71-.71-1.24t-1.15-.83q-.68-.3-1.55-.3-.92 0-1.64.3-.71.3-1.2.85-.5.54-.75 1.3-.25.74-.25 1.63 0 .85.26 1.56.26.72.74 1.23.48.52 1.17.81.69.3 1.56.3zM7.5 21h12.39L12 16.08V17q0 .41-.3.7-.29.3-.7.3H7.5zm15-.13v-7.24l-5.9 3.54Z",
    ),
    (
        "telegram",
        "M11.944 0A12 12 0 0 0 0 12a12 12 0 0 0 12 12 12 12 0 0 0 12-12A12 12 0 0 0 12 0a12 12 0 0 0-.056 0zm4.962 7.224c.1-.002.321.023.465.14a.506.506 0 0 1 .171.325c.016.093.036.306.02.472-.18 1.898-.962 6.502-1.36 8.627-.168.9-.499 1.201-.82 1.23-.696.065-1.225-.46-1.9-.902-1.056-.693-1.653-1.124-2.678-1.8-1.185-.78-.417-1.21.258-1.91.177-.184 3.247-2.977 3.307-3.23.007-.032.014-.15-.056-.212s-.174-.041-.249-.024c-.106.024-1.793 1.14-5.061 3.345-.48.33-.913.49-1.302.48-.428-.008-1.252-.241-1.865-.44-.752-.245-1.349-.374-1.297-.789.027-.216.325-.437.893-.663 3.498-1.524 5.83-2.529 6.998-3.014 3.332-1.386 4.025-1.627 4.476-1.635z",
    ),
    (
        "signal",
        "m9.12.35.27 1.09a10.845 10.845 0 0 0-3.015 1.248l-.578-.964A11.955 11.955 0 0 1 9.12.35zm5.76 0-.27 1.09a10.845 10.845 0 0 1 3.015 1.248l.581-.964A11.955 11.955 0 0 0 14.88.35zM1.725 5.797A11.955 11.955 0 0 0 .351 9.119l1.09.27A10.845 10.845 0 0 1 2.69 6.374zm-.6 6.202a10.856 10.856 0 0 1 .122-1.63l-1.112-.168a12.043 12.043 0 0 0 0 3.596l1.112-.169A10.856 10.856 0 0 1 1.125 12zm17.078 10.275-.578-.964a10.845 10.845 0 0 1-3.011 1.247l.27 1.091a11.955 11.955 0 0 0 3.319-1.374zM22.875 12a10.856 10.856 0 0 1-.122 1.63l1.112.168a12.043 12.043 0 0 0 0-3.596l-1.112.169a10.856 10.856 0 0 1 .122 1.63zm.774 2.88-1.09-.27a10.845 10.845 0 0 1-1.248 3.015l.964.581a11.955 11.955 0 0 0 1.374-3.326zm-10.02 7.875a10.952 10.952 0 0 1-3.258 0l-.17 1.112a12.043 12.043 0 0 0 3.597 0zm7.125-4.303a10.914 10.914 0 0 1-2.304 2.302l.668.906a12.019 12.019 0 0 0 2.542-2.535zM18.45 3.245a10.914 10.914 0 0 1 2.304 2.304l.906-.675a12.019 12.019 0 0 0-2.535-2.535zM3.246 5.549A10.914 10.914 0 0 1 5.55 3.245l-.675-.906A12.019 12.019 0 0 0 2.34 4.874zm19.029.248-.964.577a10.845 10.845 0 0 1 1.247 3.011l1.091-.27a11.955 11.955 0 0 0-1.374-3.318zM10.371 1.246a10.952 10.952 0 0 1 3.258 0L13.8.134a12.043 12.043 0 0 0-3.597 0zM3.823 21.957 1.5 22.5l.542-2.323-1.095-.257-.542 2.323a1.125 1.125 0 0 0 1.352 1.352l2.321-.532zm-2.642-3.041 1.095.255.375-1.61a10.828 10.828 0 0 1-1.21-2.952l-1.09.27a11.91 11.91 0 0 0 1.106 2.852zm5.25 2.437-1.61.375.255 1.095 1.185-.275a11.91 11.91 0 0 0 2.851 1.106l.27-1.091a10.828 10.828 0 0 1-2.943-1.217zM12 2.25a9.75 9.75 0 0 0-8.25 14.938l-.938 4 4-.938A9.75 9.75 0 1 0 12 2.25z",
    ),
    (
        "slack",
        "M5.042 15.165a2.528 2.528 0 0 1-2.52 2.523A2.528 2.528 0 0 1 0 15.165a2.527 2.527 0 0 1 2.522-2.52h2.52v2.52zM6.313 15.165a2.527 2.527 0 0 1 2.521-2.52 2.527 2.527 0 0 1 2.521 2.52v6.313A2.528 2.528 0 0 1 8.834 24a2.528 2.528 0 0 1-2.521-2.522v-6.313zM8.834 5.042a2.528 2.528 0 0 1-2.521-2.52A2.528 2.528 0 0 1 8.834 0a2.528 2.528 0 0 1 2.521 2.522v2.52H8.834zM8.834 6.313a2.528 2.528 0 0 1 2.521 2.521 2.528 2.528 0 0 1-2.521 2.521H2.522A2.528 2.528 0 0 1 0 8.834a2.528 2.528 0 0 1 2.522-2.521h6.312zM18.956 8.834a2.528 2.528 0 0 1 2.522-2.521A2.528 2.528 0 0 1 24 8.834a2.528 2.528 0 0 1-2.522 2.521h-2.522V8.834zM17.688 8.834a2.528 2.528 0 0 1-2.523 2.521 2.527 2.527 0 0 1-2.52-2.521V2.522A2.527 2.527 0 0 1 15.165 0a2.528 2.528 0 0 1 2.523 2.522v6.312zM15.165 18.956a2.528 2.528 0 0 1 2.523 2.522A2.528 2.528 0 0 1 15.165 24a2.527 2.527 0 0 1-2.52-2.522v-2.522h2.52zM15.165 17.688a2.527 2.527 0 0 1-2.52-2.523 2.526 2.526 0 0 1 2.52-2.52h6.313A2.527 2.527 0 0 1 24 15.165a2.528 2.528 0 0 1-2.522 2.523h-6.313z",
    ),
];

const AI_PRESET_KEYS: &[&str] = &[
    "claude",
    "gemini",
    "chatgpt",
    "copilot",
    "github-copilot",
];

#[derive(Debug, Clone)]
pub struct SelfTestReport {
    pub report_text: String,
    pub report_path: PathBuf,
    pub generated_pngs: Vec<PathBuf>,
}

/// Runs the full `HOLM_SELFTEST` suite, returning `ExitCode::SUCCESS` or `ExitCode::FAILURE`.
pub fn run(
    ev_loop: &mut HostEventLoop,
    registry: &mut WindowRegistry,
    out_dir: &Path,
    hub_page: Option<&str>,
) -> ExitCode {
    match run_with_result(ev_loop, registry, out_dir, hub_page) {
        Ok(report) => {
            println!("{}", report.report_text);
            ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!("Self-test failed: {err}");
            ExitCode::FAILURE
        }
    }
}

/// Executes all 11 invariants, generates all PNGs + `report.txt`, and returns the structured report.
pub fn run_with_result(
    ev_loop: &mut HostEventLoop,
    registry: &mut WindowRegistry,
    out_dir: &Path,
    hub_page: Option<&str>,
) -> Result<SelfTestReport, String> {
    AppSettings::set_read_only(true);
    registry.selftest_mode = true;
    registry.gif_cache.set_offline(true);
    std::fs::create_dir_all(out_dir)
        .map_err(|e| format!("Failed to create {}: {e}", out_dir.display()))?;

    registry
        .open_notch(ev_loop.session_mut())
        .map_err(|e| format!("open_notch failed: {e}"))?;
    if let Some(ref mut notch) = registry.notch {
        notch.selftest_mode = true;
    }

    let mut t = ev_loop.now_s();
    let mut generated_pngs = Vec::new();
    if std::env::var("HOLM_SELFTEST_WINTER_ONLY").as_deref() == Ok("1") {
        {
            let notch = registry.notch.as_mut().unwrap();
            notch.hovered = true;
        }
        registry.apply_notch_state(Some(ev_loop.session_mut()), false, t);
        invariants::check_and_snapshot_winter(
            registry,
            ev_loop.session_mut(),
            out_dir,
            t,
            &mut generated_pngs,
        )?;
        let report_text = "Winter checks passed.".to_string();
        let report_path = out_dir.join("report.txt");
        std::fs::write(&report_path, format!("{report_text}\n"))
            .map_err(|e| format!("write {}: {e}", report_path.display()))?;
        return Ok(SelfTestReport {
            report_text,
            report_path,
            generated_pngs,
        });
    }

    // Closed notch state + Invariant 1
    {
        let notch = registry.notch.as_mut().unwrap();
        notch.hovered = false;
        notch.expanded_request = false;
    }
    registry.apply_notch_state(Some(ev_loop.session_mut()), false, t);
    invariants::check_closed_notch_visibility(registry)?;
    freeze_for_picture(registry, t);
    let closed_path = out_dir.join("closed.png");
    snapshot_notch_to_png(registry, &closed_path)?;
    generated_pngs.push(closed_path.clone());

    // 3x icon & sprite strips + Invariants 2, 3, 4
    let badges_path = out_dir.join("notification-badges.png");
    snapshot_notification_badges(registry, &badges_path)?;
    generated_pngs.push(badges_path);

    invariants::check_notification_restart()?;
    invariants::check_media_button_alignment()?;
    invariants::check_phone_actions_fit(registry, ev_loop.session_mut(), t)?;

    let ai_icons_path = out_dir.join("ai-launcher-icons.png");
    snapshot_ai_launcher_icons(registry, &ai_icons_path)?;
    generated_pngs.push(ai_icons_path);

    let verity_strip_path = out_dir.join("verity.png");
    snapshot_verity_poses(registry, &verity_strip_path)?;
    generated_pngs.push(verity_strip_path);

    let verity_moves_path = out_dir.join("verity-moves.png");
    snapshot_verity_moves(registry, &verity_moves_path)?;
    generated_pngs.push(verity_moves_path);

    // Animated open sampling (records opening frame timestamps for report.txt)
    let mut motion_frames: Vec<f64> = Vec::new();
    {
        let notch = registry.notch.as_mut().unwrap();
        notch.hovered = true;
    }
    registry.apply_notch_state(Some(ev_loop.session_mut()), true, t);
    for _ in 0..240 {
        let running = registry
            .notch
            .as_ref()
            .is_some_and(|n| n.motion.motion_running);
        if !running && !registry.engine.motion.any_spring_active() {
            break;
        }
        t += 1.0 / 60.0;
        motion_frames.push(t);
        let step = registry.engine.step_motion(1.0 / 60.0, t);
        let mut sess_dyn: Option<&mut dyn crate::host::HostSession> = Some(ev_loop.session_mut());
        let notch = registry.notch.as_mut().unwrap();
        notch.step_frame(
            &mut registry.engine,
            &mut registry.state,
            &registry.platform,
            &mut *registry.sharing,
            &mut sess_dyn,
            registry.dev_top,
            &step,
            t,
        );
    }

    // Settle open state + Invariant 5 + open.png
    {
        let notch = registry.notch.as_mut().unwrap();
        notch.hovered = true;
    }
    registry.apply_notch_state(Some(ev_loop.session_mut()), false, t);
    invariants::check_open_notch_visibility(registry)?;
    freeze_for_picture(registry, t);
    let open_path = out_dir.join("open.png");
    snapshot_notch_to_png(registry, &open_path)?;
    generated_pngs.push(open_path.clone());
    invariants::check_color_picker_shortcut(registry)?;

    // Invariants 6, 7, 8, 9
    invariants::check_weather_location_while_playing(registry, ev_loop.session_mut(), t)?;
    invariants::check_expanded_volume_feedback(registry, ev_loop.session_mut(), t)?;
    invariants::check_wide_spring_frame(registry, ev_loop.session_mut(), t)?;
    t += 5.0;
    invariants::check_opening_content_steady(registry, ev_loop.session_mut(), t)?;
    t += 5.0;

    // Invariant 10: Verity placement (without & with music) -> verity-open.png & verity-open-music.png
    invariants::check_verity_placement(registry, ev_loop.session_mut(), t, |reg, file_name| {
        freeze_for_picture(reg, t);
        let p = out_dir.join(file_name);
        snapshot_notch_to_png(reg, &p)?;
        generated_pngs.push(p);
        Ok(())
    })?;
    t += 35.0;

    // Invariant 11: Reminder list scrolls
    invariants::check_reminder_list_scrolls(registry, ev_loop.session_mut(), t)?;

    // AI usage wing, list/scroll, unavailable placeholder -> ai-usage.png
    invariants::check_and_snapshot_ai_usage(
        registry,
        ev_loop.session_mut(),
        out_dir,
        t,
        &mut generated_pngs,
    )?;
    t += 15.0;

    // Beam tool page -> beam.png
    {
        let now_utc = jiff::Timestamp::now();
        let mut sess_dyn: Option<&mut dyn crate::host::HostSession> = Some(ev_loop.session_mut());
        let notch = registry.notch.as_mut().unwrap();
        notch.hovered = true;
        notch.tools.show_tool(
            &mut registry.engine,
            &mut registry.state,
            &mut notch.motion,
            &registry.platform,
            &mut *registry.sharing,
            &notch.ai_wings,
            &mut sess_dyn,
            ActiveTool::Beam,
            now_utc,
            t,
        );
    }
    registry.apply_notch_state(Some(ev_loop.session_mut()), false, t);
    freeze_for_picture(registry, t);
    let beam_path = out_dir.join("beam.png");
    snapshot_notch_to_png(registry, &beam_path)?;
    generated_pngs.push(beam_path);
    {
        let now_utc = jiff::Timestamp::now();
        let mut sess_dyn: Option<&mut dyn crate::host::HostSession> = Some(ev_loop.session_mut());
        let notch = registry.notch.as_mut().unwrap();
        notch.tools.show_tool(
            &mut registry.engine,
            &mut registry.state,
            &mut notch.motion,
            &registry.platform,
            &mut *registry.sharing,
            &notch.ai_wings,
            &mut sess_dyn,
            ActiveTool::None,
            now_utc,
            t,
        );
    }
    registry.apply_notch_state(Some(ev_loop.session_mut()), false, t);

    // Search page + Calculator 4-mode keypad/scientific -> search.png, calculator.png, calculator-keypad.png
    invariants::check_and_snapshot_search_and_calculator(
        registry,
        ev_loop.session_mut(),
        out_dir,
        t,
        &mut generated_pngs,
    )?;
    t += 15.0;

    // Winter / December seasonal mode & Hub settings toggles -> snow.png, winter-clock.png, winter-settings.png
    invariants::check_and_snapshot_winter(
        registry,
        ev_loop.session_mut(),
        out_dir,
        t,
        &mut generated_pngs,
    )?;

    // 2.9.1 Hub pages (language, totp, start 12-tool layout, lock)
    invariants::check_hub_pages_291(registry, ev_loop.session_mut())?;

    // Optional hub.png (`HOLM_SELFTEST_HUB=<page>`)
    if let Some(page) = hub_page.map(str::trim).filter(|s| !s.is_empty()) {
        let hub_path = out_dir.join("hub.png");
        snapshot_hub_page(registry, ev_loop.session_mut(), page, &hub_path)?;
        generated_pngs.push(hub_path);
    }

    // Signed-out account/profile hub shell -> account.png
    let account_path = out_dir.join("account.png");
    snapshot_hub_page(registry, ev_loop.session_mut(), "account", &account_path)?;
    generated_pngs.push(account_path);
    registry.close_surface(ev_loop.session_mut(), SurfaceRole::HubWindow);

    // Validate corner alphas & build report.txt
    let corners = invariants::verify_png_corners(&closed_path, &open_path)?;
    let report_text = format_report(registry, ev_loop, &motion_frames, &corners)?;
    let report_path = out_dir.join("report.txt");
    std::fs::write(&report_path, format!("{report_text}\n"))
        .map_err(|e| format!("write {}: {e}", report_path.display()))?;

    Ok(SelfTestReport {
        report_text,
        report_path,
        generated_pngs,
    })
}

/// Applies deterministic clock/date/volume state before taking a snapshot (`NotchWindow.SelfTest.cs:492-506`).
pub fn freeze_for_picture(registry: &mut WindowRegistry, now_s: f64) {
    registry
        .engine
        .motion
        .set_timer_enabled(timers::TIMER_MINUTE, false, now_s);
    let Some(ref mut notch) = registry.notch else {
        return;
    };
    let big_node = notch.home.clock_big_node;
    notch
        .motion
        .stop_node_tween(&mut registry.engine, big_node, "roll");
    notch
        .motion
        .stop_node_tween(&mut registry.engine, big_node, "roll-fade");

    let accent = notch.media_eq.current_accent(&registry.state.look);
    let Some(surf) = registry.engine.surfaces.get_mut(&SurfaceRole::OverlayNotch) else {
        return;
    };
    let scene = &mut surf.scene;
    if let Some(n) = scene.nodes.get_mut(big_node) {
        n.transform.translate = [0.0, 0.0];
        n.transform.scale = [1.0, 1.0];
        n.transform.opacity = 1.0;
        scene.mark_dirty(big_node, DirtyFlags::TRANSFORM | DirtyFlags::PAINT);
    }
    if let Ok(mut c) = notch.home.idle_clock_ctrl.lock() {
        c.text = "09:41".to_string();
    }
    if let Ok(mut c) = notch.home.clock_big_ctrl.lock() {
        c.text = "09:41".to_string();
    }
    scene.mark_dirty(notch.home.idle_clock_node, DirtyFlags::LAYOUT | DirtyFlags::PAINT);
    scene.mark_dirty(big_node, DirtyFlags::LAYOUT | DirtyFlags::PAINT);
    scene.set_text(notch.home.date_text, "Monday, November 16");
    scene.set_text(notch.home.media_clock_time, "09:41");
    scene.set_text(notch.home.media_clock_date, "Mon, Nov 16");

    notch.home.on_volume_changed(
        scene,
        &registry.state.look,
        0.5,
        false,
        accent,
    );
    if let Some(n) = scene.nodes.get_mut(notch.home.vol_slider_node) {
        n.transform.opacity = 1.0;
    }
    if let Some(n) = scene.nodes.get_mut(notch.home.expanded_view)
        && n.visible
    {
        n.transform.opacity = 1.0;
        n.transform.scale = [1.0, 1.0];
        n.transform.translate = [0.0, 0.0];
    }
}

/// Renders the `OverlayNotch` scene at Scale `2.0` (`560 x needed_window_height`, `1120px` wide).
pub fn snapshot_notch_to_png(registry: &mut WindowRegistry, out_path: &Path) -> Result<(), String> {
    let notch = registry
        .notch
        .as_ref()
        .ok_or_else(|| "NotchWindow is not open".to_string())?;
    let logical_w = BASE_WIDTH as u32;
    let logical_h = notch
        .shape
        .needed_window_height(
            notch.last_resolved.height,
            notch.last_resolved.scale,
            None,
        )
        .round()
        .max(1.0) as u32;

    let mut scene = {
        let surf = registry
            .engine
            .surfaces
            .get_mut(&SurfaceRole::OverlayNotch)
            .ok_or_else(|| "OverlayNotch surface missing".to_string())?;
        std::mem::replace(&mut surf.scene, Scene::new())
    };
    let png_res = registry
        .engine
        .render_offscreen_png(&mut scene, logical_w, logical_h, 2.0);
    if let Some(surf) = registry.engine.surfaces.get_mut(&SurfaceRole::OverlayNotch) {
        surf.scene = scene;
    }
    let bytes = png_res.map_err(|e| format!("render_offscreen_png {}: {e}", out_path.display()))?;
    std::fs::write(out_path, bytes)
        .map_err(|e| format!("write {}: {e}", out_path.display()))?;
    Ok(())
}

fn snapshot_notification_badges(
    registry: &mut WindowRegistry,
    out_path: &Path,
) -> Result<(), String> {
    let mut scene = Scene::new();
    let strip = scene.add_node(
        scene.root,
        Style {
            flex_direction: FlexDirection::Row,
            align_items: AlignItems::CENTER,
            gap: Size {
                width: length(4.0),
                height: length(0.0),
            },
            size: Size {
                width: length(236.0),
                height: length(20.0),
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

    for m in Messengers::all() {
        let tile = scene.add_node(
            strip,
            Style {
                size: Size {
                    width: length(20.0),
                    height: length(20.0),
                },
                align_items: AlignItems::CENTER,
                justify_content: JustifyContent::CENTER,
                ..Default::default()
            },
            NodeKind::Container {
                bg: Some(Brush::Solid(Color32(m.color))),
                border: None,
                radii: [20.0 * 0.28; 4],
                shadow: None,
            },
        );
        if let Some((_, svg_d)) = MESSENGER_MARKS.iter().find(|(k, _)| *k == m.key) {
            scene.add_node(
                tile,
                Style {
                    size: Size {
                        width: length(12.0),
                        height: length(12.0),
                    },
                    ..Default::default()
                },
                NodeKind::Vector(Box::new(VectorNodeData {
                    path: fit_icon_vector_path(svg_d, 12.0, 12.0),
                    fill: Some(Brush::Solid(Color32::WHITE)),
                    even_odd: false,
                    stroke: None,
                    glow: None,
                })),
            );
        }
    }

    // 1 plain UpdateBadge + 3 UpdateBadges with progress 0%, 50%, 100%
    let mut badges = vec![UpdateBadge::new(20.0)];
    for pct in [0.0, 50.0, 100.0] {
        let mut b = UpdateBadge::new(20.0);
        b.set_progress(pct);
        badges.push(b);
    }
    for b in badges {
        scene.add_node(
            strip,
            Style {
                size: Size {
                    width: length(20.0),
                    height: length(20.0),
                },
                ..Default::default()
            },
            NodeKind::Custom(Box::new(b)),
        );
    }

    let bytes = registry
        .engine
        .render_offscreen_png(&mut scene, 236, 20, 3.0)
        .map_err(|e| format!("render notification-badges.png: {e}"))?;
    std::fs::write(out_path, bytes).map_err(|e| format!("write {}: {e}", out_path.display()))
}

fn snapshot_ai_launcher_icons(
    registry: &mut WindowRegistry,
    out_path: &Path,
) -> Result<(), String> {
    static NEXT_AI_TEX: AtomicU64 = AtomicU64::new(0x5A11_0001);
    let mut scene = Scene::new();
    let strip = scene.add_node(
        scene.root,
        Style {
            flex_direction: FlexDirection::Row,
            align_items: AlignItems::CENTER,
            gap: Size {
                width: length(4.0),
                height: length(0.0),
            },
            size: Size {
                width: length(116.0),
                height: length(20.0),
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

    let mut uploaded: Vec<TextureId> = Vec::new();
    for key in AI_PRESET_KEYS {
        let bytes = ai_launcher_png(key)
            .ok_or_else(|| format!("missing embedded AI launcher PNG for `{key}`"))?;
        let img = image::load_from_memory(bytes)
            .map_err(|e| format!("decode AI PNG `{key}`: {e}"))?
            .to_rgba8();
        let (w, h) = img.dimensions();
        let tid = TextureId(NEXT_AI_TEX.fetch_add(1, Ordering::Relaxed));
        registry
            .engine
            .textures
            .insert_rgba_straight(tid, w, h, img.as_raw());
        uploaded.push(tid);

        let tile = scene.add_node(
            strip,
            Style {
                size: Size {
                    width: length(20.0),
                    height: length(20.0),
                },
                align_items: AlignItems::CENTER,
                justify_content: JustifyContent::CENTER,
                ..Default::default()
            },
            NodeKind::Container {
                bg: Some(Brush::Solid(Color32::WHITE)),
                border: None,
                radii: [20.0 * 0.28; 4],
                shadow: None,
            },
        );
        scene.add_node(
            tile,
            Style {
                size: Size {
                    width: length(20.0 * 0.76),
                    height: length(20.0 * 0.76),
                },
                ..Default::default()
            },
            NodeKind::Image(ImageNodeData {
                texture: tid,
                intrinsic_size: [w as f32, h as f32],
                uv: Rect::new(0.0, 0.0, 1.0, 1.0),
                tint: Color32::WHITE,
                filter: TextureFilter::Linear,
                radii: [0.0; 4],
            }),
        );
    }

    let res = registry
        .engine
        .render_offscreen_png(&mut scene, 116, 20, 3.0);
    for tid in uploaded {
        registry.engine.textures.remove(tid);
    }
    let png = res.map_err(|e| format!("render ai-launcher-icons.png: {e}"))?;
    std::fs::write(out_path, png).map_err(|e| format!("write {}: {e}", out_path.display()))
}

fn snapshot_verity_poses(registry: &mut WindowRegistry, out_path: &Path) -> Result<(), String> {
    let mut scene = Scene::new();
    let strip = scene.add_node(
        scene.root,
        Style {
            flex_direction: FlexDirection::Row,
            align_items: AlignItems::FLEX_END,
            gap: Size {
                width: length(8.0),
                height: length(0.0),
            },
            size: Size {
                width: length(678.0),
                height: length(96.0),
            },
            ..Default::default()
        },
        NodeKind::Container {
            bg: Some(Brush::Solid(Color32::BLACK)),
            border: None,
            radii: [0.0; 4],
            shadow: None,
        },
    );

    let specs = [
        (16.0_f32, VerityMood::Awake, VerityCue::None, false),
        (30.0, VerityMood::Awake, VerityCue::None, false),
        (96.0, VerityMood::Awake, VerityCue::None, false),
        (96.0, VerityMood::Asleep, VerityCue::None, false),
        (96.0, VerityMood::Hungry, VerityCue::None, false),
        (96.0, VerityMood::Awake, VerityCue::Surprised, false),
        (96.0, VerityMood::Awake, VerityCue::Cheer, false),
        (96.0, VerityMood::Awake, VerityCue::None, true),
    ];
    for (size, mood, cue, chewing) in specs {
        let face = VerityFace::new(Color32::WHITE);
        face.set_mood(mood, 10.0);
        face.set_chewing(chewing);
        if cue != VerityCue::None {
            face.express(cue, 10.0);
        }
        scene.add_node(
            strip,
            Style {
                size: Size {
                    width: length(size),
                    height: length(size),
                },
                ..Default::default()
            },
            NodeKind::Custom(Box::new(face)),
        );
    }

    let bytes = registry
        .engine
        .render_offscreen_png(&mut scene, 678, 96, 3.0)
        .map_err(|e| format!("render verity.png: {e}"))?;
    std::fs::write(out_path, bytes).map_err(|e| format!("write {}: {e}", out_path.display()))
}

fn snapshot_verity_moves(registry: &mut WindowRegistry, out_path: &Path) -> Result<(), String> {
    let mut scene = Scene::new();
    let strip = scene.add_node(
        scene.root,
        Style {
            flex_direction: FlexDirection::Row,
            align_items: AlignItems::FLEX_START,
            size: Size {
                width: length(612.0),
                height: length(64.0),
            },
            ..Default::default()
        },
        NodeKind::Container {
            bg: Some(Brush::Solid(Color32::BLACK)),
            border: None,
            radii: [0.0; 4],
            shadow: None,
        },
    );

    let mut roam = VerityRoam::with_seed(480.0, 30.0, 4, None);
    roam.jump();
    for frame in 0..36 {
        for _ in 0..3 {
            roam.step(1.0 / 30.0, VerityMood::Awake);
        }
        if frame % 2 == 1 {
            continue;
        }
        let face = VerityFace::new(Color32::WHITE);
        face.pose(roam.squash(), roam.angle(), roam.gaze());
        let lift = roam.lift() as f32;
        scene.add_node(
            strip,
            Style {
                size: Size {
                    width: length(30.0),
                    height: length(30.0),
                },
                margin: taffy::Rect {
                    left: length(2.0),
                    top: length((34.0 - lift).max(0.0)),
                    right: length(2.0),
                    bottom: length(lift.max(0.0)),
                },
                ..Default::default()
            },
            NodeKind::Custom(Box::new(face)),
        );
    }

    let bytes = registry
        .engine
        .render_offscreen_png(&mut scene, 612, 64, 3.0)
        .map_err(|e| format!("render verity-moves.png: {e}"))?;
    std::fs::write(out_path, bytes).map_err(|e| format!("write {}: {e}", out_path.display()))
}

pub(crate) fn snapshot_hub_page(
    registry: &mut WindowRegistry,
    session: &mut dyn crate::host::HostSession,
    page: &str,
    out_path: &Path,
) -> Result<(), String> {
    registry
        .open_settings(session, Some(page))
        .map_err(|e| format!("open_settings({page}) failed: {e}"))?;

    let (w, h, mut scene) = {
        let surf = registry
            .engine
            .surfaces
            .get_mut(&SurfaceRole::HubWindow)
            .ok_or_else(|| "HubWindow surface missing".to_string())?;
        (
            surf.width.max(1),
            surf.height.max(1),
            std::mem::replace(&mut surf.scene, Scene::new()),
        )
    };
    let png_res = registry.engine.render_offscreen_png(&mut scene, w, h, 1.0);
    if let Some(surf) = registry.engine.surfaces.get_mut(&SurfaceRole::HubWindow) {
        surf.scene = scene;
    }
    let bytes = png_res.map_err(|e| format!("render hub `{page}`: {e}"))?;
    std::fs::write(out_path, bytes).map_err(|e| format!("write {}: {e}", out_path.display()))
}

fn describe_motion_frames(frames: &[f64]) -> String {
    if frames.len() < 2 {
        return "opening frame callbacks: no sample".to_string();
    }
    let total_s = (frames[frames.len() - 1] - frames[0]).max(1e-6);
    let fps = (frames.len() - 1) as f64 / total_s;
    let mut intervals: Vec<f64> = frames
        .windows(2)
        .map(|w| (w[1] - w[0]) * 1000.0)
        .collect();
    intervals.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let idx = (((intervals.len() as f64) * 0.9).ceil() as usize)
        .saturating_sub(1)
        .min(intervals.len() - 1);
    let p90 = intervals[idx];
    format!(
        "opening frame callbacks: {fps:.1}/s, 90th percentile interval {p90:.1} ms ({} frames)",
        frames.len()
    )
}

fn format_report(
    registry: &mut WindowRegistry,
    ev_loop: &HostEventLoop,
    motion_frames: &[f64],
    corners: &str,
) -> Result<String, String> {
    let notch = registry
        .notch
        .as_ref()
        .ok_or_else(|| "NotchWindow is not open".to_string())?;
    let vol_line = match registry.platform.audio.try_get_volume() {
        Some((lvl, muted)) => {
            if muted {
                format!("{lvl:.2} muted")
            } else {
                format!("{lvl:.2}")
            }
        }
        None => "none".to_string(),
    };
    let meter_line = if registry.platform.audio.meter_working() {
        "follows the sound"
    } else {
        "bounces"
    };
    let power = registry.platform.power.read();
    let battery_line = if power.has_battery {
        if power.on_ac {
            format!("{} %, plugged in", power.percent)
        } else {
            format!("{} %", power.percent)
        }
    } else {
        "none".to_string()
    };
    let media_line = match notch.media_eq.info.as_deref() {
        Some(info) if !info.title.is_empty() => format!("{} ({})", info.title, info.app),
        _ => "nothing playing".to_string(),
    };
    let (win_w, win_h, root_rect, island_rect) = {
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
        let rr = surf
            .scene
            .nodes
            .get(notch.shape.nodes.root)
            .map(|n| n.window_rect)
            .unwrap_or_default();
        let ir = surf
            .scene
            .nodes
            .get(notch.shape.nodes.island)
            .map(|n| n.window_rect)
            .unwrap_or_default();
        (
            notch.shape.window_width,
            notch.shape.window_height,
            rr,
            ir,
        )
    };

    Ok(format!(
        "system: {} ({})\n\
         backend: {:?}\n\
         scaling: {}\n\
         {}\n\
         volume: {}\n\
         meter: {}\n\
         battery: {}\n\
         media: {}\n\
         state: {:?}, shape {} x {}\n\
         window: {:.1} x {:.1}, root at {:.1},{:.1}, island {:.1},{:.1} {:.1}x{:.1}\n\
         corners: {}",
        std::env::consts::OS,
        std::env::consts::ARCH,
        ev_loop.backend_kind(),
        notch.shape.render_scale,
        describe_motion_frames(motion_frames),
        vol_line,
        meter_line,
        battery_line,
        media_line,
        registry.state.notch_state,
        notch.last_resolved.width,
        notch.last_resolved.height,
        win_w,
        win_h,
        root_rect.x,
        root_rect.y,
        island_rect.x,
        island_rect.y,
        island_rect.width,
        island_rect.height,
        corners,
    ))
}

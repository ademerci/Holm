//! Updates in the notch (`NotchWindow.Updates.cs`): a look at GitHub's latest release 20 s after
//! start and every two hours, a pop-out when one is out (a click installs it), and the row in the
//! open notch that installs it or, with its close button, hides it until the next version.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use holm_core::settings::AppSettings;
use holm_core::updates::UpdateRelease;
use holm_core::updates::pe_check::VersionTuple;
use holm_platform::PlatformServices;
use holm_ui::display_list::{DisplayList, Rect};
use holm_ui::text::TextEngine;
use holm_ui::{
    Color32, CursorKind, CustomControl, Look, MotionScheduler, NodeId, NodeKind, NotchButton,
    NotchButtonContent, Scene, TextNodeData, UpdateBadge,
};
use taffy::prelude::*;

use super::notify_center::NotifyAction;
use super::{NotchCommand, NotchWindow};
use crate::l10n::L10n;
use crate::state::timers;
use crate::state::{AppState, SharingHooks};
use crate::windows::notch::ai_wings::wire_notch_button;
use crate::windows::settings::updates_page::UpdateFlow;

/// The card that says a new version is out.
pub const TASK_UPDATE: &str = "holm-update";
const FIRST_LOOK_S: f64 = 20.0;
const EVERY_S: f64 = 2.0 * 3600.0;
const DOWNLOAD_GLYPH: char = '\u{E896}';

pub struct NotchUpdates {
    pub flow: UpdateFlow,
    /// The version the pop-out already told about.
    notified: Option<VersionTuple>,
    /// The version whose row was closed; a newer one shows again.
    pub dismissed: Option<VersionTuple>,
    /// The notch started the install: a refusal or failure pops out its reason.
    tell_outcome: bool,
}

impl Default for NotchUpdates {
    fn default() -> Self {
        Self {
            flow: UpdateFlow::new(None),
            notified: None,
            dismissed: None,
            tell_outcome: false,
        }
    }
}

/// `Version.ToString(3)`: "2.11.0".
pub fn short_version(v: &VersionTuple) -> String {
    format!("{}.{}.{}", v.major, v.minor, v.build)
}

/// What the row and the pop-out say under the title.
pub fn click_hint() -> &'static str {
    if UpdateFlow::installs_itself() {
        "Click to update and restart Holm"
    } else {
        "Click to get it"
    }
}

/// The release the notch shows (`HasUpdateNotification`): not the dismissed one, unless it installs.
pub fn shown_release(flow: &UpdateFlow, dismissed: Option<VersionTuple>) -> Option<UpdateRelease> {
    flow.available_update
        .clone()
        .filter(|r| flow.installing || Some(r.version) != dismissed)
}

impl NotchWindow {
    /// `StartUpdates` / `SetAutomaticUpdateChecks`: the first look 20 s from now, never in the
    /// self-test.
    pub fn start_update_checks(&self, motion: &mut MotionScheduler, settings: &AppSettings, now_s: f64) {
        if settings.check_for_updates_automatically && !self.selftest_mode {
            motion.set_timer(timers::TIMER_UPDATE_2H, FIRST_LOOK_S, false, now_s);
        } else {
            motion.set_timer_enabled(timers::TIMER_UPDATE_2H, false, now_s);
        }
    }

    /// The update timer fired: look again, then every two hours.
    pub(super) fn on_update_timer(&mut self, motion: &mut MotionScheduler, settings: &AppSettings, now_s: f64) {
        motion.set_timer(timers::TIMER_UPDATE_2H, EVERY_S, true, now_s);
        if settings.check_for_updates_automatically && !self.selftest_mode {
            self.updates.flow.spawn_check_as(
                false,
                self.runtime_handle.as_ref(),
                Arc::clone(&self.dispatcher),
            );
        }
    }

    /// The Hub's own check found (or no longer finds) a release.
    pub fn set_available_update(&mut self, release: Option<UpdateRelease>) {
        if !self.updates.flow.installing {
            self.updates.flow.available_update = release;
        }
        self.sync_update_notification();
    }

    /// What a check or the download brought this frame. True when the notch must be laid out again.
    pub(super) fn step_updates(
        &mut self,
        state: &AppState,
        sharing: &dyn SharingHooks,
        now_s: f64,
        motion: &mut MotionScheduler,
    ) -> bool {
        let news = self.updates.flow.drain();
        if !news.any {
            return false;
        }
        self.sync_update_notification();
        if news.installed {
            self.pending_commands.push(NotchCommand::Quit);
        } else if news.checked {
            self.notify_available_update(state, sharing, now_s, motion);
        } else if !self.updates.flow.installing && std::mem::take(&mut self.updates.tell_outcome) {
            self.tell_update_status(now_s, motion);
        }
        true
    }

    fn sync_update_notification(&mut self) {
        let flow = &self.updates.flow;
        self.notify.available_update = shown_release(flow, self.updates.dismissed);
        self.notify.update_install = flow
            .installing
            .then(|| (flow.update_percent, flow.status_message.clone().unwrap_or_default()));
    }

    /// `NotifyAvailableUpdate`: the pop-out, once per version, while nothing else is going on.
    fn notify_available_update(
        &mut self,
        state: &AppState,
        sharing: &dyn SharingHooks,
        now_s: f64,
        motion: &mut MotionScheduler,
    ) {
        let Some(release) = self.notify.available_update.clone() else {
            return;
        };
        if self.updates.notified == Some(release.version)
            || state.inputs.hidden_for_fullscreen
            || self.hot_key.hidden_by_choice(&state.settings)
            || self.hovered
            || self.expanded_request
            || sharing.has_active_share()
            || self.notify.is_task_active()
            || self.notify.is_peek_active(now_s)
            || self.updates.flow.installing
        {
            return;
        }
        self.updates.notified = Some(release.version);
        let title = L10n::format_str("Holm {0} is available", &[&short_version(&release.version)]);
        self.notify.show_task_card(
            TASK_UPDATE,
            &title,
            click_hint(),
            Some("Update"),
            None,
            None,
            None,
            None,
            None,
            Some(DOWNLOAD_GLYPH),
            Some(8.0),
            now_s,
            motion,
            Arc::new(|_, _| {}),
        );
    }

    /// The pop-out's button: update.
    pub(super) fn update_task_button(
        &mut self,
        idx: usize,
        platform: &PlatformServices,
        sharing: &dyn SharingHooks,
        now_s: f64,
        motion: &mut MotionScheduler,
    ) -> bool {
        if self.notify.active_task_tag() != Some(TASK_UPDATE) {
            return false;
        }
        self.notify.hide_task_with_motion(now_s, motion);
        if idx == 0 {
            self.install_update(platform, sharing, now_s, motion);
        }
        true
    }

    /// `InstallUpdateAsync` from the notch: download and restart (Windows) or the release page.
    pub(super) fn install_update(
        &mut self,
        platform: &PlatformServices,
        sharing: &dyn SharingHooks,
        now_s: f64,
        motion: &mut MotionScheduler,
    ) {
        let task = self.notify.is_task_active();
        let shares = sharing.has_active_share();
        if let Some(release) = self.updates.flow.try_begin_install(shares, shares, task, platform) {
            self.updates.dismissed = None;
            self.updates.tell_outcome = true;
            self.updates.flow.spawn_install(
                release,
                self.runtime_handle.as_ref(),
                Arc::clone(&self.dispatcher),
            );
        }
        self.sync_update_notification();
        if !self.updates.flow.installing {
            self.tell_update_status(now_s, motion);
        }
    }

    /// The row's close button: hidden until a newer version comes.
    pub(super) fn dismiss_update(&mut self) {
        if let Some(release) = &self.updates.flow.available_update {
            self.updates.dismissed = Some(release.version);
        }
        if self.notify.active_task_tag() == Some(TASK_UPDATE) {
            self.notify.hide_task();
        }
        self.sync_update_notification();
    }

    fn tell_update_status(&mut self, now_s: f64, motion: &mut MotionScheduler) {
        if let Some(status) = self.updates.flow.status_message.clone() {
            self.notify.show_peek(&status, "", 8.0, now_s, motion);
        }
    }
}

/// Paints its button only while the pointer is over the row (`DismissibleNotification`).
#[derive(Clone)]
struct RevealOnHover {
    button: NotchButton,
    shown: Arc<AtomicBool>,
    painted: Arc<AtomicBool>,
}

impl CustomControl for RevealOnHover {
    fn measure(
        &self,
        known: taffy::Size<Option<f32>>,
        available: taffy::Size<AvailableSpace>,
        text: &mut TextEngine,
    ) -> taffy::Size<f32> {
        self.button.measure(known, available, text)
    }

    fn paint(&self, bounds: Rect, list: &mut DisplayList, text: &mut TextEngine) {
        let shown = self.shown.load(Ordering::Acquire);
        self.painted.store(shown, Ordering::Release);
        if shown {
            self.button.paint(bounds, list, text);
        }
    }

    fn needs_frames(&self) -> bool {
        self.button.needs_frames()
            || self.shown.load(Ordering::Acquire) != self.painted.load(Ordering::Acquire)
    }
}

/// The update's row in the open notch (`AddUpdateNotification`): its logo, "Holm X is available"
/// and what to do; a click installs, the close button that shows on hover hides it. Returns the
/// status line, which follows the download.
pub fn add_update_row(
    scene: &mut Scene,
    parent: NodeId,
    look: &Look,
    release: &UpdateRelease,
    status: Option<&str>,
    actions: &Arc<std::sync::Mutex<Vec<NotifyAction>>>,
) -> NodeId {
    let push = |acts: &Arc<std::sync::Mutex<Vec<NotifyAction>>>, a: NotifyAction| {
        acts.lock().unwrap_or_else(|p| p.into_inner()).push(a);
    };
    let row = scene.add_node(
        parent,
        Style {
            flex_direction: FlexDirection::Row,
            align_items: AlignItems::CENTER,
            size: Size {
                width: percent(1.0),
                height: auto(),
            },
            min_size: Size {
                width: auto(),
                height: length(34.0),
            },
            gap: Size {
                width: length(10.0),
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
    scene.add_node(
        row,
        Style {
            size: Size {
                width: length(28.0),
                height: length(28.0),
            },
            flex_shrink: 0.0,
            ..Default::default()
        },
        NodeKind::Custom(Box::new(UpdateBadge::new(28.0))),
    );
    let texts = scene.add_node(
        row,
        Style {
            flex_direction: FlexDirection::Column,
            flex_grow: 1.0,
            flex_shrink: 1.0,
            min_size: Size {
                width: length(0.0),
                height: auto(),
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
    let line = |size: f32, weight: u16, color: Color32| holm_ui::text::TextStyle {
        font_family: look.font_key().to_string(),
        font_size: size,
        weight,
        color,
        max_lines: Some(1),
        trimming: holm_ui::text::TextTrimming::CharacterEllipsis,
        ..Default::default()
    };
    scene.add_node(
        texts,
        Style::default(),
        NodeKind::Text(Box::new(TextNodeData::new(
            L10n::format_str("Holm {0} is available", &[&short_version(&release.version)]),
            line(13.0, 600, look.ink),
        ))),
    );
    let status_node = scene.add_node(
        texts,
        Style::default(),
        NodeKind::Text(Box::new(TextNodeData::new(
            status.unwrap_or(click_hint()),
            line(12.0, 400, look.dim_notch),
        ))),
    );

    let close = NotchButton::default_round(look, NotchButtonContent::Icon('\u{E711}', 10.0));
    close.set_ink(look.dim_notch);
    let shown = Arc::new(AtomicBool::new(false));
    let (acts, shown_c) = (Arc::clone(actions), Arc::clone(&shown));
    close.set_on_click(Some(Arc::new(move || {
        if shown_c.load(Ordering::Acquire) {
            push(&acts, NotifyAction::DismissUpdate);
        }
    })));
    let close_node = scene.add_node(
        row,
        Style {
            size: Size {
                width: length(26.0),
                height: length(26.0),
            },
            flex_shrink: 0.0,
            ..Default::default()
        },
        NodeKind::Custom(Box::new(RevealOnHover {
            button: close.clone(),
            shown: Arc::clone(&shown),
            painted: Arc::new(AtomicBool::new(false)),
        })),
    );
    wire_notch_button(scene, close_node, &close);
    // Its click is the button's own: the row underneath must not install.
    if let Some(n) = scene.nodes.get_mut(close_node) {
        n.handlers.on_click = Some(Arc::new(|_, ev| ev.handled = true));
    }
    scene.set_tooltip(close_node, Some("Dismiss notification"));

    let (enter, exit, acts) = (Arc::clone(&shown), shown, Arc::clone(actions));
    if let Some(n) = scene.nodes.get_mut(row) {
        n.cursor = CursorKind::Pointer;
        n.handlers.on_pointer_enter = Some(Arc::new(move |_| enter.store(true, Ordering::Release)));
        n.handlers.on_pointer_exit = Some(Arc::new(move |_| exit.store(false, Ordering::Release)));
        n.handlers.on_click = Some(Arc::new(move |_, ev| {
            ev.handled = true;
            push(&acts, NotifyAction::InstallUpdate);
        }));
    }
    scene.set_tooltip(row, Some("Update and restart Holm"));
    status_node
}

#[cfg(test)]
mod tests {
    use super::*;

    fn release(minor: u32) -> UpdateRelease {
        UpdateRelease {
            version: VersionTuple::new(2, minor, 0, 0),
            tag: format!("v2.{minor}.0"),
            release_url: "https://example.invalid/release".into(),
            download_url: "https://example.invalid/Holm.zip".into(),
            size: 1,
            sha256: "0".repeat(64),
        }
    }

    #[test]
    fn a_dismissed_version_hides_until_a_newer_one_or_its_install() {
        let mut flow = UpdateFlow::new(Some(release(11)));
        let dismissed = Some(VersionTuple::new(2, 11, 0, 0));
        assert!(shown_release(&flow, None).is_some());
        assert!(shown_release(&flow, dismissed).is_none());
        flow.installing = true;
        assert!(shown_release(&flow, dismissed).is_some());
        flow.installing = false;
        flow.available_update = Some(release(12));
        assert!(shown_release(&flow, dismissed).is_some());
        assert_eq!(short_version(&release(12).version), "2.12.0");
    }
}

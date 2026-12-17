//! AI usage closed-notch wings (`UsageRing(18)`), `OpenFromAiRing`, `LimitBar` AI page,
//! `AiUsageReader`/`ClaudeLimits` background worker, and status-bar AI launcher button.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use holm_core::settings::AppSettings;
use holm_core::system::ai_usage::{AiUsageLimit, AiUsageSnapshot, LocalAiTool};
use holm_platform::{IdentityPlatform, UiDispatcher};
use holm_ui::display_list::{Brush, Color32, DisplayList, Rect};
use holm_ui::text::{TextStyle, TextTrimming};
use holm_ui::{
    AMPLE_COLOR, CustomControl, DirtyFlags, Look, MotionScheduler, NodeId, NodeKind, NotchButton,
    NotchButtonContent, PointerButton, Scene, ScrollData, TextEngine, TextureFilter, TextureId,
    TextureStore, UiEngine, UsageRing, ai_launcher_png,
};
use image::ImageReader;
use jiff::SignedDuration;
use taffy::prelude::*;

use crate::state::{AI_WING_WIDTH, NotchState, timers};
use crate::windows::notch::ai_usage::{
    LocalAiBundle, LocalAiMarkIcon, LocalAiReaderSet, format_local_tokens_summary,
    local_ai_tool_name, ordered_limit_groups,
};
use crate::l10n::{L10n, L10nArg};
use crate::windows::notch::language::tr;
use crate::windows::notch::motion::NotchMotion;

#[derive(Debug, Clone, Default)]
pub struct AiSnapshotBundle {
    pub claude: Option<AiUsageSnapshot>,
    pub codex: Option<AiUsageSnapshot>,
}

impl AiSnapshotBundle {
    pub fn as_vec(&self) -> Vec<AiUsageSnapshot> {
        let mut out = Vec::with_capacity(2);
        if let Some(ref c) = self.claude {
            out.push(c.clone());
        }
        if let Some(ref x) = self.codex {
            out.push(x.clone());
        }
        out
    }

    pub fn is_empty(&self) -> bool {
        self.claude.is_none() && self.codex.is_none()
    }
}

/// Manages left/right AI wings in the closed notch, background `AiUsageReader`/`ClaudeLimits`,
/// and the inline AI Usage page (`NotchWindow.AiUsage.cs` + `NotchWindow.Ai.cs`).
pub struct AiWingsController {
    pub left_wing_node: NodeId,
    pub right_wing_node: NodeId,
    pub left_ring: UsageRing,
    pub right_ring: UsageRing,
    pub left_pct_node: NodeId,
    pub right_pct_node: NodeId,
    pub ai_page_node: NodeId,
    pub launcher_btn_node: NodeId,
    pub launcher_btn: NotchButton,
    pub launcher_clicked: Arc<AtomicBool>,
    pub snapshots: AiSnapshotBundle,
    pub local_bundle: LocalAiBundle,
    pub ai_left_active: bool,
    pub ai_right_active: bool,
    pub ai_ring_hot: bool,
    wing_hot_atomic: Arc<AtomicBool>,
    wing_click_atomic: Arc<AtomicBool>,
    pub pending_refresh: Arc<Mutex<Option<AiSnapshotBundle>>>,
    pub pending_local_refresh: Arc<Mutex<Option<LocalAiBundle>>>,
    pub claude_dir: PathBuf,
    pub codex_dir: PathBuf,
    pub home_dir_path: PathBuf,
    pub launcher_tex: Option<(String, TextureId)>,
    refreshing: Arc<AtomicBool>,
    /// Kept between refreshes, so the logs are read on from where they stopped and the live
    /// limits keep their five-minute floor. Taken out while a refresh runs.
    reader_set: Arc<Mutex<Option<LocalAiReaderSet>>>,
}

impl AiWingsController {
    pub fn build(
        scene: &mut Scene,
        island_content: NodeId,
        ai_page_node: NodeId,
        status_sound_panel: NodeId,
        look: &Look,
    ) -> Self {
        let left_ring = UsageRing::new(18.0, look.ink);
        let right_ring = UsageRing::new(18.0, look.ink);
        let wing_hot_atomic = Arc::new(AtomicBool::new(false));
        let wing_click_atomic = Arc::new(AtomicBool::new(false));

        let build_wing = |scene: &mut Scene, ring: &UsageRing, is_left: bool| -> (NodeId, NodeId) {
            let margin = if is_left {
                taffy::Rect {
                    left: length(10.0),
                    top: length(0.0),
                    right: length(0.0),
                    bottom: length(0.0),
                }
            } else {
                taffy::Rect {
                    left: length(0.0),
                    top: length(0.0),
                    right: length(10.0),
                    bottom: length(0.0),
                }
            };
            let wing = scene.add_node(
                island_content,
                Style {
                    position: Position::Absolute,
                    inset: taffy::Rect {
                        left: if is_left { length(0.0) } else { auto() },
                        right: if is_left { auto() } else { length(0.0) },
                        top: length(0.0),
                        bottom: length(0.0),
                    },
                    size: Size {
                        width: auto(),
                        height: percent(1.0),
                    },
                    flex_direction: FlexDirection::Row,
                    align_items: AlignItems::CENTER,
                    margin,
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
            if let Some(n) = scene.nodes.get_mut(wing) {
                n.transform.opacity = 0.0;
                n.hit_test_visible = false;
            }

            let ring_node = scene.add_node(
                wing,
                Style {
                    size: Size {
                        width: length(18.0),
                        height: length(18.0),
                    },
                    margin: taffy::Rect {
                        left: length(0.0),
                        top: length(0.0),
                        right: length(5.0),
                        bottom: length(0.0),
                    },
                    flex_shrink: 0.0,
                    ..Default::default()
                },
                NodeKind::Custom(Box::new(ring.clone())),
            );
            if let Some(n) = scene.nodes.get_mut(ring_node) {
                n.handlers.transparent_to_hit = true;
            }

            let pct = scene.add_node(
                wing,
                Style::default(),
                NodeKind::Text(Box::new(holm_ui::TextNodeData::new(
                    "–",
                    TextStyle {
                        font_family: look.font_key().to_string(),
                        font_size: 11.0,
                        weight: 600,
                        color: look.ink,
                        ..TextStyle::default()
                    },
                ))),
            );
            if let Some(n) = scene.nodes.get_mut(pct) {
                n.handlers.transparent_to_hit = true;
            }

            (wing, pct)
        };

        let (left_wing_node, left_pct_node) = build_wing(scene, &left_ring, true);
        let (right_wing_node, right_pct_node) = build_wing(scene, &right_ring, false);

        for node in [left_wing_node, right_wing_node] {
            let h_enter = Arc::clone(&wing_hot_atomic);
            let h_exit = Arc::clone(&wing_hot_atomic);
            let h_down = Arc::clone(&wing_hot_atomic);
            let c_click = Arc::clone(&wing_click_atomic);
            if let Some(n) = scene.nodes.get_mut(node) {
                n.handlers.on_pointer_enter = Some(Arc::new(move |_| {
                    h_enter.store(true, Ordering::Release);
                }));
                n.handlers.on_pointer_exit = Some(Arc::new(move |_| {
                    h_exit.store(false, Ordering::Release);
                }));
                n.handlers.on_pointer_down = Some(Arc::new(move |_, ev| {
                    if ev.button == Some(PointerButton::Left) {
                        h_down.store(true, Ordering::Release);
                        c_click.store(true, Ordering::Release);
                        ev.handled = true;
                    }
                }));
            }
        }

        let launcher_btn =
            NotchButton::default_round(look, NotchButtonContent::Icon('\u{E9D9}', 14.0));
        let launcher_clicked = Arc::new(AtomicBool::new(false));
        let lc = Arc::clone(&launcher_clicked);
        launcher_btn.set_on_click(Some(Arc::new(move || {
            lc.store(true, Ordering::Release);
        })));
        let launcher_btn_node = scene.add_node(
            status_sound_panel,
            Style {
                size: Size {
                    width: length(28.0),
                    height: length(28.0),
                },
                margin: taffy::Rect {
                    left: length(6.0),
                    top: length(0.0),
                    right: length(0.0),
                    bottom: length(0.0),
                },
                flex_shrink: 0.0,
                display: Display::None,
                ..Default::default()
            },
            NodeKind::Custom(Box::new(launcher_btn.clone())),
        );
        wire_notch_button(scene, launcher_btn_node, &launcher_btn);

        let ctrl = Self {
            left_wing_node,
            right_wing_node,
            left_ring,
            right_ring,
            left_pct_node,
            right_pct_node,
            ai_page_node,
            launcher_btn_node,
            launcher_btn,
            launcher_clicked,
            snapshots: AiSnapshotBundle::default(),
            local_bundle: LocalAiBundle::default(),
            ai_left_active: false,
            ai_right_active: false,
            ai_ring_hot: false,
            wing_hot_atomic,
            wing_click_atomic,
            pending_refresh: Arc::new(Mutex::new(None)),
            pending_local_refresh: Arc::new(Mutex::new(None)),
            claude_dir: default_claude_dir(),
            codex_dir: default_codex_dir(),
            home_dir_path: home_dir(),
            launcher_tex: None,
            refreshing: Arc::new(AtomicBool::new(false)),
            reader_set: Arc::new(Mutex::new(None)),
        };
        ctrl.build_ai_page(scene, look);
        ctrl
    }

    pub fn is_wing_hot(&self) -> bool {
        self.ai_ring_hot || self.wing_hot_atomic.load(Ordering::Acquire)
    }

    pub fn clear_wing_hot(&mut self) {
        self.ai_ring_hot = false;
        self.wing_hot_atomic.store(false, Ordering::Release);
    }

    pub fn take_wing_click(&self) -> bool {
        self.wing_click_atomic.swap(false, Ordering::AcqRel)
    }

    pub fn take_launcher_click(&self) -> bool {
        self.launcher_clicked.swap(false, Ordering::AcqRel)
    }

    pub fn set_snapshots(
        &mut self,
        scene: &mut Scene,
        look: &Look,
        settings: &AppSettings,
        bundle: AiSnapshotBundle,
    ) {
        self.snapshots = bundle;
        self.sync_wing_widgets(scene, look, settings.animations);
        self.build_ai_page(scene, look);
    }

    /// A refresh finished and waits for `drain_pending`.
    pub fn has_pending(&self) -> bool {
        self.pending_refresh.lock().unwrap_or_else(|e| e.into_inner()).is_some()
            || self.pending_local_refresh.lock().unwrap_or_else(|e| e.into_inner()).is_some()
    }

    pub fn drain_pending(&mut self, scene: &mut Scene, look: &Look, settings: &AppSettings) -> bool {
        let next_bundle = self
            .pending_refresh
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
        let next_local = self
            .pending_local_refresh
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
        let mut changed = false;
        if let Some(lb) = next_local {
            self.local_bundle = lb;
            changed = true;
        }
        if let Some(bundle) = next_bundle {
            self.set_snapshots(scene, look, settings, bundle);
            changed = true;
        } else if changed {
            self.build_ai_page(scene, look);
        }
        changed
    }

    /// The tools that get a ring in the closed notch, at most two: Claude, then Codex, then Cursor
    /// once it reports a percentage (`NotchWindow.RingTools`).
    pub fn ringed(&self) -> Vec<(LocalAiTool, &AiUsageSnapshot)> {
        let cursor = self
            .local_bundle
            .items
            .iter()
            .find(|i| i.tool == LocalAiTool::Cursor)
            .and_then(|i| i.snapshot.as_ref())
            .filter(|s| s.percent.is_some());
        [
            (LocalAiTool::ClaudeCode, self.snapshots.claude.as_ref()),
            (LocalAiTool::Codex, self.snapshots.codex.as_ref()),
            (LocalAiTool::Cursor, cursor),
        ]
        .into_iter()
        .filter_map(|(tool, snap)| Some((tool, snap?)))
        .take(2)
        .collect()
    }

    pub fn sync_wing_widgets(&self, scene: &mut Scene, look: &Look, animations: bool) {
        let ringed = self.ringed();
        let left_snap = (ringed.len() > 1).then(|| ringed[0]);
        let right_snap = ringed.last().copied();
        let show = |ring: &UsageRing, (tool, snap): (LocalAiTool, &AiUsageSnapshot)| {
            ring.update_limits(
                tool,
                snap.percent,
                &snap.limits,
                snap.is_stale,
                !snap.active.is_empty(),
                animations,
            );
        };
        if let Some(pair) = left_snap {
            let snap = pair.1;
            show(&self.left_ring, pair);
            let txt = format_pct(snap.percent);
            scene.set_text(self.left_pct_node, txt);
            set_text_color(
                scene,
                self.left_pct_node,
                if snap.is_stale {
                    look.dim_notch
                } else {
                    look.ink
                },
            );
            scene.mark_dirty(self.left_wing_node, DirtyFlags::PAINT);
        }
        if let Some(pair) = right_snap {
            let snap = pair.1;
            show(&self.right_ring, pair);
            let txt = format_pct(snap.percent);
            scene.set_text(self.right_pct_node, txt);
            set_text_color(
                scene,
                self.right_pct_node,
                if snap.is_stale {
                    look.dim_notch
                } else {
                    look.ink
                },
            );
            scene.mark_dirty(self.right_wing_node, DirtyFlags::PAINT);
        }
    }

    /// Computes AI wing placement & fades wings in/out (`NotchWindow.AiUsage.cs:238-257`).
    #[allow(clippy::too_many_arguments)]
    pub fn place(
        &mut self,
        engine: &mut UiEngine,
        motion: &mut NotchMotion,
        settings: &AppSettings,
        state: NotchState,
        mini: bool,
        hidden_for_fullscreen: bool,
        animate: bool,
        now_s: f64,
    ) -> (bool, bool, f64) {
        let ringed = self.ringed().len();
        let ai_on = settings.ai_usage
            && settings.ai_rings
            && !mini
            && !hidden_for_fullscreen
            && ringed > 0
            && matches!(
                state,
                NotchState::Idle
                    | NotchState::Media
                    | NotchState::Badge
                    | NotchState::Timer
                    | NotchState::Focumon
                    | NotchState::Call
                    | NotchState::Dictation
            );
        let left_on = ai_on && ringed > 1;
        let right_on = ai_on;

        if left_on != self.ai_left_active {
            self.ai_left_active = left_on;
            motion.fade_wing(engine, self.left_wing_node, left_on, animate, now_s);
        }
        if right_on != self.ai_right_active {
            self.ai_right_active = right_on;
            motion.fade_wing(engine, self.right_wing_node, right_on, animate, now_s);
        }

        let extra_w = (if left_on { AI_WING_WIDTH } else { 0.0 })
            + (if right_on { AI_WING_WIDTH } else { 0.0 });
        (left_on, right_on, extra_w)
    }

    /// A shown wing's ring circles while its agent works.
    pub fn rings_spinning(&self) -> bool {
        (self.ai_left_active && self.left_ring.is_spinning())
            || (self.ai_right_active && self.right_ring.is_spinning())
    }

    pub fn step_rings(&self, scene: &mut Scene, now_s: f64) -> bool {
        let mut any = false;
        if self.ai_left_active && self.left_ring.step(now_s) {
            scene.mark_dirty(self.left_wing_node, DirtyFlags::PAINT);
            any = true;
        }
        if self.ai_right_active && self.right_ring.step(now_s) {
            scene.mark_dirty(self.right_wing_node, DirtyFlags::PAINT);
            any = true;
        }
        any
    }

    pub fn any_spinning(&self) -> bool {
        (self.ai_left_active && self.left_ring.is_spinning())
            || (self.ai_right_active && self.right_ring.is_spinning())
    }

    /// Looks again in a minute, or in five while nothing was found and the page is closed
    /// (`RefreshAiUsageAsync`).
    pub fn schedule_timer(&self, motion: &mut MotionScheduler, enabled: bool, page_open: bool, now_s: f64) {
        let empty = self.snapshots.is_empty() && !self.local_bundle.has_any();
        let interval = if empty && !page_open { 300.0 } else { 60.0 };
        motion.set_timer(timers::TIMER_AI_REFRESH, interval, enabled, now_s);
    }

    /// Reads all 6 local AI coding tools, Claude limits, and Antigravity limits on a Tokio worker.
    pub fn refresh_async(
        &self,
        rt: &tokio::runtime::Handle,
        dispatcher: &Arc<dyn UiDispatcher>,
        identity: &Arc<dyn IdentityPlatform>,
    ) {
        if self
            .refreshing
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
        {
            return;
        }
        let home = self.home_dir_path.clone();
        let local_app_data = std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join(".local/share"));
        let app_data = std::env::var_os("APPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join(".config"));
        // Cursor's key is sealed with Windows' DPAPI for this user (no entropy); Linux needs none.
        let dpapi: Option<Box<holm_core::system::electron_safe_storage::DpapiUnprotect>> =
            if cfg!(windows) {
                let identity = Arc::clone(identity);
                Some(Box::new(move |sealed: &[u8]| identity.unprotect(sealed, &[]).ok()))
            } else {
                None
            };
        let reader_slot = Arc::clone(&self.reader_set);
        let pending = Arc::clone(&self.pending_refresh);
        let pending_local = Arc::clone(&self.pending_local_refresh);
        let refreshing = Arc::clone(&self.refreshing);
        let disp = Arc::clone(dispatcher);

        rt.spawn(async move {
            let taken = reader_slot.lock().unwrap_or_else(|e| e.into_inner()).take();
            let mut reader_set = taken
                .unwrap_or_else(|| LocalAiReaderSet::new(home, local_app_data, app_data, dpapi));
            let now_utc = jiff::Timestamp::now();
            let local_bundle = reader_set.refresh_async(now_utc).await;
            // Numbers only: what the agents work on, and the sign-ins, stay out of the log.
            for (name, problem) in [
                ("Claude", &reader_set.claude_limits.problem),
                ("Cursor", &reader_set.cursor_limits.problem),
                ("Copilot", &reader_set.copilot_limits.problem),
            ] {
                if let Some(problem) = problem {
                    holm_core::diag::Diag::log(&format!("AI usage: {name} limits: {problem}"));
                }
            }
            *reader_slot.lock().unwrap_or_else(|e| e.into_inner()) = Some(reader_set);
            let claude = local_bundle
                .items
                .iter()
                .find(|i| i.tool == LocalAiTool::ClaudeCode)
                .and_then(|i| i.snapshot.clone())
                .filter(|s| s.percent.is_some() || !s.active.is_empty() || !s.limits.is_empty());
            let codex = local_bundle
                .items
                .iter()
                .find(|i| i.tool == LocalAiTool::Codex)
                .and_then(|i| i.snapshot.clone())
                .filter(|s| s.percent.is_some() || !s.active.is_empty() || !s.limits.is_empty());
            let bundle = AiSnapshotBundle { claude, codex };

            *pending_local.lock().unwrap_or_else(|e| e.into_inner()) = Some(local_bundle);
            *pending.lock().unwrap_or_else(|e| e.into_inner()) = Some(bundle);
            refreshing.store(false, Ordering::Release);
            disp.post(Box::new(|| {}));
        });
    }

    pub fn update_launcher(
        &mut self,
        scene: &mut Scene,
        textures: &mut TextureStore,
        look: &Look,
        settings: &AppSettings,
    ) {
        let Some(name) = crate::windows::notch::ai_launcher::ai_name(settings) else {
            scene.set_visible(self.launcher_btn_node, false);
            return;
        };
        let trimmed = settings.ai.as_deref().unwrap_or_default().trim().to_lowercase();
        scene.set_visible(self.launcher_btn_node, true);
        let tip = format!("{}{name}", L10n::t("Open "));
        scene.set_tooltip(self.launcher_btn_node, Some(&tip));

        if let Some(bytes) = ai_launcher_png(&trimmed) {
            let need_upload = self
                .launcher_tex
                .as_ref()
                .is_none_or(|(k, _)| k != &trimmed);
            if need_upload {
                if let Some((_, old_id)) = self.launcher_tex.take() {
                    textures.remove(old_id);
                }
                if let Some(tex_id) = upload_png_bytes(textures, bytes, 0x5100_0000_0000_0001) {
                    self.launcher_tex = Some((trimmed.clone(), tex_id));
                }
            }
            if let Some((_, tex_id)) = self.launcher_tex {
                // Keep NotchButton wrapper for click/hover, with child Image if desired,
                // or render fallback glyph when PNG decode fails.
                let _ = tex_id;
                let children = scene
                    .nodes
                    .get(self.launcher_btn_node)
                    .map(|n| n.children.clone())
                    .unwrap_or_default();
                for c in children {
                    scene.remove_node(c);
                }
                self.launcher_btn.set_label("");
                let img = scene.add_node(
                    self.launcher_btn_node,
                    Style {
                        size: Size {
                            width: length(16.0),
                            height: length(16.0),
                        },
                        margin: taffy::Rect {
                            left: length(6.0),
                            top: length(6.0),
                            right: length(6.0),
                            bottom: length(6.0),
                        },
                        ..Default::default()
                    },
                    NodeKind::Image(holm_ui::ImageNodeData {
                        texture: tex_id,
                        intrinsic_size: [16.0, 16.0],
                        uv: holm_ui::display_list::Rect::new(0.0, 0.0, 1.0, 1.0),
                        tint: Color32::WHITE,
                        filter: TextureFilter::Linear,
                        radii: [3.0; 4],
                    }),
                );
                if let Some(n) = scene.nodes.get_mut(img) {
                    n.handlers.transparent_to_hit = true;
                }
                let _ = look;
                return;
            }
        }
        // A chosen app: the C# app glyph instead of a mark.
        let children = scene
            .nodes
            .get(self.launcher_btn_node)
            .map(|n| n.children.clone())
            .unwrap_or_default();
        for c in children {
            scene.remove_node(c);
        }
        self.launcher_btn
            .set_content(NotchButtonContent::Icon('\u{E71D}', 15.0));
        scene.mark_dirty(self.launcher_btn_node, DirtyFlags::PAINT);
    }

    pub fn build_ai_page(&self, scene: &mut Scene, look: &Look) {
        let children = scene
            .nodes
            .get(self.ai_page_node)
            .map(|n| n.children.clone())
            .unwrap_or_default();
        for c in children {
            scene.remove_node(c);
        }

        let title_node = scene.add_node(
            self.ai_page_node,
            Style {
                margin: taffy::Rect {
                    left: length(0.0),
                    top: length(0.0),
                    right: length(0.0),
                    bottom: length(8.0),
                },
                ..Default::default()
            },
            NodeKind::Text(Box::new(holm_ui::TextNodeData::new(
                look.heading(tr("AI usage")),
                TextStyle {
                    font_family: look.font_key().to_string(),
                    font_size: 11.0,
                    color: look.dim_notch,
                    ..TextStyle::default()
                },
            ))),
        );
        let _ = title_node;

        let local_items = if !self.local_bundle.items.is_empty() {
            self.local_bundle.items.clone()
        } else {
            self.snapshots
                .as_vec()
                .into_iter()
                .map(|snap| holm_core::system::ai_usage::LocalAiUsageSnapshot {
                    tool: snap.tool.into(),
                    local_usage: None,
                    snapshot: Some(snap),
                })
                .collect()
        };

        if local_items.is_empty() {
            scene.add_node(
                self.ai_page_node,
                Style::default(),
                NodeKind::Text(Box::new(holm_ui::TextNodeData::new(
                    tr("Local AI activity appears here after you use a supported coding tool on this device."),
                    TextStyle {
                        font_family: look.font_key().to_string(),
                        font_size: 12.0,
                        color: look.dim_notch,
                        ..TextStyle::default()
                    },
                ))),
            );
            return;
        }

        let scroll = scene.add_node(
            self.ai_page_node,
            Style {
                flex_direction: FlexDirection::Column,
                size: Size {
                    width: percent(1.0),
                    height: auto(),
                },
                max_size: Size {
                    width: auto(),
                    height: length(260.0),
                },
                ..Default::default()
            },
            NodeKind::ScrollView(ScrollData::default()),
        );
        let providers_col = scene.add_node(
            scroll,
            Style {
                flex_direction: FlexDirection::Column,
                size: Size {
                    width: percent(1.0),
                    height: auto(),
                },
                gap: Size {
                    width: length(0.0),
                    height: length(12.0),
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

        let now_utc = jiff::Timestamp::now();
        for item in local_items {
            let snap_opt = item.snapshot.as_ref();
            let col = scene.add_node(
                providers_col,
                Style {
                    flex_direction: FlexDirection::Column,
                    size: Size {
                        width: percent(1.0),
                        height: auto(),
                    },
                    padding: taffy::Rect {
                        left: length(10.0),
                        top: length(10.0),
                        right: length(10.0),
                        bottom: length(10.0),
                    },
                    ..Default::default()
                },
                NodeKind::Container {
                    bg: Some(Brush::Solid(look.ink_a(0x14))),
                    border: None,
                    radii: [look.pick(3.0, 12.0); 4],
                    shadow: None,
                },
            );

            // Header row: 34x34 ring/mark + tool name + % or "tokens · 24 h" summary
            let header = scene.add_node(
                col,
                Style {
                    flex_direction: FlexDirection::Row,
                    align_items: AlignItems::CENTER,
                    margin: taffy::Rect {
                        left: length(0.0),
                        top: length(0.0),
                        right: length(0.0),
                        bottom: length(6.0),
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

            match item.tool {
                LocalAiTool::ClaudeCode | LocalAiTool::Codex if snap_opt.is_some() => {
                    let ring = UsageRing::new(34.0, look.ink);
                    let mut static_snap = snap_opt.unwrap().clone();
                    static_snap.active.clear();
                    ring.update(&static_snap, false);
                    scene.add_node(
                        header,
                        Style {
                            size: Size {
                                width: length(34.0),
                                height: length(34.0),
                            },
                            margin: taffy::Rect {
                                left: length(0.0),
                                top: length(0.0),
                                right: length(10.0),
                                bottom: length(0.0),
                            },
                            flex_shrink: 0.0,
                            ..Default::default()
                        },
                        NodeKind::Custom(Box::new(ring)),
                    );
                }
                _ => {
                    scene.add_node(
                        header,
                        Style {
                            size: Size {
                                width: length(26.0),
                                height: length(26.0),
                            },
                            margin: taffy::Rect {
                                left: length(4.0),
                                top: length(4.0),
                                right: length(14.0),
                                bottom: length(4.0),
                            },
                            flex_shrink: 0.0,
                            ..Default::default()
                        },
                        NodeKind::Custom(Box::new(LocalAiMarkIcon {
                            tool: item.tool,
                            color: look.ink,
                        })),
                    );
                }
            }

            let title_col = scene.add_node(
                header,
                Style {
                    flex_direction: FlexDirection::Column,
                    flex_grow: 1.0,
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
                title_col,
                Style::default(),
                NodeKind::Text(Box::new(holm_ui::TextNodeData::new(
                    local_ai_tool_name(item.tool),
                    TextStyle {
                        font_family: look.font_key().to_string(),
                        font_size: 12.0,
                        weight: 600,
                        color: look.ink,
                        ..TextStyle::default()
                    },
                ))),
            );
            let summary = if let Some(p) = snap_opt.and_then(|s| s.percent) {
                Some((format_pct(Some(p)), 22.0f32, snap_opt.is_some_and(|s| s.is_stale)))
            } else if snap_opt.is_none_or(|s| s.limits.is_empty()) {
                format_local_tokens_summary(item.local_usage.as_ref())
                    .map(|t| (t, 16.0f32, false))
            } else {
                None
            };
            if let Some((sum_text, sum_size, stale)) = summary {
                scene.add_node(
                    title_col,
                    Style::default(),
                    NodeKind::Text(Box::new(holm_ui::TextNodeData::new(
                        sum_text,
                        TextStyle {
                            font_family: look.font_key().to_string(),
                            font_size: sum_size,
                            weight: 300,
                            color: if stale { look.dim_notch } else { look.ink },
                            ..TextStyle::default()
                        },
                    ))),
                );
            }

            if let Some(snap) = snap_opt {
                if snap.is_limit && !snap.limits.is_empty() {
                    for (group_name, limits) in ordered_limit_groups(&snap.limits) {
                        if let Some(g) = group_name {
                            scene.add_node(
                                col,
                                Style {
                                    margin: taffy::Rect {
                                        left: length(0.0),
                                        top: length(6.0),
                                        right: length(0.0),
                                        bottom: length(2.0),
                                    },
                                    ..Default::default()
                                },
                                NodeKind::Text(Box::new(holm_ui::TextNodeData::new(
                                    L10n::t(&g),
                                    TextStyle {
                                        font_family: look.font_key().to_string(),
                                        font_size: 11.0,
                                        color: look.dim_notch,
                                        ..TextStyle::default()
                                    },
                                ))),
                            );
                        }
                        for lim in limits {
                            add_limit_bar(scene, col, look, &lim, now_utc);
                        }
                    }
                } else if let Some(est) = snap.percent {
                    let lim = AiUsageLimit::new(est, Some(300), snap.resets_at)
                        .with_label(tr("Estimate · 5 hours"));
                    add_limit_bar(scene, col, look, &lim, now_utc);
                }

                if snap.is_stale {
                    scene.add_node(
                        col,
                        Style::default(),
                        NodeKind::Text(Box::new(holm_ui::TextNodeData::new(
                            format!(
                                "{}{} · may be outdated",
                                tr("Last reported "),
                                snap.reported_at.map_or("earlier".to_string(), limit_reset)
                            ),
                            TextStyle {
                                font_family: look.font_key().to_string(),
                                font_size: 10.5,
                                color: look.faint_notch,
                                ..TextStyle::default()
                            },
                        ))),
                    );
                }

                if item.tool == LocalAiTool::Cursor && snap.limits.is_empty() {
                    let why = if snap.label.is_empty() {
                        tr("Live limits unavailable").to_string()
                    } else {
                        L10n::t(&snap.label)
                    };
                    scene.add_node(
                        col,
                        Style::default(),
                        NodeKind::Text(Box::new(holm_ui::TextNodeData::new(
                            why,
                            TextStyle {
                                font_family: look.font_key().to_string(),
                                font_size: 10.5,
                                color: look.faint_notch,
                                ..TextStyle::default()
                            },
                        ))),
                    );
                }

                if item.tool == LocalAiTool::Antigravity && snap.limits.is_empty() {
                    scene.add_node(
                        col,
                        Style::default(),
                        NodeKind::Text(Box::new(holm_ui::TextNodeData::new(
                            tr("Live limits unavailable"),
                            TextStyle {
                                font_family: look.font_key().to_string(),
                                font_size: 10.5,
                                color: look.faint_notch,
                                ..TextStyle::default()
                            },
                        ))),
                    );
                }

                let active_count = snap.active.len();
                for sess in snap.active.iter().take(2) {
                    let row = scene.add_node(
                        col,
                        Style {
                            flex_direction: FlexDirection::Row,
                            align_items: AlignItems::CENTER,
                            margin: taffy::Rect {
                                left: length(0.0),
                                top: length(4.0),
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
                    scene.add_node(
                        row,
                        Style {
                            size: Size {
                                width: length(6.0),
                                height: length(6.0),
                            },
                            margin: taffy::Rect {
                                left: length(0.0),
                                top: length(0.0),
                                right: length(6.0),
                                bottom: length(0.0),
                            },
                            flex_shrink: 0.0,
                            ..Default::default()
                        },
                        NodeKind::Container {
                            bg: Some(Brush::Solid(AMPLE_COLOR)),
                            border: None,
                            radii: [3.0; 4],
                            shadow: None,
                        },
                    );
                    let step = sess
                        .step
                        .as_deref()
                        .filter(|s| !s.is_empty())
                        .unwrap_or("Working");
                    scene.add_node(
                        row,
                        Style {
                            flex_grow: 1.0,
                            flex_shrink: 1.0,
                            ..Default::default()
                        },
                        NodeKind::Text(Box::new(holm_ui::TextNodeData::new(
                            format!("{} · {}", sess.project, step),
                            TextStyle {
                                font_family: look.font_key().to_string(),
                                font_size: 11.0,
                                color: look.dim_notch,
                                trimming: TextTrimming::CharacterEllipsis,
                                ..TextStyle::default()
                            },
                        ))),
                    );
                }
                if active_count > 2 {
                    scene.add_node(
                        col,
                        Style {
                            margin: taffy::Rect {
                                left: length(0.0),
                                top: length(3.0),
                                right: length(0.0),
                                bottom: length(0.0),
                            },
                            ..Default::default()
                        },
                        NodeKind::Text(Box::new(holm_ui::TextNodeData::new(
                            L10n::format(
                                "and {0} more at work",
                                &[L10nArg::Int((active_count - 2) as i64)],
                            ),
                            TextStyle {
                                font_family: look.font_key().to_string(),
                                font_size: 10.5,
                                color: look.faint_notch,
                                ..TextStyle::default()
                            },
                        ))),
                    );
                }
            } else if item.tool == LocalAiTool::Antigravity {
                scene.add_node(
                    col,
                    Style::default(),
                    NodeKind::Text(Box::new(holm_ui::TextNodeData::new(
                        tr("Live limits unavailable"),
                        TextStyle {
                            font_family: look.font_key().to_string(),
                            font_size: 10.5,
                            color: look.faint_notch,
                            ..TextStyle::default()
                        },
                    ))),
                );
            }
        }
    }
}

fn add_limit_bar(
    scene: &mut Scene,
    parent: NodeId,
    look: &Look,
    limit: &AiUsageLimit,
    now_utc: jiff::Timestamp,
) {
    let wrap = scene.add_node(
        parent,
        Style {
            flex_direction: FlexDirection::Column,
            size: Size {
                width: percent(1.0),
                height: auto(),
            },
            margin: taffy::Rect {
                left: length(0.0),
                top: length(0.0),
                right: length(0.0),
                bottom: length(7.0),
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

    let top = scene.add_node(
        wrap,
        Style {
            flex_direction: FlexDirection::Row,
            justify_content: JustifyContent::SPACE_BETWEEN,
            align_items: AlignItems::CENTER,
            size: Size {
                width: percent(1.0),
                height: auto(),
            },
            margin: taffy::Rect {
                left: length(0.0),
                top: length(0.0),
                right: length(0.0),
                bottom: length(3.0),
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
        top,
        Style {
            flex_shrink: 1.0,
            ..Default::default()
        },
        NodeKind::Text(Box::new(holm_ui::TextNodeData::new(
            L10n::t(&capital(&limit.name())),
            TextStyle {
                font_family: look.font_key().to_string(),
                font_size: 11.0,
                color: look.ink,
                trimming: TextTrimming::CharacterEllipsis,
                ..TextStyle::default()
            },
        ))),
    );

    let reset_txt = format_reset_text(limit.resets_at, now_utc);
    if !reset_txt.is_empty() {
        scene.add_node(
            top,
            Style {
                flex_shrink: 0.0,
                margin: taffy::Rect {
                    left: length(6.0),
                    top: length(0.0),
                    right: length(0.0),
                    bottom: length(0.0),
                },
                ..Default::default()
            },
            NodeKind::Text(Box::new(holm_ui::TextNodeData::new(
                reset_txt,
                TextStyle {
                    font_family: look.font_key().to_string(),
                    font_size: 10.5,
                    color: look.faint_notch,
                    ..TextStyle::default()
                },
            ))),
        );
    }

    let pct = limit.used_percent.clamp(0.0, 100.0);
    let track = scene.add_node(
        wrap,
        Style {
            size: Size {
                width: percent(1.0),
                height: length(4.0),
            },
            margin: taffy::Rect {
                left: length(0.0),
                top: length(0.0),
                right: length(0.0),
                bottom: length(3.0),
            },
            ..Default::default()
        },
        NodeKind::Container {
            bg: Some(Brush::Solid(Color32(0xFF2D_2D2D))),
            border: None,
            radii: [2.0; 4],
            shadow: None,
        },
    );
    if pct > 0.0 {
        let fill_color = UsageRing::color_of(Some(pct));
        scene.add_node(
            track,
            Style {
                size: Size {
                    width: percent((pct / 100.0) as f32),
                    height: percent(1.0),
                },
                min_size: Size {
                    width: length(4.0),
                    height: auto(),
                },
                ..Default::default()
            },
            NodeKind::Container {
                bg: Some(Brush::Solid(fill_color)),
                border: None,
                radii: [2.0; 4],
                shadow: None,
            },
        );
    }

    let used = L10n::format("{0:0}% used", &[L10nArg::Float(pct)]);
    let used_label = if limit.is_disabled {
        format!("{used} · {}", tr("Paused"))
    } else {
        used
    };
    scene.add_node(
        wrap,
        Style::default(),
        NodeKind::Text(Box::new(holm_ui::TextNodeData::new(
            used_label,
            TextStyle {
                font_family: look.font_key().to_string(),
                font_size: 10.5,
                color: look.dim_notch,
                ..TextStyle::default()
            },
        ))),
    );
}

pub fn format_pct(pct: Option<f64>) -> String {
    match pct {
        Some(p) if p.is_finite() => format!("{:.0}%", p.clamp(0.0, 100.0)),
        _ => "–".to_string(),
    }
}

/// Codenotch's reset wording, as C# `ResetText`: "Resets in 51 min", "Resets 18:00",
/// "Resets Thu 09:00".
pub fn format_reset_text(resets_at: Option<jiff::Timestamp>, now_utc: jiff::Timestamp) -> String {
    let Some(at) = resets_at else {
        return String::new();
    };
    let left = now_utc.duration_until(at);
    if left <= SignedDuration::ZERO {
        return "Resetting".to_string();
    }
    if left < SignedDuration::from_hours(1) {
        let mins = (left.as_secs() + 59) / 60;
        return L10n::format("Resets in {0} min", &[L10nArg::Int(mins.max(1))]);
    }
    let tz = jiff::tz::TimeZone::system();
    let local = at.to_zoned(tz.clone());
    let today = now_utc.to_zoned(tz).date() == local.date();
    let shown = if today { local.strftime("%H:%M") } else { local.strftime("%a %H:%M") };
    format!("{}{shown}", tr("Resets "))
}

/// When a stale reading was last reported, as C# `LimitReset`: "15 Dec 18:00".
fn limit_reset(at: jiff::Timestamp) -> String {
    at.to_zoned(jiff::tz::TimeZone::system())
        .strftime("%-d %b %H:%M")
        .to_string()
}

fn capital(text: &str) -> String {
    let mut chars = text.chars();
    chars
        .next()
        .map(|first| first.to_uppercase().chain(chars).collect())
        .unwrap_or_default()
}

fn default_claude_dir() -> PathBuf {
    if let Some(v) = std::env::var_os("CLAUDE_CONFIG_DIR").filter(|s| !s.is_empty()) {
        return PathBuf::from(v);
    }
    home_dir().join(".claude")
}

fn default_codex_dir() -> PathBuf {
    if let Some(v) = std::env::var_os("CODEX_HOME").filter(|s| !s.is_empty()) {
        return PathBuf::from(v);
    }
    home_dir().join(".codex")
}

fn home_dir() -> PathBuf {
    #[cfg(windows)]
    {
        if let Some(v) = std::env::var_os("USERPROFILE").filter(|s| !s.is_empty()) {
            return PathBuf::from(v);
        }
    }
    std::env::var_os("HOME")
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .unwrap_or_default()
}

pub fn wire_notch_button(scene: &mut Scene, node_id: NodeId, btn: &NotchButton) {
    let b_enter = btn.clone();
    let b_exit = btn.clone();
    let b_down = btn.clone();
    let b_up = btn.clone();
    if let Some(n) = scene.nodes.get_mut(node_id) {
        n.cursor = holm_ui::CursorKind::Pointer;
        n.handlers.on_pointer_enter = Some(Arc::new(move |_| {
            b_enter.pointer_enter();
        }));
        n.handlers.on_pointer_exit = Some(Arc::new(move |_| {
            b_exit.pointer_exit();
        }));
        n.handlers.on_pointer_down = Some(Arc::new(move |_, ev| {
            if ev.button == Some(PointerButton::Left) {
                b_down.pointer_down();
                ev.capture = Some(true);
                ev.handled = true;
            }
        }));
        n.handlers.on_pointer_up = Some(Arc::new(move |_, ev| {
            if ev.button == Some(PointerButton::Left) {
                let inside = ev.target_rect.contains(ev.x, ev.y);
                b_up.pointer_up(inside);
                ev.capture = Some(false);
                ev.handled = true;
            }
        }));
    }
}

/// Wraps `NotchButton::pill` so `measure` ceils the measured width plus a 2px
/// layout-rounding buffer, preventing Taffy integer rounding from shrinking
/// `content_rect.width` below single-line text width.
#[derive(Clone)]
pub struct FittedPill(pub NotchButton);

impl CustomControl for FittedPill {
    fn measure(
        &self,
        known: taffy::Size<Option<f32>>,
        available: taffy::Size<AvailableSpace>,
        text: &mut TextEngine,
    ) -> taffy::Size<f32> {
        let measured = self.0.measure(
            taffy::Size {
                width: None,
                height: known.height,
            },
            available,
            text,
        );
        let min_fit_w = measured.width.ceil() + 2.0;
        taffy::Size {
            width: known.width.map(|w| w.max(min_fit_w)).unwrap_or(min_fit_w),
            height: known.height.unwrap_or(measured.height.ceil()),
        }
    }

    fn paint(&self, bounds: Rect, list: &mut DisplayList, text: &mut TextEngine) {
        self.0.paint(bounds, list, text);
    }

    fn needs_frames(&self) -> bool {
        self.0.needs_frames()
    }
}

pub fn set_text_color(scene: &mut Scene, node_id: NodeId, color: Color32) {
    if let Some(n) = scene.nodes.get_mut(node_id)
        && let NodeKind::Text(ref mut data) = n.kind
        && data.style.color != color
    {
        data.style.color = color;
        data.cached_layout = None;
        scene.mark_dirty(node_id, DirtyFlags::PAINT);
    }
}

fn upload_png_bytes(textures: &mut TextureStore, bytes: &[u8], id_hint: u64) -> Option<TextureId> {
    let img = ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .ok()?
        .decode()
        .ok()?
        .into_rgba8();
    let (w, h) = img.dimensions();
    let mut premul = img.into_raw();
    for px in premul.as_chunks_mut::<4>().0 {
        let a = px[3] as u16;
        px[0] = ((px[0] as u16 * a + 127) / 255) as u8;
        px[1] = ((px[1] as u16 * a + 127) / 255) as u8;
        px[2] = ((px[2] as u16 * a + 127) / 255) as u8;
    }
    let id = TextureId(id_hint);
    textures.insert_rgba_premul(id, w, h, premul);
    Some(id)
}

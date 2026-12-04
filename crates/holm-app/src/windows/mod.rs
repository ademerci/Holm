//! Multi-window surface registry (`WindowRegistry` across 5 `SurfaceRole`s),
//! `AppUiDispatcher` (`holm_platform::UiDispatcher`), and M5a <-> M5b / M5a-3/4/5 hooks.

pub mod notch;
pub mod overlays;
pub mod settings;

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::sync_channel;
use std::thread::ThreadId;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use holm_core::layout::NotchPlacement;
use holm_core::settings::AppSettings;
use holm_core::spring::Spring;
use holm_core::tools::achievements::AchievementBook;
use holm_platform::{NativeWindow, PlatformServices, ScreenImage, UiDispatcher};
use holm_ui::{Color32, GifCache, GifPlayer, RenderBackend, SurfaceRole, UiEngine};

use crate::host::{
    FileFilterSpec, FilePickerOptions, HostBackendKind, HostClipboardBridge, HostError, HostEvent,
    HostSession, HostWaker, HostWindowSpec, LoopControl, WakeQueue, compute_wait_timeout,
};
use crate::state::{
    AccountHooks, AppState, BASE_WIDTH, NoAccountHooks, NoSharingHooks, NoStreamHooks,
    SharingHooks, StreamHooks, needed_window_height,
};
use self::notch::shape::NotchShape;
use self::notch::{NotchCommand, NotchWindow};
use self::overlays::{
    ColorPickerAction, ColorPickerWindow, StreamBadgeAction, StreamBadgeWindow,
    StreamViewerAction, StreamViewerWindow, compute_badge_position,
};
use self::settings::{HubAction, SettingsWindow, normalize_hub_page};
use self::settings::switches::SettingKey;

/// UI-thread dispatcher implementing `holm_platform::UiDispatcher` and waking [`HostEventLoop`].
pub struct AppUiDispatcher {
    ui_thread_id: ThreadId,
    wake_queue: WakeQueue,
    waker: HostWaker,
    alive: Arc<AtomicBool>,
}

impl AppUiDispatcher {
    pub fn new(ui_thread_id: ThreadId, wake_queue: WakeQueue, waker: HostWaker) -> Self {
        let alive = waker.alive();
        Self {
            ui_thread_id,
            wake_queue,
            waker,
            alive,
        }
    }

    pub fn new_with_alive(
        ui_thread_id: ThreadId,
        wake_queue: WakeQueue,
        waker: HostWaker,
        alive: Arc<AtomicBool>,
    ) -> Self {
        Self {
            ui_thread_id,
            wake_queue,
            waker,
            alive,
        }
    }
}

impl UiDispatcher for AppUiDispatcher {
    fn check_access(&self) -> bool {
        std::thread::current().id() == self.ui_thread_id
    }

    fn post(&self, action: Box<dyn FnOnce() + Send>) {
        if !self.alive.load(Ordering::Acquire) {
            return;
        }
        let queued = {
            let mut q = self.wake_queue.lock().unwrap_or_else(|e| e.into_inner());
            if !self.alive.load(Ordering::Acquire) {
                false
            } else {
                q.push_back(action);
                true
            }
        };
        if queued {
            self.waker.wake();
        }
    }

    fn invoke(&self, action: Box<dyn FnOnce() + Send>) {
        if self.check_access() {
            action();
            return;
        }
        if !self.alive.load(Ordering::Acquire) {
            return;
        }
        let (tx, rx) = sync_channel::<()>(1);
        let queued = {
            let mut q = self.wake_queue.lock().unwrap_or_else(|e| e.into_inner());
            if !self.alive.load(Ordering::Acquire) {
                false
            } else {
                q.push_back(Box::new(move || {
                    action();
                    let _ = tx.send(());
                }));
                true
            }
        };
        if !queued {
            return;
        }
        self.waker.wake();
        let _ = rx.recv();
    }
}

/// Coordinates the 5 `SurfaceRole` windows (`OverlayNotch`, `HubWindow`, `ColorPickerOverlay`,
/// `StreamViewer`, `StreamBadge`) over `UiEngine` and `HostSession`.
pub struct WindowRegistry {
    pub engine: UiEngine,
    pub platform: PlatformServices,
    pub dispatcher: Arc<AppUiDispatcher>,
    pub state: AppState,
    pub open_surfaces: HashMap<SurfaceRole, NativeWindow>,
    pub notch: Option<NotchWindow>,
    pub hub: Option<SettingsWindow>,
    pub color_picker: Option<ColorPickerWindow>,
    pub stream_viewer: Option<StreamViewerWindow>,
    pub stream_badge: Option<StreamBadgeWindow>,
    pub gif_cache: GifCache,
    pub backend_kind: HostBackendKind,
    pub runtime_handle: Option<tokio::runtime::Handle>,
    pub sharing: Box<dyn SharingHooks>,
    pub account: Box<dyn AccountHooks>,
    pub stream: Box<dyn StreamHooks>,
    pub dev_top: i32,
    pub selftest_mode: bool,
    pub last_hub_page: Option<String>,
    last_step_s: f64,
    last_badge_pos: Option<(i32, i32)>,
    render_counts: [u64; 5],
    should_quit: bool,
}

impl WindowRegistry {
    const fn role_index(role: SurfaceRole) -> usize {
        match role {
            SurfaceRole::OverlayNotch => 0,
            SurfaceRole::HubWindow => 1,
            SurfaceRole::ColorPickerOverlay => 2,
            SurfaceRole::StreamViewer => 3,
            SurfaceRole::StreamBadge => 4,
        }
    }

    pub fn surface_render_count(&self, role: SurfaceRole) -> u64 {
        self.render_counts[Self::role_index(role)]
    }

    fn render_surface_tracked(&mut self, role: SurfaceRole) {
        if self.engine.surfaces.contains_key(&role) {
            let _ = self.engine.render_surface(role);
            let idx = Self::role_index(role);
            self.render_counts[idx] = self.render_counts[idx].saturating_add(1);
        }
    }

    pub fn new(
        backend: RenderBackend,
        platform: PlatformServices,
        dispatcher: Arc<AppUiDispatcher>,
        settings: AppSettings,
        dev_top: i32,
    ) -> Self {
        let mut engine = UiEngine::new(
            backend,
            Arc::clone(&platform.notch_window),
            Arc::clone(&dispatcher) as Arc<dyn UiDispatcher>,
        );
        engine = engine.with_screen_platform(Arc::clone(&platform.screen));

        Self {
            engine,
            platform,
            dispatcher,
            state: AppState::from_settings(settings),
            open_surfaces: HashMap::new(),
            notch: None,
            hub: None,
            color_picker: None,
            stream_viewer: None,
            stream_badge: None,
            gif_cache: GifCache::new(),
            backend_kind: HostBackendKind::Headless,
            runtime_handle: None,
            sharing: Box::new(NoSharingHooks),
            account: Box::new(NoAccountHooks),
            stream: Box::new(NoStreamHooks),
            dev_top,
            selftest_mode: false,
            last_hub_page: None,
            last_step_s: 0.0,
            last_badge_pos: None,
            render_counts: [0; 5],
            should_quit: false,
        }
    }

    pub fn set_backend_kind(&mut self, kind: HostBackendKind) {
        self.backend_kind = kind;
        if let Some(ref mut notch) = self.notch {
            notch.shape.backend_kind = kind;
        }
    }

    pub fn set_runtime_handle(&mut self, handle: tokio::runtime::Handle) {
        if let Some(ref mut notch) = self.notch {
            notch.set_runtime_handle(Some(handle.clone()));
        }
        self.runtime_handle = Some(handle);
    }

    pub fn open_notch(&mut self, session: &mut dyn HostSession) -> Result<NativeWindow, HostError> {
        if let Some(&existing) = self.open_surfaces.get(&SurfaceRole::OverlayNotch) {
            return Ok(existing);
        }
        let shape = self.state.resolve_shape();
        let h = needed_window_height(shape.height, shape.scale) as u32;
        let w = BASE_WIDTH as u32;

        let mut spec = HostWindowSpec::for_role(SurfaceRole::OverlayNotch, w, h);
        if let Some(mon) = session.primary_monitor() {
            let scaled_w = (f64::from(w) * mon.scale).round() as i32;
            let left = NotchPlacement::left(
                mon.bounds_px.x,
                mon.bounds_px.x + mon.bounds_px.width,
                scaled_w,
                self.state.settings.notch_position,
            );
            let top = mon.bounds_px.y + self.dev_top;
            spec.position = Some((left, top));
        }

        let native = session.create_window(spec)?;
        let scale = session
            .window(SurfaceRole::OverlayNotch)
            .map(|win| win.scale())
            .unwrap_or(1.0);
        self.engine
            .attach_surface(SurfaceRole::OverlayNotch, native, w, h, scale)
            .map_err(|e| HostError::Window(e.to_string()))?;
        self.open_surfaces.insert(SurfaceRole::OverlayNotch, native);

        let disp: Arc<dyn UiDispatcher> = Arc::clone(&self.dispatcher) as Arc<dyn UiDispatcher>;
        let mut notch_win = NotchWindow::new(
            &mut self.engine,
            &mut self.state,
            &self.platform,
            disp,
            &mut *self.sharing,
            Some(session),
            self.backend_kind,
            scale,
            self.last_step_s,
        );
        notch_win.selftest_mode = self.selftest_mode;
        notch_win.set_runtime_handle(self.runtime_handle.clone());
        notch_win.start_services(&self.platform, self.runtime_handle.as_ref());
        self.notch = Some(notch_win);
        self.render_surface_tracked(SurfaceRole::OverlayNotch);
        Ok(native)
    }

    pub fn open_settings(
        &mut self,
        session: &mut dyn HostSession,
        initial_page: Option<&str>,
    ) -> Result<NativeWindow, HostError> {
        let normalized = initial_page.map(normalize_hub_page);
        if let Some(ref page) = normalized {
            self.last_hub_page = Some(page.clone());
        }
        let avail_update = self
            .notch
            .as_ref()
            .and_then(|n| n.notify.available_update.clone());

        if let Some(&existing) = self.open_surfaces.get(&SurfaceRole::HubWindow) {
            if let (Some(hub), Some(page)) = (&mut self.hub, normalized.as_deref()) {
                hub.navigate(
                    &mut self.engine,
                    page,
                    &self.state.settings,
                    &self.platform,
                    &mut *self.sharing,
                    &mut *self.account,
                    avail_update,
                    self.last_step_s,
                );
            }
            if let Some(win) = session.window_mut(SurfaceRole::HubWindow) {
                win.activate();
            }
            self.render_surface_tracked(SurfaceRole::HubWindow);
            return Ok(existing);
        }

        let mon = session.primary_monitor();
        let work_h = mon
            .as_ref()
            .map(|m| (f64::from(m.work_area_px.height) / m.scale.max(0.5)).floor() as u32)
            .unwrap_or(900);
        let w = 980u32;
        let h = 740u32.min(work_h.saturating_sub(24).max(520));

        let mut spec = HostWindowSpec::for_role(SurfaceRole::HubWindow, w, h);
        if let Some(m) = mon {
            let pw = (f64::from(w) * m.scale).round() as i32;
            let ph = (f64::from(h) * m.scale).round() as i32;
            let x = m.work_area_px.x + (m.work_area_px.width - pw) / 2;
            let y = m.work_area_px.y + (m.work_area_px.height - ph) / 2;
            spec.position = Some((x, y));
        }

        let native = session.create_window(spec)?;
        let scale = session
            .window(SurfaceRole::HubWindow)
            .map(|win| win.scale())
            .unwrap_or(1.0);
        self.engine
            .attach_surface(SurfaceRole::HubWindow, native, w, h, scale)
            .map_err(|e| HostError::Window(e.to_string()))?;
        self.open_surfaces.insert(SurfaceRole::HubWindow, native);

        let hub = SettingsWindow::build(
            &mut self.engine,
            &self.state.settings,
            &self.platform,
            &mut *self.sharing,
            &mut *self.account,
            normalized.as_deref(),
            avail_update,
            work_h as f32,
        );
        self.hub = Some(hub);
        self.render_surface_tracked(SurfaceRole::HubWindow);
        Ok(native)
    }

    fn capture_screen_sync(&self, x: i32, y: i32, w: i32, h: i32) -> Option<ScreenImage> {
        let screen = Arc::clone(&self.platform.screen);
        let rt_opt = self.runtime_handle.clone();
        std::thread::scope(|scope| {
            scope
                .spawn(move || {
                    if let Some(rt) = rt_opt
                        && rt.runtime_flavor() != tokio::runtime::RuntimeFlavor::CurrentThread
                    {
                        return rt.block_on(screen.capture_async(x, y, w, h));
                    }
                    let Ok(rt) = tokio::runtime::Builder::new_current_thread()
                        .enable_all()
                        .build()
                    else {
                        return None;
                    };
                    rt.block_on(screen.capture_async(x, y, w, h))
                })
                .join()
                .ok()
                .flatten()
        })
    }

    pub fn trigger_color_picker(
        &mut self,
        session: &mut dyn HostSession,
        for_design_page: bool,
    ) -> Result<Option<NativeWindow>, HostError> {
        if let Some(&existing) = self.open_surfaces.get(&SurfaceRole::ColorPickerOverlay) {
            if let Some(win) = session.window_mut(SurfaceRole::ColorPickerOverlay) {
                win.activate();
            }
            return Ok(Some(existing));
        }

        if !for_design_page && self.notch.is_some() {
            if let Some(ref mut notch) = self.notch {
                notch.expanded_request = false;
                notch.hovered = false;
                notch.tools.picking_color = false;
            }
            self.apply_notch_state(Some(session), false, self.last_step_s);
        }

        let mon = NotchShape::chosen_screen(session, &self.state.settings)
            .or_else(|| session.primary_monitor());
        let (bx, by, bw, bh, _lw, _lh) = mon
            .as_ref()
            .map(|m| {
                let lw = ((f64::from(m.bounds_px.width) / m.scale.max(0.5)).ceil() as u32).max(1);
                let lh = ((f64::from(m.bounds_px.height) / m.scale.max(0.5)).ceil() as u32).max(1);
                (
                    m.bounds_px.x,
                    m.bounds_px.y,
                    m.bounds_px.width.max(1),
                    m.bounds_px.height.max(1),
                    lw,
                    lh,
                )
            })
            .unwrap_or((0, 0, 1920, 1080, 1920, 1080));

        let shot = self.capture_screen_sync(bx, by, bw, bh);
        let Some(shot) = shot.filter(|s| s.width > 0 && s.height > 0 && !s.bgra.is_empty()) else {
            if let Some(ref mut notch) = self.notch {
                notch.tools.picking_color = false;
                notch.notify.show_peek(
                    "Can't pick colors right now",
                    "",
                    3.5,
                    self.last_step_s,
                    &mut self.engine.motion,
                );
            }
            self.apply_notch_state(Some(session), true, self.last_step_s);
            return Ok(None);
        };

        let win = self.open_color_picker_with_image(session, shot, for_design_page)?;
        Ok(Some(win))
    }

    pub fn open_color_picker(
        &mut self,
        session: &mut dyn HostSession,
    ) -> Result<NativeWindow, HostError> {
        if let Some(&existing) = self.open_surfaces.get(&SurfaceRole::ColorPickerOverlay) {
            if let Some(win) = session.window_mut(SurfaceRole::ColorPickerOverlay) {
                win.activate();
            }
            return Ok(existing);
        }
        let mon = NotchShape::chosen_screen(session, &self.state.settings)
            .or_else(|| session.primary_monitor());
        let (bx, by, bw, bh) = mon
            .as_ref()
            .map(|m| {
                (
                    m.bounds_px.x,
                    m.bounds_px.y,
                    m.bounds_px.width.max(1),
                    m.bounds_px.height.max(1),
                )
            })
            .unwrap_or((0, 0, 1920, 1080));
        let shot = self
            .capture_screen_sync(bx, by, bw, bh)
            .filter(|s| s.width > 0 && s.height > 0 && !s.bgra.is_empty())
            .unwrap_or_else(|| ScreenImage {
                width: bw,
                height: bh,
                bgra: vec![0u8; (bw as usize) * (bh as usize) * 4],
            });
        self.open_color_picker_with_image(session, shot, false)
    }

    pub fn open_color_picker_with_image(
        &mut self,
        session: &mut dyn HostSession,
        shot: ScreenImage,
        for_design_page: bool,
    ) -> Result<NativeWindow, HostError> {
        if let Some(&existing) = self.open_surfaces.get(&SurfaceRole::ColorPickerOverlay) {
            if let Some(win) = session.window_mut(SurfaceRole::ColorPickerOverlay) {
                win.activate();
            }
            return Ok(existing);
        }
        let (x, y, w, h) = NotchShape::chosen_screen(session, &self.state.settings)
            .or_else(|| session.primary_monitor())
            .map(|m| {
                let lw = ((f64::from(m.bounds_px.width) / m.scale.max(0.5)).ceil() as u32).max(1);
                let lh = ((f64::from(m.bounds_px.height) / m.scale.max(0.5)).ceil() as u32).max(1);
                (m.bounds_px.x, m.bounds_px.y, lw, lh)
            })
            .unwrap_or((0, 0, 1920, 1080));

        let mut spec = HostWindowSpec::for_role(SurfaceRole::ColorPickerOverlay, w, h);
        spec.position = Some((x, y));
        let native = session.create_window(spec)?;
        let scale = session
            .window(SurfaceRole::ColorPickerOverlay)
            .map(|win| win.scale())
            .unwrap_or(1.0);
        self.engine
            .attach_surface(SurfaceRole::ColorPickerOverlay, native, w, h, scale)
            .map_err(|e| HostError::Window(e.to_string()))?;
        self.open_surfaces
            .insert(SurfaceRole::ColorPickerOverlay, native);

        let cp = ColorPickerWindow::build(&mut self.engine, shot, w, h, scale, for_design_page);
        self.color_picker = Some(cp);
        if let Some(win) = session.window_mut(SurfaceRole::ColorPickerOverlay) {
            win.set_cursor(holm_ui::CursorKind::Crosshair);
            win.activate();
        }
        self.render_surface_tracked(SurfaceRole::ColorPickerOverlay);
        Ok(native)
    }

    pub fn open_stream_viewer(
        &mut self,
        session: &mut dyn HostSession,
        friend: &str,
    ) -> Result<NativeWindow, HostError> {
        let title = format!("{friend}'s screen");
        if let Some(&existing) = self.open_surfaces.get(&SurfaceRole::StreamViewer) {
            if let Some(win) = session.window_mut(SurfaceRole::StreamViewer) {
                win.set_title(&title);
                win.activate();
            }
            return Ok(existing);
        }
        let mut spec = HostWindowSpec::for_role(SurfaceRole::StreamViewer, 1100, 700);
        spec.title = title;
        let native = session.create_window(spec)?;
        let scale = session
            .window(SurfaceRole::StreamViewer)
            .map(|win| win.scale())
            .unwrap_or(1.0);
        self.engine
            .attach_surface(SurfaceRole::StreamViewer, native, 1100, 700, scale)
            .map_err(|e| HostError::Window(e.to_string()))?;
        self.open_surfaces.insert(SurfaceRole::StreamViewer, native);

        let sv = StreamViewerWindow::build(
            &mut self.engine,
            friend,
            Color32(0xFF0A_84FF),
            self.last_step_s,
        );
        self.stream_viewer = Some(sv);
        if let Some(scene) = self.engine.scene_mut(SurfaceRole::StreamViewer) {
            let root = scene.root;
            self.stream.build_stream_viewer(scene, root);
        }
        self.render_surface_tracked(SurfaceRole::StreamViewer);
        Ok(native)
    }

    pub fn compute_stream_badge_pos(&self, session: &dyn HostSession) -> Option<(i32, i32)> {
        let mon = NotchShape::chosen_screen(session, &self.state.settings)
            .or_else(|| session.primary_monitor())?;
        let (notch_h, notch_scale) = self
            .notch
            .as_ref()
            .map(|n| (n.last_resolved.height, n.last_resolved.scale))
            .unwrap_or_else(|| {
                let shape = self.state.resolve_shape();
                (shape.height, shape.scale)
            });
        let win_w_px = (BASE_WIDTH * mon.scale).round() as i32;
        let notch_left = NotchPlacement::left(
            mon.bounds_px.x,
            mon.bounds_px.x + mon.bounds_px.width,
            win_w_px,
            self.state.settings.notch_position,
        );
        let center_x = notch_left + win_w_px / 2;
        Some(compute_badge_position(
            &mon,
            center_x,
            notch_h,
            notch_scale,
            self.dev_top,
            220,
            32,
        ))
    }

    pub fn reposition_stream_badge(&mut self, session: &mut dyn HostSession) {
        if !self.open_surfaces.contains_key(&SurfaceRole::StreamBadge) {
            return;
        }
        if let Some((bx, by)) = self.compute_stream_badge_pos(session) {
            if self.last_badge_pos == Some((bx, by)) {
                return;
            }
            if let Some(win) = session.window_mut(SurfaceRole::StreamBadge) {
                win.set_position(bx, by);
                self.last_badge_pos = Some((bx, by));
            }
        }
    }

    pub fn open_stream_badge(
        &mut self,
        session: &mut dyn HostSession,
    ) -> Result<NativeWindow, HostError> {
        if let Some(&existing) = self.open_surfaces.get(&SurfaceRole::StreamBadge) {
            return Ok(existing);
        }
        let mut spec = HostWindowSpec::for_role(SurfaceRole::StreamBadge, 220, 32);
        spec.title = "Holm LIVE".to_string();
        spec.position = self.compute_stream_badge_pos(session);
        let initial_pos = spec.position;
        let native = session.create_window(spec)?;
        let scale = session
            .window(SurfaceRole::StreamBadge)
            .map(|win| win.scale())
            .unwrap_or(1.0);
        self.engine
            .attach_surface(SurfaceRole::StreamBadge, native, 220, 32, scale)
            .map_err(|e| HostError::Window(e.to_string()))?;
        self.open_surfaces.insert(SurfaceRole::StreamBadge, native);
        self.last_badge_pos = initial_pos;

        let names = self.stream.viewer_names();
        let badge = StreamBadgeWindow::build(&mut self.engine, &names);
        self.stream_badge = Some(badge);
        if let Some(scene) = self.engine.scene_mut(SurfaceRole::StreamBadge) {
            let root = scene.root;
            self.stream.build_stream_badge(scene, root);
        }
        self.render_surface_tracked(SurfaceRole::StreamBadge);
        Ok(native)
    }

    pub fn close_surface(&mut self, session: &mut dyn HostSession, role: SurfaceRole) {
        match role {
            SurfaceRole::HubWindow => {
                if let Some(mut hub) = self.hub.take() {
                    if let Some(ref mut net) = hub.network_page {
                        net.detach();
                    }
                    if let Some(ref upd) = hub.updates_page {
                        upd.detach();
                    }
                }
                let players = self.sharing.active_gif_players();
                let refs: Vec<&GifPlayer> = players.iter().collect();
                GifPlayer::release_decoded(&self.gif_cache, &refs, &mut self.engine.textures);
                self.sharing.on_hub_closed();
            }
            SurfaceRole::ColorPickerOverlay => {
                if let Some(cp) = self.color_picker.take() {
                    cp.release_textures(&mut self.engine.textures);
                }
                if let Some(ref mut notch) = self.notch {
                    notch.tools.picking_color = false;
                }
            }
            SurfaceRole::StreamViewer => {
                if let Some(mut sv) = self.stream_viewer.take() {
                    sv.release_textures(&mut self.engine.textures);
                }
                self.stream.on_viewer_closed();
            }
            SurfaceRole::StreamBadge => {
                self.stream_badge = None;
                self.last_badge_pos = None;
            }
            SurfaceRole::OverlayNotch => {}
        }

        self.open_surfaces.remove(&role);
        self.engine.detach_surface(role);
        session.close_window(role);

        if role == SurfaceRole::HubWindow {
            self.engine.trim_memory();
        } else if role == SurfaceRole::ColorPickerOverlay && self.notch.is_some() {
            self.apply_notch_state(Some(session), false, self.last_step_s);
        }
    }

    pub fn next_wait_timeout(&self, now_s: f64) -> Option<Duration> {
        let needs_frames = self.engine.motion.needs_animation_frames()
            || self
                .engine
                .surfaces
                .values()
                .any(|s| s.scene.needs_frames());
        compute_wait_timeout(needs_frames, self.engine.motion.next_timer_deadline_s(), now_s)
    }

    pub fn apply_notch_state(
        &mut self,
        mut session: Option<&mut dyn HostSession>,
        animate: bool,
        now_s: f64,
    ) {
        if let Some(ref mut notch) = self.notch {
            notch.apply_state(
                &mut self.engine,
                &mut self.state,
                &self.platform,
                &mut *self.sharing,
                &mut session,
                self.dev_top,
                animate,
                now_s,
            );
        }
    }

    pub fn step_frame(&mut self, now_s: f64) {
        self.step_frame_with_session(None, now_s);
    }

    pub fn step_frame_with_session(
        &mut self,
        mut session: Option<&mut dyn HostSession>,
        now_s: f64,
    ) {
        let dt_s = if self.last_step_s > 0.0 {
            (now_s - self.last_step_s).clamp(0.0, 0.05)
        } else {
            0.0
        };
        self.last_step_s = now_s;

        let fired = self.engine.motion.fire_due_timers(now_s);
        if let Some(ref mut notch) = self.notch {
            for timer_id in fired {
                notch.on_timer_fired(
                    timer_id,
                    now_s,
                    &mut self.engine,
                    &mut self.state,
                    &self.platform,
                    &mut *self.sharing,
                    &mut session,
                    self.dev_top,
                );
            }
        }

        let motion_step = self.engine.step_motion(dt_s, now_s);
        let cmds = if let Some(ref mut notch) = self.notch {
            notch.step_frame(
                &mut self.engine,
                &mut self.state,
                &self.platform,
                &mut *self.sharing,
                &mut session,
                self.dev_top,
                &motion_step,
                now_s,
            );
            notch.take_commands()
        } else {
            Vec::new()
        };
        if !cmds.is_empty() {
            self.execute_notch_commands(cmds, &mut session);
        }

        self.step_secondary_windows(&mut session, now_s);
        if let Some(sess) = session {
            self.reposition_stream_badge(sess);
        }

        let notch_motion_running = !self.engine.motion.w.is_settled
            || !self.engine.motion.h.is_settled
            || !self.engine.motion.r.is_settled
            || !self.engine.motion.ear.is_settled
            || !self.engine.motion.scale.is_settled
            || !self.engine.motion.drag_lean.is_settled
            || !self.engine.motion.tweens.is_empty()
            || self.engine.motion.continuous.any()
            || motion_step.settled_this_frame;
        let hub_jelly_running = !self.engine.motion.jelly_lean.is_settled
            || !self.engine.motion.jelly_squash.is_settled;

        let roles: Vec<SurfaceRole> = self.engine.surfaces.keys().copied().collect();
        for role in roles {
            let scene_dirty = self.engine.scene(role).is_some_and(|s| {
                s.needs_frames() || s.nodes.get(s.root).is_some_and(|r| !r.dirty.is_empty())
            });
            let surface_motion = match role {
                SurfaceRole::OverlayNotch => notch_motion_running,
                SurfaceRole::HubWindow => hub_jelly_running,
                SurfaceRole::ColorPickerOverlay
                | SurfaceRole::StreamViewer
                | SurfaceRole::StreamBadge => false,
            };
            if scene_dirty || surface_motion {
                self.render_surface_tracked(role);
            }
        }
    }

    fn step_secondary_windows(
        &mut self,
        session: &mut Option<&mut dyn HostSession>,
        now_s: f64,
    ) {
        // 1. ColorPicker actions
        let cp_actions = self
            .color_picker
            .as_ref()
            .map(ColorPickerWindow::take_actions)
            .unwrap_or_default();
        for act in cp_actions {
            match act {
                ColorPickerAction::Picked {
                    hex,
                    r: _,
                    g: _,
                    b: _,
                    for_design_page,
                } => {
                    let copied = session
                        .as_deref()
                        .is_some_and(|s| s.clipboard().set_text(&hex));
                    if for_design_page
                        && let Some(ref mut hub) = self.hub
                    {
                        hub.apply_picked_accent_hex(
                            &mut self.engine,
                            &mut self.state.settings,
                            &hex,
                        );
                        if let Some(sess) = session.as_deref_mut()
                            && let Some(win) = sess.window_mut(SurfaceRole::HubWindow)
                        {
                            win.activate();
                        }
                    }
                    if let Some(ref mut notch) = self.notch {
                        let _ = notch.achievements.add(AchievementBook::COLORS, 1);
                        let title = if copied {
                            format!("\u{EA3B} {hex}")
                        } else {
                            format!("\u{EA3B} {hex} (clipboard busy)")
                        };
                        notch.notify.show_peek(
                            &title,
                            "copied",
                            4.0,
                            now_s,
                            &mut self.engine.motion,
                        );
                    }
                    if let Some(sess) = session.as_deref_mut() {
                        self.close_surface(sess, SurfaceRole::ColorPickerOverlay);
                    }
                }
                ColorPickerAction::Cancelled { .. } => {
                    if let Some(sess) = session.as_deref_mut() {
                        self.close_surface(sess, SurfaceRole::ColorPickerOverlay);
                    }
                }
            }
        }

        // 2. Hub (SettingsWindow) step & actions
        let hub_actions = if let Some(ref mut hub) = self.hub {
            let clip = session.as_deref().map(|s| s.clipboard());
            let avail = self
                .notch
                .as_ref()
                .and_then(|n| n.notify.available_update.clone());
            let busy = self
                .notch
                .as_ref()
                .is_some_and(|n| n.notify.is_task_active());
            let task_vis = self
                .notch
                .as_ref()
                .is_some_and(|n| n.notify.is_task_active());
            hub.step(
                &mut self.engine,
                &mut self.state.settings,
                &self.platform,
                &mut *self.sharing,
                &mut *self.account,
                clip,
                self.runtime_handle.as_ref(),
                Arc::clone(&self.dispatcher) as Arc<dyn UiDispatcher>,
                avail,
                busy,
                task_vis,
                now_s,
            )
        } else {
            Vec::new()
        };
        for act in hub_actions {
            match act {
                HubAction::Close => {
                    if let Some(sess) = session.as_deref_mut() {
                        self.close_surface(sess, SurfaceRole::HubWindow);
                    }
                }
                HubAction::BeginMoveDrag => {
                    if let Some(sess) = session.as_deref_mut()
                        && let Some(win) = sess.window_mut(SurfaceRole::HubWindow)
                    {
                        win.begin_move_drag();
                    }
                }
                HubAction::SettingsApplied => {
                    Spring::set_bounce(if self.state.settings.bounce {
                        self.state.settings.bounce_level
                    } else {
                        0.0
                    });
                    Spring::set_jelly(self.state.settings.jelly);
                    if let Some(ref mut notch) = self.notch {
                        notch.apply_saved_settings(
                            &mut self.engine,
                            &mut self.state,
                            &self.platform,
                            &mut *self.sharing,
                            session,
                            self.dev_top,
                            now_s,
                        );
                    }
                }
                HubAction::ResetNotchPosition => {
                    self.state.settings.notch_position = None;
                    self.state.settings.save();
                    if let Some(ref mut notch) = self.notch {
                        notch.apply_saved_settings(
                            &mut self.engine,
                            &mut self.state,
                            &self.platform,
                            &mut *self.sharing,
                            session,
                            self.dev_top,
                            now_s,
                        );
                    }
                }
                HubAction::OpenColorPickerForDesign => {
                    if let Some(sess) = session.as_deref_mut() {
                        let _ = self.trigger_color_picker(sess, true);
                    }
                }
                HubAction::PickDesignFile => {
                    if let Some(sess) = session.as_deref_mut() {
                        let files = sess.open_files(
                            Some(SurfaceRole::HubWindow),
                            &FilePickerOptions {
                                title: "Import a Holm design".to_string(),
                                allow_multiple: false,
                                filters: vec![FileFilterSpec {
                                    name: "Holm design".to_string(),
                                    extensions: vec!["json".to_string()],
                                }],
                            },
                        );
                        if let Some(path) = files.first()
                            && let Some(ref mut hub) = self.hub
                        {
                            hub.import_design_path(&mut self.engine, &mut self.state.settings, path);
                        }
                    }
                }
                HubAction::RestartApp => {
                    if let Ok(exe) = std::env::current_exe() {
                        let _ = std::process::Command::new(exe).arg("--restart").spawn();
                    }
                    self.should_quit = true;
                    if let Some(sess) = session.as_deref_mut() {
                        sess.quit();
                    }
                }
                HubAction::AutoUpdatesToggled(_) => {}
                HubAction::AvailableUpdateChanged(rel) => {
                    if let Some(ref mut notch) = self.notch {
                        notch.notify.available_update = rel;
                    }
                }
                HubAction::AccountSignOut => self.account.sign_out(),
                HubAction::AccountDelete => self.account.delete_account(),
                HubAction::ChooseIdentity { .. } => self.account.sync_now(),
            }
        }

        // 3. StreamViewer frames + actions
        let sv_actions = if let Some(ref mut sv) = self.stream_viewer {
            let frames = self.stream.drain_viewer_frames();
            for frame in frames {
                let _ = sv.submit_frame_async(
                    frame,
                    self.runtime_handle.as_ref(),
                    Arc::clone(&self.dispatcher) as Arc<dyn UiDispatcher>,
                );
            }
            if let Some(why) = self.stream.take_viewer_ended() {
                sv.ended(&mut self.engine, &why);
            }
            sv.step(&mut self.engine, now_s)
        } else {
            Vec::new()
        };
        for act in sv_actions {
            match act {
                StreamViewerAction::ToggleFullscreen(fs) => {
                    if let Some(sess) = session.as_deref_mut()
                        && let Some(win) = sess.window_mut(SurfaceRole::StreamViewer)
                    {
                        win.set_fullscreen(fs);
                    }
                }
                StreamViewerAction::BeginMoveDrag => {
                    if let Some(sess) = session.as_deref_mut()
                        && let Some(win) = sess.window_mut(SurfaceRole::StreamViewer)
                    {
                        win.begin_move_drag();
                    }
                }
                StreamViewerAction::Close => {
                    if let Some(sess) = session.as_deref_mut() {
                        self.close_surface(sess, SurfaceRole::StreamViewer);
                    }
                }
            }
        }

        // 4. StreamBadge viewer refresh + Stop action
        let badge_actions = if let Some(ref mut badge) = self.stream_badge {
            if self.stream.poll_badge_dirty() {
                let names = self.stream.viewer_names();
                badge.show_viewers(&mut self.engine, &names);
            }
            badge.take_actions()
        } else {
            Vec::new()
        };
        for act in badge_actions {
            match act {
                StreamBadgeAction::StopStream => {
                    self.stream.stop_stream();
                    if let Some(sess) = session.as_deref_mut() {
                        self.close_surface(sess, SurfaceRole::StreamBadge);
                    }
                }
            }
        }
    }

    fn execute_notch_commands(
        &mut self,
        cmds: Vec<NotchCommand>,
        session: &mut Option<&mut dyn HostSession>,
    ) {
        for cmd in cmds {
            match cmd {
                NotchCommand::OpenHubPage(page) => {
                    let norm = normalize_hub_page(&page);
                    if let Some(sess) = session.as_deref_mut() {
                        if let Some(ref mut notch) = self.notch {
                            notch.expanded_request = false;
                            notch.hovered = false;
                        }
                        self.apply_notch_state(Some(sess), true, self.last_step_s);
                        let _ = self.open_settings(sess, Some(&norm));
                    } else {
                        if let Some(ref mut notch) = self.notch {
                            notch.expanded_request = false;
                            notch.hovered = false;
                        }
                        self.apply_notch_state(None, true, self.last_step_s);
                        self.last_hub_page = Some(norm);
                    }
                }
                NotchCommand::OpenColorPicker => {
                    if let Some(sess) = session.as_deref_mut() {
                        let _ = self.trigger_color_picker(sess, false);
                    }
                }
                NotchCommand::SaveSettings => {
                    self.state.settings.save();
                    if let Some(ref mut hub) = self.hub {
                        hub.refresh_switch(
                            &mut self.engine,
                            SettingKey::MutePopOuts,
                            self.state.settings.mute_pop_outs,
                            &self.state.settings,
                            &self.platform,
                            self.last_step_s,
                        );
                    }
                }
                NotchCommand::OpenUpdater => {
                    if let Some(sess) = session.as_deref_mut() {
                        if let Some(ref mut notch) = self.notch {
                            notch.expanded_request = false;
                            notch.hovered = false;
                        }
                        self.apply_notch_state(Some(sess), true, self.last_step_s);
                        let _ = self.open_settings(sess, Some("updates"));
                    } else {
                        if let Some(ref mut notch) = self.notch {
                            notch.expanded_request = false;
                            notch.hovered = false;
                        }
                        self.apply_notch_state(None, true, self.last_step_s);
                        self.last_hub_page = Some("updates".into());
                    }
                }
                NotchCommand::Quit => {
                    self.should_quit = true;
                    if let Some(sess) = session.as_deref_mut() {
                        sess.quit();
                    }
                }
            }
        }
    }

    pub fn handle_event(
        &mut self,
        session: &mut dyn HostSession,
        event: HostEvent,
        now_s: f64,
    ) -> LoopControl {
        let handled_by_notch = match &event {
            HostEvent::Resized { role, .. }
            | HostEvent::PointerMove { role, .. }
            | HostEvent::PointerEnter { role, .. }
            | HostEvent::PointerLeave(role)
            | HostEvent::PointerDown { role, .. }
            | HostEvent::PointerUp { role, .. }
            | HostEvent::Wheel { role, .. }
            | HostEvent::KeyDown { role, .. }
            | HostEvent::TextInput { role, .. }
            | HostEvent::Focused { role, .. }
            | HostEvent::DragEnter { role, .. }
            | HostEvent::DragOver { role, .. }
            | HostEvent::DragLeave(role)
            | HostEvent::Drop { role, .. }
            | HostEvent::MenuSelected { role, .. }
            | HostEvent::MenuClosed(role) => *role == SurfaceRole::OverlayNotch,
            HostEvent::MonitorsChanged(_) => true,
            _ => false,
        };

        if let HostEvent::Resized {
            role,
            width,
            height,
            scale,
        } = &event
        {
            let _ = self.engine.resize_surface(*role, *width, *height, *scale);
        }

        let mut sess_opt = Some(session);
        if handled_by_notch {
            let cmds = if let Some(ref mut notch) = self.notch {
                notch.handle_event(
                    &event,
                    &mut self.engine,
                    &mut self.state,
                    &self.platform,
                    &mut *self.sharing,
                    &mut sess_opt,
                    self.dev_top,
                    now_s,
                );
                notch.take_commands()
            } else {
                Vec::new()
            };
            if !cmds.is_empty() {
                self.execute_notch_commands(cmds, &mut sess_opt);
            }
            if self.should_quit {
                return LoopControl::Exit;
            }
        }
        let session = sess_opt.expect("HostSession temporarily wrapped");

        match event {
            HostEvent::Resized {
                role,
                width,
                height,
                scale,
            } => {
                match role {
                    SurfaceRole::HubWindow => {
                        if let Some(ref mut hub) = self.hub {
                            hub.on_resized(&mut self.engine, width, height);
                        }
                    }
                    SurfaceRole::ColorPickerOverlay => {
                        if let Some(ref mut cp) = self.color_picker {
                            cp.on_resized(&mut self.engine, width, height, scale);
                        }
                    }
                    SurfaceRole::StreamViewer => {
                        if let Some(ref mut sv) = self.stream_viewer {
                            sv.on_resized(&mut self.engine, width, height);
                        }
                    }
                    SurfaceRole::OverlayNotch => {
                        self.reposition_stream_badge(session);
                    }
                    SurfaceRole::StreamBadge => {}
                }
                self.render_surface_tracked(role);
            }
            HostEvent::RedrawRequested(role) => {
                self.render_surface_tracked(role);
            }
            HostEvent::Moved { role, x, y } => {
                if role == SurfaceRole::HubWindow
                    && let Some(ref mut hub) = self.hub
                {
                    let scale = session
                        .window(SurfaceRole::HubWindow)
                        .map(|w| w.scale())
                        .unwrap_or(1.0);
                    hub.on_moved(&mut self.engine, x, y, scale, &self.state.settings);
                } else if role == SurfaceRole::OverlayNotch {
                    self.reposition_stream_badge(session);
                }
            }
            HostEvent::Focused { role, focused } if role != SurfaceRole::OverlayNotch => {
                match role {
                    SurfaceRole::HubWindow => {
                        let now_ms = SystemTime::now()
                            .duration_since(UNIX_EPOCH)
                            .map(|d| d.as_millis() as u64)
                            .unwrap_or(0);
                        if let Some(ref mut hub) = self.hub {
                            hub.on_focused(
                                &mut self.engine,
                                focused,
                                &self.state.settings,
                                &self.platform,
                                &mut *self.sharing,
                                now_ms,
                                now_s,
                            );
                        }
                    }
                    SurfaceRole::ColorPickerOverlay => {
                        if let Some(ref mut cp) = self.color_picker {
                            cp.on_focus(focused);
                        }
                    }
                    _ => {}
                }
            }
            HostEvent::MonitorsChanged(_) => {
                self.reposition_stream_badge(session);
            }
            HostEvent::PointerMove { role, x, y } | HostEvent::PointerEnter { role, x, y }
                if role != SurfaceRole::OverlayNotch =>
            {
                if role == SurfaceRole::ColorPickerOverlay
                    && let Some(ref mut cp) = self.color_picker
                {
                    cp.move_to(&mut self.engine, x, y);
                }
                self.engine.dispatch_pointer_move(role, x as f32, y as f32);
                let cursor = if role == SurfaceRole::ColorPickerOverlay {
                    holm_ui::CursorKind::Crosshair
                } else {
                    self.engine.resolve_cursor(role, x as f32, y as f32)
                };
                if let Some(win) = session.window_mut(role) {
                    win.set_cursor(cursor);
                }
            }
            HostEvent::PointerDown {
                role, x, y, button, ..
            } if role != SurfaceRole::OverlayNotch => {
                if role == SurfaceRole::ColorPickerOverlay
                    && let Some(ref mut cp) = self.color_picker
                {
                    cp.on_pointer_down(&mut self.engine, x, y, button);
                } else {
                    self.engine
                        .dispatch_pointer_down(role, x as f32, y as f32, button);
                }
            }
            HostEvent::PointerUp { role, x, y, button }
                if role != SurfaceRole::OverlayNotch =>
            {
                self.engine
                    .dispatch_pointer_up(role, x as f32, y as f32, button);
                if role == SurfaceRole::HubWindow
                    && let Some(ref mut hub) = self.hub
                {
                    hub.on_pointer_up(&mut self.engine, x, button, &self.state.settings);
                }
            }
            HostEvent::Wheel {
                role,
                x,
                y,
                dx,
                dy,
            } if role != SurfaceRole::OverlayNotch => {
                self.engine
                    .dispatch_wheel(role, x as f32, y as f32, dx as f32, dy as f32);
            }
            HostEvent::KeyDown {
                role,
                key,
                modifiers,
            } if role != SurfaceRole::OverlayNotch => {
                let hub_modal = role == SurfaceRole::HubWindow
                    && self.hub.as_ref().is_some_and(|h| h.dialog_open.is_some());
                if hub_modal {
                    if let Some(ref mut hub) = self.hub {
                        hub.on_key_down(
                            &mut self.engine,
                            key,
                            modifiers,
                            &self.state.settings,
                            &self.platform,
                        );
                    }
                } else {
                    let mut bridge = HostClipboardBridge(session.clipboard());
                    let res = self
                        .engine
                        .dispatch_key_down(role, key, modifiers, &mut bridge);
                    match role {
                        SurfaceRole::HubWindow => {
                            if let Some(ref mut hub) = self.hub
                                && (!res.handled || key == holm_ui::KeyCode::Escape)
                            {
                                hub.on_key_down(
                                    &mut self.engine,
                                    key,
                                    modifiers,
                                    &self.state.settings,
                                    &self.platform,
                                );
                            }
                        }
                        SurfaceRole::ColorPickerOverlay => {
                            if let Some(ref mut cp) = self.color_picker {
                                cp.on_key_down(&mut self.engine, key, modifiers);
                            }
                        }
                        SurfaceRole::StreamViewer => {
                            if let Some(ref mut sv) = self.stream_viewer {
                                sv.on_key_down(key);
                            }
                        }
                        _ => {}
                    }
                }
            }
            HostEvent::TextInput { role, text } if role != SurfaceRole::OverlayNotch => {
                let hub_modal = role == SurfaceRole::HubWindow
                    && self.hub.as_ref().is_some_and(|h| h.dialog_open.is_some());
                if !hub_modal {
                    let consumed = self.engine.dispatch_text_input(role, &text);
                    if !consumed
                        && role == SurfaceRole::HubWindow
                        && let Some(ref mut hub) = self.hub
                    {
                        hub.on_text_input(&mut self.engine, &text);
                    }
                }
            }
            HostEvent::Drop { role, paths, .. } if role != SurfaceRole::OverlayNotch => {
                self.sharing.handle_dropped_paths(&paths);
            }
            HostEvent::CloseRequested(role) => {
                if role == SurfaceRole::OverlayNotch {
                    if let Some(ref mut notch) = self.notch {
                        notch.stop_services();
                    }
                    session.quit();
                    return LoopControl::Exit;
                }
                if role == SurfaceRole::HubWindow
                    && let Some(ref mut hub) = self.hub
                {
                    hub.request_close(&mut self.engine, &self.state.settings, &self.platform);
                } else {
                    self.close_surface(session, role);
                }
            }
            HostEvent::Closed(role) => {
                if self.open_surfaces.contains_key(&role) {
                    self.close_surface(session, role);
                }
            }
            HostEvent::TimerDue | HostEvent::Wakeup => {}
            HostEvent::Quit => {
                if let Some(ref mut notch) = self.notch {
                    notch.stop_services();
                }
                return LoopControl::Exit;
            }
            _ => {}
        }
        self.step_frame_with_session(Some(session), now_s);
        if self.should_quit {
            LoopControl::Exit
        } else {
            LoopControl::Continue
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::host::HostEventLoop;
    use crate::host::headless::HeadlessHostDriver;

    #[test]
    fn app_ui_dispatcher_check_access_post_and_cross_thread_invoke() {
        let mut ev_loop = HostEventLoop::new(Box::new(HeadlessHostDriver::new()));
        let dispatcher = Arc::new(AppUiDispatcher::new(
            std::thread::current().id(),
            ev_loop.wake_queue(),
            ev_loop.waker(),
        ));

        assert!(dispatcher.check_access());

        // Same-thread invoke runs inline
        let inline_ran = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let ir = Arc::clone(&inline_ran);
        dispatcher.invoke(Box::new(move || {
            ir.store(true, std::sync::atomic::Ordering::SeqCst);
        }));
        assert!(inline_ran.load(std::sync::atomic::Ordering::SeqCst));

        // Background-thread invoke posts, wakes HostEventLoop, and blocks until UI thread runs it
        let disp_bg = Arc::clone(&dispatcher);
        let bg_ran = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let br = Arc::clone(&bg_ran);
        let br_inner = Arc::clone(&bg_ran);
        let handle = std::thread::spawn(move || {
            assert!(!disp_bg.check_access());
            disp_bg.invoke(Box::new(move || {
                br_inner.store(true, std::sync::atomic::Ordering::SeqCst);
            }));
            assert!(br.load(std::sync::atomic::Ordering::SeqCst));
        });

        ev_loop.step_once(
            |_, _| Some(Duration::from_millis(200)),
            |sess, _| {
                sess.quit();
                LoopControl::Exit
            },
        );
        handle.join().unwrap();
        assert!(bg_ran.load(std::sync::atomic::Ordering::SeqCst));
    }

    #[test]
    fn window_registry_opens_all_5_surface_roles_and_trims_on_hub_close() {
        let mut ev_loop = HostEventLoop::new(Box::new(HeadlessHostDriver::new()));
        let dispatcher = Arc::new(AppUiDispatcher::new(
            std::thread::current().id(),
            ev_loop.wake_queue(),
            ev_loop.waker(),
        ));
        let mut reg = WindowRegistry::new(
            RenderBackend::ForceCpu,
            PlatformServices::none(),
            dispatcher,
            AppSettings::default(),
            0,
        );

        let sess = ev_loop.session_mut();
        reg.open_notch(sess).unwrap();
        reg.open_settings(sess, Some("general")).unwrap();
        reg.open_color_picker(sess).unwrap();
        reg.open_stream_viewer(sess, "Alice").unwrap();
        reg.open_stream_badge(sess).unwrap();

        assert_eq!(reg.open_surfaces.len(), 5);
        assert_eq!(reg.engine.surfaces.len(), 5);
        assert_eq!(reg.last_hub_page.as_deref(), Some("general"));
        assert!(reg.engine.scene(SurfaceRole::OverlayNotch).is_some());

        reg.close_surface(sess, SurfaceRole::HubWindow);
        assert_eq!(reg.open_surfaces.len(), 4);
        assert!(!reg.open_surfaces.contains_key(&SurfaceRole::HubWindow));
    }

    #[test]
    fn window_registry_timer_due_steps_tween_once() {
        use std::sync::atomic::AtomicUsize;

        let mut ev_loop = HostEventLoop::new(Box::new(HeadlessHostDriver::new()));
        let dispatcher = Arc::new(AppUiDispatcher::new(
            std::thread::current().id(),
            ev_loop.wake_queue(),
            ev_loop.waker(),
        ));
        let mut reg = WindowRegistry::new(
            RenderBackend::ForceCpu,
            PlatformServices::none(),
            dispatcher,
            AppSettings::default(),
            0,
        );
        reg.open_notch(ev_loop.session_mut()).unwrap();

        let apply_calls = Arc::new(AtomicUsize::new(0));
        let calls_ref = Arc::clone(&apply_calls);
        reg.engine.motion.start_tween(
            1,
            "opacity",
            holm_ui::TweenSpec {
                from: 0.0,
                to: 1.0,
                start_s: 1.0,
                delay_s: 0.0,
                duration_s: 1.0,
                ease: holm_ui::TweenEase::Linear,
            },
            Box::new(move |_| {
                calls_ref.fetch_add(1, Ordering::SeqCst);
            }),
            None,
        );
        let before = apply_calls.load(Ordering::SeqCst);
        let ctrl = reg.handle_event(ev_loop.session_mut(), HostEvent::TimerDue, 1.25);
        assert_eq!(ctrl, LoopControl::Continue);
        let after = apply_calls.load(Ordering::SeqCst);
        assert_eq!(after - before, 1);
    }

    #[test]
    fn dispatcher_drain_wake_queue_clears_stale_wake_and_invoke_unblocks_on_drop() {
        let mut ev_loop = HostEventLoop::new(Box::new(HeadlessHostDriver::new()));
        let dispatcher = Arc::new(AppUiDispatcher::new(
            std::thread::current().id(),
            ev_loop.wake_queue(),
            ev_loop.waker(),
        ));

        // 1. post() + drain_wake_queue() must clear the backend wake flag so step_once(..., None) blocks
        let posted = Arc::new(AtomicBool::new(false));
        let posted_inner = Arc::clone(&posted);
        dispatcher.post(Box::new(move || {
            posted_inner.store(true, Ordering::SeqCst);
        }));
        assert_eq!(ev_loop.drain_wake_queue(), 1);
        assert!(posted.load(Ordering::SeqCst));

        let future_disp = Arc::clone(&dispatcher);
        let future_ran = Arc::new(AtomicBool::new(false));
        let future_inner = Arc::clone(&future_ran);
        let bg_wake = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(60));
            future_disp.post(Box::new(move || {
                future_inner.store(true, Ordering::SeqCst);
            }));
        });

        let start = std::time::Instant::now();
        let mut seen = Vec::new();
        let ctrl = ev_loop.step_once(
            |_, _| None,
            |sess, ev| {
                seen.push(ev);
                sess.quit();
                LoopControl::Exit
            },
        );
        let elapsed = start.elapsed();
        bg_wake.join().unwrap();
        assert_eq!(ctrl, LoopControl::Exit);
        assert_eq!(seen, vec![HostEvent::Wakeup]);
        assert!(future_ran.load(Ordering::SeqCst));
        assert!(
            elapsed >= Duration::from_millis(40),
            "expected step_once to block until real future wake, woke in {elapsed:?}"
        );

        // 2. invoke() waiting in queue unblocks promptly when HostEventLoop drops,
        //    and invoke() called after HostEventLoop drop returns immediately.
        let disp_queued = Arc::clone(&dispatcher);
        let (entered_tx, entered_rx) = sync_channel::<()>(1);
        let (done_tx, done_rx) = sync_channel::<()>(1);
        let queued_handle = std::thread::spawn(move || {
            let _ = entered_tx.send(());
            disp_queued.invoke(Box::new(|| {}));
            let _ = done_tx.send(());
        });
        entered_rx.recv().unwrap();
        std::thread::sleep(Duration::from_millis(20));
        drop(ev_loop);
        done_rx
            .recv_timeout(Duration::from_millis(500))
            .expect("queued invoke() must unblock when HostEventLoop drops");
        queued_handle.join().unwrap();

        let disp_after = Arc::clone(&dispatcher);
        let (after_tx, after_rx) = sync_channel::<()>(1);
        let after_handle = std::thread::spawn(move || {
            disp_after.invoke(Box::new(|| {}));
            let _ = after_tx.send(());
        });
        after_rx
            .recv_timeout(Duration::from_millis(500))
            .expect("invoke() after HostEventLoop drop must return immediately");
        after_handle.join().unwrap();
    }
}

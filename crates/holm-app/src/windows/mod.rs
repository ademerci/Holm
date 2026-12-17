//! Multi-window surface registry (`WindowRegistry` across 6 `SurfaceRole`s),
//! `AppUiDispatcher` (`holm_platform::UiDispatcher`), and M5a <-> M5b / M5a-3/4/5 hooks.

pub mod notch;
pub mod overlays;
pub mod qr_snip;
pub mod settings;
pub mod shortcut_window;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::sync_channel;
use std::sync::{Arc, Mutex};
use std::thread::ThreadId;
use std::time::Duration;

use holm_core::design::Designs;
use holm_core::layout::NotchPlacement;
use holm_core::settings::AppSettings;
use holm_core::spring::Spring;
use holm_core::tools::achievements::AchievementBook;
use holm_platform::{ClipPrivacy, NativeWindow, PlatformServices, ScreenImage, UiDispatcher};
use holm_ui::{
    Color32, DirtyFlags, GifCache, GifPlayer, Look, RenderBackend, SurfaceRole, UiEngine,
    VerityCue,
};

use crate::host::{
    FileFilterSpec, FilePickPurpose, FilePickerOptions, HostBackendKind, HostClipboardBridge, HostError,
    HostEvent, HostSession, HostWaker, HostWindowSpec, LoopControl, ResizeEdge, WakeQueue,
    compute_wait_timeout,
};
use crate::social::call_window::{
    CALL_WINDOW_HEIGHT, CALL_WINDOW_MIN_HEIGHT, CALL_WINDOW_MIN_WIDTH, CALL_WINDOW_WIDTH,
    CallWindowController, CallWindowSnapshot,
};
use crate::state::{
    AccountHooks, AppContext, AppState, BASE_WIDTH, HubDialogRequest, NoAccountHooks,
    NoSharingHooks, NoStreamHooks, SharingHooks, SocialCommand, StreamHooks, needed_window_height,
    timers,
};
use self::notch::shape::NotchShape;
use self::notch::{NotchCommand, NotchWindow};
use self::overlays::{
    ColorPickerAction, ColorPickerWindow, StreamBadgeAction, StreamBadgeWindow,
    StreamViewerAction, StreamViewerWindow, compute_badge_position,
};
use self::qr_snip::{QrSnipAction, QrSnipWindow};
use self::settings::{DialogKind, HubAction, HubDialogSpec, SettingsWindow, normalize_hub_page};
use self::settings::social_shell::ProfilePageController;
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

/// Coordinates the 6 `SurfaceRole` windows (`OverlayNotch`, `HubWindow`, `ColorPickerOverlay`,
/// `StreamViewer`, `StreamBadge`, `CallWindow`) over `UiEngine` and `HostSession`.
/// The picture types a profile picture may be.
fn image_filter() -> FileFilterSpec {
    FileFilterSpec {
        name: "Images".to_string(),
        extensions: ["jpg", "jpeg", "png", "bmp", "gif", "webp"].map(String::from).to_vec(),
    }
}

pub struct WindowRegistry {
    pub engine: UiEngine,
    pub platform: PlatformServices,
    pub dispatcher: Arc<AppUiDispatcher>,
    pub state: AppState,
    pub open_surfaces: HashMap<SurfaceRole, NativeWindow>,
    pub notch: Option<NotchWindow>,
    pub hub: Option<SettingsWindow>,
    pub color_picker: Option<ColorPickerWindow>,
    pub qr_snip: Option<QrSnipWindow>,
    pub stream_viewer: Option<StreamViewerWindow>,
    pub stream_badge: Option<StreamBadgeWindow>,
    pub call_window: Option<Arc<CallWindowController>>,
    pub gif_cache: Arc<GifCache>,
    pub achievements: Arc<Mutex<AchievementBook>>,
    pub backend_kind: HostBackendKind,
    pub runtime_handle: Option<tokio::runtime::Handle>,
    pub sharing: Box<dyn SharingHooks>,
    pub account: Box<dyn AccountHooks>,
    pub stream: Box<dyn StreamHooks>,
    pub dev_top: i32,
    pub selftest_mode: bool,
    pub last_hub_page: Option<String>,
    last_step_s: f64,
    /// Whether an animation was still running when the last frame step ended.
    animating_after_step: bool,
    last_badge_pos: Option<(i32, i32)>,
    last_hub_pos: Option<(i32, i32)>,
    last_call_pos: Option<(i32, i32)>,
    call_window_snapshot: Option<CallWindowSnapshot>,
    call_window_size: Option<(u32, u32)>,
    call_window_fullscreen: bool,
    color_picker_from_tool: bool,
    hub_hidden_for_capture: bool,
    pending_task_actions: Arc<Mutex<Vec<(String, usize)>>>,
    deferred_social_commands: Vec<SocialCommand>,
    render_counts: [u64; 6],
    should_quit: bool,
    /// What `sharing` was last told the person is doing: it hears only of a change.
    shared_activity: Option<holm_core::sharing::friends::FriendActivity>,
}

impl WindowRegistry {
    const fn role_index(role: SurfaceRole) -> usize {
        match role {
            SurfaceRole::OverlayNotch => 0,
            SurfaceRole::HubWindow => 1,
            SurfaceRole::ColorPickerOverlay => 2,
            SurfaceRole::StreamViewer => 3,
            SurfaceRole::StreamBadge => 4,
            SurfaceRole::CallWindow => 5,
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
            qr_snip: None,
            stream_viewer: None,
            stream_badge: None,
            call_window: None,
            gif_cache: Arc::new(GifCache::new()),
            achievements: Arc::new(Mutex::new(AchievementBook::new(None))),
            backend_kind: HostBackendKind::Headless,
            runtime_handle: None,
            sharing: Box::new(NoSharingHooks),
            account: Box::new(NoAccountHooks),
            stream: Box::new(NoStreamHooks),
            dev_top,
            selftest_mode: false,
            last_hub_page: None,
            last_step_s: 0.0,
            animating_after_step: false,
            last_badge_pos: None,
            last_hub_pos: None,
            last_call_pos: None,
            call_window_snapshot: None,
            call_window_size: None,
            call_window_fullscreen: false,
            color_picker_from_tool: false,
            hub_hidden_for_capture: false,
            pending_task_actions: Arc::new(Mutex::new(Vec::new())),
            deferred_social_commands: Vec::new(),
            render_counts: [0; 6],
            should_quit: false,
            shared_activity: None,
        }
    }

    pub fn set_achievements(&mut self, achievements: Arc<Mutex<AchievementBook>>) {
        self.achievements = achievements;
        if let Some(ref mut notch) = self.notch {
            notch.set_achievements(Arc::clone(&self.achievements));
        }
    }

    pub fn app_context(&self) -> AppContext {
        AppContext {
            platform: self.platform.clone(),
            dispatcher: Arc::clone(&self.dispatcher) as Arc<dyn UiDispatcher>,
            runtime_handle: self.runtime_handle.clone(),
            gif_cache: Arc::clone(&self.gif_cache),
            achievements: Arc::clone(&self.achievements),
            settings: self.state.settings.clone(),
            selftest_mode: self.selftest_mode,
        }
    }

    pub fn install_social_hooks(
        &mut self,
        sharing: Box<dyn SharingHooks>,
        account: Box<dyn AccountHooks>,
        stream: Box<dyn StreamHooks>,
        start_hooks: bool,
    ) {
        self.sharing = sharing;
        self.account = account;
        self.stream = stream;
        self.shared_activity = None;
        if start_hooks && !self.selftest_mode {
            let ctx = self.app_context();
            self.sharing.start(&ctx);
            self.account.start(&ctx);
            self.engine
                .motion
                .set_timer(timers::TIMER_SOCIAL_1S, 1.0, true, self.last_step_s);
        }
    }

    pub fn shutdown_services(&mut self) {
        self.stream.stop_stream();
        self.sharing.stop();
        self.account.stop();
        if let Some(ref mut notch) = self.notch {
            notch.stop_services();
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
        self.sharing.merge_owned_settings(&mut self.state.settings);
        let shape = self.state.resolve_shape();
        let h = needed_window_height(shape.height, shape.scale) as u32;
        let w = BASE_WIDTH as u32;

        let mut spec = HostWindowSpec::for_role(SurfaceRole::OverlayNotch, w, h);
        if let Some(mon) = session.primary_monitor() {
            // Wayland monitor bounds and layer-shell margins are logical; X11/Win32 use pixels.
            let scaled_w = if self.backend_kind == HostBackendKind::Wayland {
                w as i32
            } else {
                (f64::from(w) * mon.scale).round() as i32
            };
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
            self.selftest_mode,
            self.last_step_s,
        );
        notch_win.selftest_mode = self.selftest_mode;
        notch_win.set_achievements(Arc::clone(&self.achievements));
        notch_win.set_runtime_handle(self.runtime_handle.clone());
        notch_win.start_services(&self.platform, self.runtime_handle.as_ref());
        self.notch = Some(notch_win);
        if let Some(mon) = NotchShape::chosen_screen(session, &self.state.settings)
            .or_else(|| session.primary_monitor())
        {
            self.stream.set_capture_area(
                mon.bounds_px.x,
                mon.bounds_px.y,
                mon.bounds_px.width,
                mon.bounds_px.height,
            );
        }
        self.render_surface_tracked(SurfaceRole::OverlayNotch);
        Ok(native)
    }

    pub fn open_settings(
        &mut self,
        session: &mut dyn HostSession,
        initial_page: Option<&str>,
    ) -> Result<NativeWindow, HostError> {
        self.sharing.merge_owned_settings(&mut self.state.settings);
        let normalized = initial_page.map(normalize_hub_page);
        if let Some(ref page) = normalized {
            self.last_hub_page = Some(page.clone());
        }
        let avail_update = self
            .notch
            .as_ref()
            .and_then(|n| {
                n.updates
                    .flow
                    .available_update
                    .clone()
                    .or_else(|| n.notify.available_update.clone())
            });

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

        let initial_hub_pos = spec.position;
        let native = session.create_window(spec)?;
        self.last_hub_pos = initial_hub_pos;
        // Glass designs blur what's behind where the system can (C# SettingsWindow.cs:128).
        if (self.state.look.prism || self.state.look.current.glass)
            && let Some(win) = session.window_mut(SurfaceRole::HubWindow)
        {
            win.set_blur_behind(true);
        }
        let scale = session
            .window(SurfaceRole::HubWindow)
            .map(|win| win.scale())
            .unwrap_or(1.0);
        self.engine
            .attach_surface(SurfaceRole::HubWindow, native, w, h, scale)
            .map_err(|e| HostError::Window(e.to_string()))?;
        self.open_surfaces.insert(SurfaceRole::HubWindow, native);

        self.engine
            .motion
            .set_timer_enabled(timers::TIMER_TRIM_MEM, false, self.last_step_s);

        let totp_store = self
            .notch
            .as_ref()
            .map(|n| Arc::clone(&n.tools.totp.store));
        let hub = SettingsWindow::build_with_store(
            &mut self.engine,
            &self.state.settings,
            &self.platform,
            &mut *self.sharing,
            &mut *self.account,
            normalized.as_deref(),
            avail_update,
            work_h as f32,
            totp_store,
        );
        self.hub = Some(hub);
        if self.stream.is_streaming() {
            self.update_stream_exclusion_and_mask(Some(session));
        }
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

        if let Some(qs) = self.qr_snip.take() {
            qs.release_textures(&mut self.engine.textures);
        }
        let cp = ColorPickerWindow::build(&mut self.engine, shot, w, h, scale, for_design_page);
        self.color_picker = Some(cp);
        if let Some(win) = session.window_mut(SurfaceRole::ColorPickerOverlay) {
            win.set_cursor(holm_ui::CursorKind::Crosshair);
            win.activate();
        }
        self.render_surface_tracked(SurfaceRole::ColorPickerOverlay);
        Ok(native)
    }

    pub fn trigger_qr_snip(
        &mut self,
        session: &mut dyn HostSession,
    ) -> Result<Option<NativeWindow>, HostError> {
        if let Some(&existing) = self.open_surfaces.get(&SurfaceRole::ColorPickerOverlay) {
            if let Some(win) = session.window_mut(SurfaceRole::ColorPickerOverlay) {
                win.activate();
            }
            return Ok(Some(existing));
        }

        if let Some(win) = session.window_mut(SurfaceRole::HubWindow) {
            win.set_visible(false);
            self.hub_hidden_for_capture = true;
        }

        let mon = session.primary_monitor();
        let (x, y, w, h) = mon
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

        let Some(shot) = self.capture_screen_sync(x, y, w, h) else {
            if self.hub_hidden_for_capture {
                self.hub_hidden_for_capture = false;
                if let Some(win) = session.window_mut(SurfaceRole::HubWindow) {
                    win.set_visible(true);
                    win.activate();
                }
            }
            if let Some(ref mut notch) = self.notch {
                notch.notify.show_peek(
                    "Can't scan QR codes right now",
                    "",
                    4.0,
                    self.last_step_s,
                    &mut self.engine.motion,
                );
            }
            return Ok(None);
        };

        let win = self.open_qr_snip_with_image(session, shot)?;
        Ok(Some(win))
    }

    pub fn open_qr_snip_with_image(
        &mut self,
        session: &mut dyn HostSession,
        shot: ScreenImage,
    ) -> Result<NativeWindow, HostError> {
        if let Some(&existing) = self.open_surfaces.get(&SurfaceRole::ColorPickerOverlay) {
            if let Some(win) = session.window_mut(SurfaceRole::ColorPickerOverlay) {
                win.activate();
            }
            return Ok(existing);
        }
        if let Some(cp) = self.color_picker.take() {
            cp.release_textures(&mut self.engine.textures);
        }
        let mon = session.primary_monitor();
        let (w, h, scale) = mon
            .as_ref()
            .map(|m| {
                (
                    ((f64::from(m.bounds_px.width) / m.scale.max(0.5)).round() as u32).max(1),
                    ((f64::from(m.bounds_px.height) / m.scale.max(0.5)).round() as u32).max(1),
                    m.scale.max(0.5),
                )
            })
            .unwrap_or((shot.width.max(1) as u32, shot.height.max(1) as u32, 1.0));
        let mut spec = HostWindowSpec::for_role(SurfaceRole::ColorPickerOverlay, w, h);
        if let Some(m) = mon {
            spec.position = Some((m.bounds_px.x, m.bounds_px.y));
        }
        let native = session.create_window(spec)?;
        let scale = session
            .window(SurfaceRole::ColorPickerOverlay)
            .map(|win| win.scale())
            .unwrap_or(scale);
        self.engine
            .attach_surface(SurfaceRole::ColorPickerOverlay, native, w, h, scale)
            .map_err(|e| HostError::Window(e.to_string()))?;
        self.open_surfaces
            .insert(SurfaceRole::ColorPickerOverlay, native);

        let qs = QrSnipWindow::build(&mut self.engine, shot, w, h, scale);
        self.qr_snip = Some(qs);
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
        self.open_stream_viewer_with_color(session, friend, Color32(0xFF0A_84FF))
    }

    pub fn open_stream_viewer_with_color(
        &mut self,
        session: &mut dyn HostSession,
        friend: &str,
        face_fill: Color32,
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
            face_fill,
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
        let is_wayland = self.backend_kind == HostBackendKind::Wayland;
        let win_w = if is_wayland {
            BASE_WIDTH.round() as i32
        } else {
            (BASE_WIDTH * mon.scale).round() as i32
        };
        let notch_left = NotchPlacement::left(
            mon.bounds_px.x,
            mon.bounds_px.x + mon.bounds_px.width,
            win_w,
            self.state.settings.notch_position,
        );
        let center_x = notch_left + win_w / 2;
        let mut badge_mon = mon;
        if is_wayland {
            // Wayland monitor bounds and layer-shell margins are logical.
            badge_mon.scale = 1.0;
        }
        Some(compute_badge_position(
            &badge_mon,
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
        let reconnecting = self.stream.has_reconnecting_viewers();
        let badge = StreamBadgeWindow::build_with_reconnecting(&mut self.engine, &names, reconnecting);
        self.stream_badge = Some(badge);
        if let Some(scene) = self.engine.scene_mut(SurfaceRole::StreamBadge) {
            let root = scene.root;
            self.stream.build_stream_badge(scene, root);
        }
        self.render_surface_tracked(SurfaceRole::StreamBadge);
        Ok(native)
    }

    pub fn open_call_window(
        &mut self,
        session: &mut dyn HostSession,
        ctrl: Arc<CallWindowController>,
    ) -> Result<NativeWindow, HostError> {
        if let Some(&existing) = self.open_surfaces.get(&SurfaceRole::CallWindow) {
            if self
                .call_window
                .as_ref()
                .is_some_and(|cur| Arc::ptr_eq(cur, &ctrl))
            {
                if let Some(win) = session.window_mut(SurfaceRole::CallWindow) {
                    win.activate();
                }
                return Ok(existing);
            }
            self.close_surface(session, SurfaceRole::CallWindow);
        }

        ctrl.set_dispatcher(Arc::clone(&self.dispatcher) as Arc<dyn UiDispatcher>);
        let snap = ctrl.snapshot();
        let mon = session.primary_monitor();
        let work_w = mon
            .as_ref()
            .map(|m| (f64::from(m.work_area_px.width) / m.scale.max(0.5)).floor() as u32)
            .unwrap_or(1280);
        let work_h = mon
            .as_ref()
            .map(|m| (f64::from(m.work_area_px.height) / m.scale.max(0.5)).floor() as u32)
            .unwrap_or(900);
        let w = (CALL_WINDOW_WIDTH as u32)
            .min(work_w.saturating_sub(32).max(CALL_WINDOW_MIN_WIDTH as u32));
        let h = (CALL_WINDOW_HEIGHT as u32)
            .min(work_h.saturating_sub(64).max(CALL_WINDOW_MIN_HEIGHT as u32));

        let mut spec = HostWindowSpec::for_role(SurfaceRole::CallWindow, w, h);
        spec.title = snap.title.clone();
        spec.fullscreen = snap.fullscreen;
        if let Some(m) = mon {
            let pw = (f64::from(w) * m.scale).round() as i32;
            let ph = (f64::from(h) * m.scale).round() as i32;
            let x = m.work_area_px.x + (m.work_area_px.width - pw) / 2;
            let y = m.work_area_px.y + (m.work_area_px.height - ph) / 2;
            spec.position = Some((x, y));
        }

        let initial_pos = spec.position;
        let native = session.create_window(spec)?;
        self.last_call_pos = initial_pos;
        let scale = session
            .window(SurfaceRole::CallWindow)
            .map(|win| win.scale())
            .unwrap_or(1.0);
        self.engine
            .attach_surface(SurfaceRole::CallWindow, native, w, h, scale)
            .map_err(|e| HostError::Window(e.to_string()))?;
        self.open_surfaces.insert(SurfaceRole::CallWindow, native);
        self.call_window = Some(Arc::clone(&ctrl));
        self.call_window_fullscreen = snap.fullscreen;
        if snap.fullscreen
            && let Some(win) = session.window_mut(SurfaceRole::CallWindow)
        {
            win.set_fullscreen(true);
        }
        self.render_call_window_scene(&ctrl);
        if self.stream.is_streaming() {
            self.update_stream_exclusion_and_mask(Some(session));
        }
        self.render_surface_tracked(SurfaceRole::CallWindow);
        Ok(native)
    }

    fn render_call_window_scene(&mut self, ctrl: &Arc<CallWindowController>) {
        let font = self.state.look.font_key().to_string();
        let snap = ctrl.snapshot();
        if let Some(surf) = self.engine.surfaces.get_mut(&SurfaceRole::CallWindow) {
            let w = surf.width;
            let h = surf.height;
            ctrl.render_scene(
                &mut surf.scene,
                Some(&mut self.engine.textures),
                w as f32,
                h as f32,
                &font,
            );
            self.call_window_snapshot = Some(snap);
            self.call_window_size = Some((w, h));
        }
    }

    pub fn close_surface(&mut self, session: &mut dyn HostSession, role: SurfaceRole) {
        match role {
            SurfaceRole::HubWindow => {
                self.last_hub_pos = None;
                if let Some(mut hub) = self.hub.take() {
                    if let Some(ref mut net) = hub.network_page {
                        net.detach();
                    }
                    if let Some(ref upd) = hub.updates_page {
                        upd.detach();
                    }
                    hub.release_textures(&mut self.engine.textures);
                }
                let players = self.sharing.active_gif_players();
                let refs: Vec<&GifPlayer> = players.iter().collect();
                GifPlayer::release_decoded(&self.gif_cache, &refs, &mut self.engine.textures);
                self.engine
                    .motion
                    .set_timer_enabled(timers::TIMER_HUB_GIF_40MS, false, self.last_step_s);
                self.engine
                    .motion
                    .set_timer_enabled(timers::TIMER_HUB_TOTP_1S, false, self.last_step_s);
                self.sharing.on_hub_closed();
                // The chat's avatars it just retired go now, not when the hub opens again.
                let now_ms = (self.last_step_s.max(0.0) * 1000.0).round() as u64;
                let _ = self.sharing.tick_gifs(now_ms, &mut self.engine.textures);
            }
            SurfaceRole::ColorPickerOverlay => {
                if let Some(cp) = self.color_picker.take() {
                    cp.release_textures(&mut self.engine.textures);
                }
                if let Some(qs) = self.qr_snip.take() {
                    qs.release_textures(&mut self.engine.textures);
                }
                self.color_picker_from_tool = false;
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
            SurfaceRole::CallWindow => {
                self.last_call_pos = None;
                self.call_window_snapshot = None;
                self.call_window_size = None;
                self.call_window_fullscreen = false;
                if let Some(ctrl) = self.call_window.take() {
                    ctrl.release_textures(&mut self.engine.textures);
                    ctrl.mark_closed_by_user();
                }
            }
            SurfaceRole::OverlayNotch => {}
        }

        self.open_surfaces.remove(&role);
        self.engine.detach_surface(role);
        session.close_window(role);

        if role == SurfaceRole::HubWindow {
            self.engine.motion.set_timer(
                timers::TIMER_TRIM_MEM,
                notch::feeds::MEMORY_REST_S,
                true,
                self.last_step_s,
            );
            if self.stream.is_streaming() {
                self.update_stream_exclusion_and_mask(Some(session));
            }
        } else if role == SurfaceRole::ColorPickerOverlay {
            if std::mem::take(&mut self.hub_hidden_for_capture)
                && let Some(win) = session.window_mut(SurfaceRole::HubWindow)
            {
                win.set_visible(true);
                win.activate();
            }
            if self.notch.is_some() {
                self.apply_notch_state(Some(session), false, self.last_step_s);
            }
        } else if matches!(role, SurfaceRole::StreamBadge | SurfaceRole::CallWindow)
            && self.stream.is_streaming()
        {
            self.update_stream_exclusion_and_mask(Some(session));
        }
    }

    pub fn next_wait_timeout(&self, now_s: f64) -> Option<Duration> {
        // One frame per period counted from the last frame's start, not an 8 ms sleep after
        // each frame: that made the period "draw time + 8 ms", uneven and slower than needed.
        // Springs and tweens take 60 fps; scene controls as often as they ask (snow: 30 fps).
        const FRAME_S: f64 = 1.0 / 60.0;
        let period = if self.engine.motion.needs_animation_frames() {
            Some(FRAME_S)
        } else {
            self.engine
                .surfaces
                .values()
                .filter_map(|s| s.scene.frame_interval_s())
                .reduce(f64::min)
                .map(|i| i.max(FRAME_S))
        };
        if let Some(period) = period {
            let mut wait = (self.last_step_s + period - now_s).clamp(0.0, period);
            if let Some(deadline) = self.engine.motion.next_timer_deadline_s() {
                wait = wait.min((deadline - now_s).max(0.0));
            }
            return Some(std::time::Duration::from_secs_f64(wait));
        }
        compute_wait_timeout(false, self.engine.motion.next_timer_deadline_s(), now_s)
    }

    pub fn apply_notch_state(
        &mut self,
        mut session: Option<&mut dyn HostSession>,
        animate: bool,
        now_s: f64,
    ) {
        if let Some(ref mut notch) = self.notch {
            self.sharing.merge_owned_settings(&mut self.state.settings);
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
        // The first frame after a rest takes no time step: the springs were retargeted just now,
        // and stepping them by the idle gap (up to 50 ms) made the notch pop a third open at once.
        let dt_s = if self.last_step_s > 0.0 && self.animating_after_step {
            (now_s - self.last_step_s).clamp(0.0, 0.05)
        } else {
            0.0
        };
        self.last_step_s = now_s;

        let fired = self.engine.motion.fire_due_timers(now_s);
        self.engine.step_tooltips(now_s);
        for timer_id in &fired {
            match *timer_id {
                timers::TIMER_TRIM_MEM => {
                    self.engine
                        .motion
                        .set_timer_enabled(timers::TIMER_TRIM_MEM, false, now_s);
                    if self.hub.is_none() && !self.notch.as_ref().is_some_and(|n| n.hovered) {
                        self.engine.trim_memory();
                    }
                }
                timers::TIMER_SOCIAL_1S => {
                    let now_ms = (now_s.max(0.0) * 1000.0).round() as u64;
                    self.sharing.on_tick(now_ms);
                    self.stream.on_tick(now_s);
                }
                _ => {}
            }
        }
        self.drain_settings_sync_commands(&mut session, now_s);
        if let Some(ref mut notch) = self.notch {
            self.sharing.merge_owned_settings(&mut self.state.settings);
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
        self.animating_after_step = self.engine.motion.needs_animation_frames();
        let cmds = if let Some(ref mut notch) = self.notch {
            self.sharing.merge_owned_settings(&mut self.state.settings);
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
        if let Some(ref mut notch) = self.notch {
            let act = notch.compute_activity(self.stream.is_streaming());
            if act != self.shared_activity {
                self.shared_activity.clone_from(&act);
                self.sharing.set_my_activity(act);
            }
        }
        if let Some(sess) = session.as_deref_mut() {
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
                | SurfaceRole::StreamBadge
                | SurfaceRole::CallWindow => false,
            };
            if scene_dirty || surface_motion {
                self.render_surface_tracked(role);
            }
        }
        // The IME's windows follow the caret just painted (Win32; the others ignore it).
        if let Some(sess) = session {
            for (role, surf) in &self.engine.surfaces {
                if let Some(win) = sess.window_mut(*role) {
                    win.set_ime_caret(surf.scene.ime_caret);
                }
            }
        }
    }

    /// The resize grip under the pointer in the hub or stream viewer, borderless windows the
    /// window manager can't resize by itself (`SettingsWindow.AddResizeGrips`).
    fn resize_grip(&self, role: SurfaceRole, x: f64, y: f64) -> Option<ResizeEdge> {
        // Win32 hit-tests the same grips in `WM_NCHITTEST` (and knows when it is maximized).
        if self.backend_kind == HostBackendKind::Win32 {
            return None;
        }
        let resizable = match role {
            SurfaceRole::HubWindow => true,
            SurfaceRole::StreamViewer => !self.stream_viewer.as_ref().is_some_and(|sv| sv.fullscreen),
            _ => false,
        };
        if !resizable {
            return None;
        }
        // The size the scene was laid out at: the pointer's coordinates are in the same space.
        let surf = self.engine.surfaces.get(&role)?;
        let (w, h) = (surf.width, surf.height);
        ResizeEdge::at(x, y, f64::from(w), f64::from(h), ResizeEdge::EDGE, ResizeEdge::CORNER)
    }

    fn step_secondary_windows(
        &mut self,
        session: &mut Option<&mut dyn HostSession>,
        now_s: f64,
    ) {
        let now_ms = (now_s.max(0.0) * 1000.0).round() as u64;
        let notch_hidden = self.state.inputs.hidden_for_fullscreen
            || self
                .notch
                .as_ref()
                .is_some_and(|n| n.hot_key.hidden_by_choice(&self.state.settings));
        self.sharing.set_notch_hidden(notch_hidden);
        self.sharing.on_tick(now_ms);
        self.stream.on_tick(now_s);
        // Every frame ticks them anyway; the 1 s timer only wakes the loop while a deadline waits.
        let social_tick = self.sharing.needs_tick() || self.stream.needs_tick();
        self.engine
            .motion
            .set_timer_enabled(timers::TIMER_SOCIAL_1S, social_tick, now_s);

        let task_actions: Vec<(String, usize)> = {
            let mut q = self
                .pending_task_actions
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            std::mem::take(&mut *q)
        };
        for (tag, action_index) in task_actions {
            self.sharing.on_task_action(&tag, action_index);
        }

        if self.hub.as_ref().is_some_and(|h| h.visible) {
            if self.sharing.tick_gifs(now_ms, &mut self.engine.textures)
                && let Some(scene) = self.engine.scene_mut(SurfaceRole::HubWindow)
            {
                let root = scene.root;
                scene.mark_dirty(root, DirtyFlags::PAINT);
            }
            let any_gif_active = self
                .sharing
                .active_gif_players()
                .iter()
                .any(GifPlayer::is_timer_active);
            if any_gif_active {
                let already_enabled = self
                    .engine
                    .motion
                    .timers
                    .get(&timers::TIMER_HUB_GIF_40MS)
                    .is_some_and(|t| t.enabled);
                if !already_enabled {
                    self.engine
                        .motion
                        .set_timer(timers::TIMER_HUB_GIF_40MS, 0.040, true, now_s);
                }
            } else {
                self.engine
                    .motion
                    .set_timer_enabled(timers::TIMER_HUB_GIF_40MS, false, now_s);
            }
            let totp_page_open = self
                .hub
                .as_ref()
                .is_some_and(|h| !h.locked && h.totp_page.is_some());
            if totp_page_open {
                let already_enabled = self
                    .engine
                    .motion
                    .timers
                    .get(&timers::TIMER_HUB_TOTP_1S)
                    .is_some_and(|t| t.enabled);
                if !already_enabled {
                    self.engine
                        .motion
                        .set_timer(timers::TIMER_HUB_TOTP_1S, 1.0, true, now_s);
                }
            } else {
                self.engine
                    .motion
                    .set_timer_enabled(timers::TIMER_HUB_TOTP_1S, false, now_s);
            }
        } else {
            self.engine
                .motion
                .set_timer_enabled(timers::TIMER_HUB_GIF_40MS, false, now_s);
            self.engine
                .motion
                .set_timer_enabled(timers::TIMER_HUB_TOTP_1S, false, now_s);
        }

        // Apply settings-sync commands before #1 ColorPicker & #2 Hub save paths;
        // navigation/dialog/task/peek/stream commands stay deferred until #5.
        self.drain_settings_sync_commands(session, now_s);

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
                        self.sharing.merge_owned_settings(&mut self.state.settings);
                        hub.apply_picked_accent_hex(
                            &mut self.engine,
                            &mut self.state.settings,
                            &hex,
                        );
                        self.sharing.on_settings_saved(&self.state.settings);
                        self.account.on_local_settings_change();
                        self.account.on_settings_saved(&self.state.settings);
                        if let Some(sess) = session.as_deref_mut()
                            && let Some(win) = sess.window_mut(SurfaceRole::HubWindow)
                        {
                            win.activate();
                        }
                    }
                    if self.color_picker_from_tool
                        && let Some(ref mut hub) = self.hub
                    {
                        hub.apply_picked_tool_color(&mut self.engine, &hex, copied);
                    }
                    if let Some(ref mut notch) = self.notch {
                        {
                            let mut book = notch
                                .achievements
                                .lock()
                                .unwrap_or_else(|e| e.into_inner());
                            let _ = book.add(AchievementBook::COLORS, 1);
                        }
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

        // 1b. QR Snip overlay actions
        let qr_actions = self
            .qr_snip
            .as_ref()
            .map(QrSnipWindow::take_actions)
            .unwrap_or_default();
        for act in qr_actions {
            match act {
                QrSnipAction::Completed(res) => {
                    if let Some(sess) = session.as_deref_mut() {
                        self.close_surface(sess, SurfaceRole::ColorPickerOverlay);
                    }
                    if let Some(ref mut hub) = self.hub {
                        let unix_s = jiff::Timestamp::now().as_second();
                        let now_ms_i64 = (now_s.max(0.0) * 1000.0).round() as i64;
                        let changed =
                            hub.apply_qr_snip_result(&mut self.engine, res, unix_s, now_ms_i64);
                        if changed && self.notch.is_some() {
                            self.render_surface_tracked(SurfaceRole::OverlayNotch);
                        }
                    }
                }
            }
        }

        // 2. Hub (SettingsWindow) step & actions
        if self.hub.is_some() {
            self.sharing.merge_owned_settings(&mut self.state.settings);
        }
        let hub_actions = if let Some(ref mut hub) = self.hub {
            let clip = session.as_deref().map(|s| s.clipboard());
            let avail = self
                .notch
                .as_ref()
                .and_then(|n| {
                n.updates
                    .flow
                    .available_update
                    .clone()
                    .or_else(|| n.notify.available_update.clone())
            });
            let busy = self
                .notch
                .as_ref()
                .is_some_and(|n| n.notify.is_task_active() || n.updates.flow.installing);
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
        if let (Some(hub), Some(notch)) = (self.hub.as_mut(), self.notch.as_ref()) {
            let w = notch.winter.shared_scene;
            let show_hat = notch.winter.show_winter_hat(&self.state.settings, notch.selftest_mode);
            let scene = holm_ui::WinterScene {
                flakes: w.flakes,
                animate: w.animate,
                snow_trim: w.snow_trim,
                lights: w.lights,
                sleigh: false,
                sparkle: false,
            };
            hub.set_winter_appearance(&mut self.engine, scene, show_hat, now_s);
        }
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
                    self.sharing.apply_profile_draft(&mut self.state.settings);
                    self.sharing.merge_owned_settings(&mut self.state.settings);
                    self.state.settings.save();
                    {
                        let mut book = self
                            .achievements
                            .lock()
                            .unwrap_or_else(|e| e.into_inner());
                        let _ = ProfilePageController::award_profile_picture_achievement(
                            &self.state.settings,
                            &mut book,
                        );
                    }
                    self.sharing.on_settings_saved(&self.state.settings);
                    self.account.on_local_settings_change();
                    self.account.on_settings_saved(&self.state.settings);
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
                HubAction::DesignSettingsSaved => {
                    self.sharing.merge_owned_settings(&mut self.state.settings);
                    self.state.settings.save();
                    self.sharing.on_settings_saved(&self.state.settings);
                    self.account.on_local_settings_change();
                    self.account.on_settings_saved(&self.state.settings);
                    self.state.look = Look::from_settings(&self.state.settings);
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
                    self.sharing.merge_owned_settings(&mut self.state.settings);
                    self.state.settings.save();
                    self.sharing.on_settings_saved(&self.state.settings);
                    self.account.on_local_settings_change();
                    self.account.on_settings_saved(&self.state.settings);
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
                        self.color_picker_from_tool = false;
                        let _ = self.trigger_color_picker(sess, true);
                    }
                }
                HubAction::OpenColorPickerForTool => {
                    if let Some(sess) = session.as_deref_mut() {
                        self.color_picker_from_tool = true;
                        if let Some(win) = sess.window_mut(SurfaceRole::HubWindow) {
                            win.set_visible(false);
                            self.hub_hidden_for_capture = true;
                            // shortcut: blocks the UI thread like C#'s 250 ms delay so the hub is
                            // gone from the screen before the capture; use a timer if it shows.
                            std::thread::sleep(Duration::from_millis(200));
                        }
                        // No picker window opened (capture failed): bring the hub back.
                        if !matches!(self.trigger_color_picker(sess, false), Ok(Some(_)))
                            && std::mem::take(&mut self.hub_hidden_for_capture)
                            && let Some(win) = sess.window_mut(SurfaceRole::HubWindow)
                        {
                            win.set_visible(true);
                            win.activate();
                        }
                    }
                }
                HubAction::OpenQrSnip => {
                    if let Some(sess) = session.as_deref_mut() {
                        let _ = self.trigger_qr_snip(sess);
                    }
                }
                HubAction::PickTotpBackupFile => {
                    if let Some(sess) = session.as_deref_mut() {
                        self.state.file_picks.open(
                            sess,
                            Some(SurfaceRole::HubWindow),
                            &FilePickerOptions {
                                title: crate::l10n::L10n::t("Import authenticator backup (JSON or otpauth:// text)"),
                                allow_multiple: false,
                                filters: vec![FileFilterSpec {
                                    name: crate::l10n::L10n::t("Authenticator exports"),
                                    extensions: ["json", "txt", "uri", "2fas"].map(String::from).to_vec(),
                                }],
                            },
                            FilePickPurpose::TotpBackup,
                        );
                    }
                }
                HubAction::TotpStoreChanged => {
                    if let Some(ref mut notch) = self.notch
                        && self.state.active_tool == crate::state::ActiveTool::Totp
                        && let Some(surf) = self.engine.surfaces.get_mut(&SurfaceRole::OverlayNotch)
                    {
                        let unix_s = jiff::Timestamp::now().as_second();
                        let now_ms_i64 = (now_s.max(0.0) * 1000.0).round() as i64;
                        notch.tools.totp.show(
                            &mut surf.scene,
                            &self.state.look,
                            &mut self.engine.motion,
                            true,
                            now_s,
                            unix_s,
                            now_ms_i64,
                        );
                    }
                }
                HubAction::ApplyShortcut(combo) => {
                    self.sharing.merge_owned_settings(&mut self.state.settings);
                    if let Some(ref mut notch) = self.notch {
                        notch.apply_shortcut(
                            &mut self.engine,
                            &mut self.state,
                            &self.platform,
                            &mut *self.sharing,
                            session,
                            combo,
                            self.dev_top,
                            now_s,
                        );
                    } else {
                        let mut hk = crate::windows::notch::hot_key::HotKeyController::default();
                        let _ = hk.try_apply_shortcut(
                            &mut self.state.settings,
                            &*self.platform.hot_key,
                            combo,
                        );
                    }
                    self.sharing.on_settings_saved(&self.state.settings);
                    self.account.on_local_settings_change();
                    self.account.on_settings_saved(&self.state.settings);
                    if let Some(ref mut hub) = self.hub {
                        hub.refresh_general_shortcut_help(
                            &mut self.engine,
                            &self.state.settings,
                            &self.platform,
                        );
                    }
                }
                HubAction::ToggleMaximize => {
                    if let Some(ref mut hub) = self.hub
                        && let Some(sess) = session.as_deref_mut()
                    {
                        let target_max = !hub.maximized;
                        let mut mon = sess.primary_monitor();
                        if target_max {
                            if let Some(win) = sess.window(SurfaceRole::HubWindow) {
                                let (cur_w, cur_h) = win.logical_size();
                                let (cur_x, cur_y) = self.last_hub_pos.unwrap_or((0, 0));
                                hub.normal_bounds = Some((cur_x, cur_y, cur_w, cur_h));
                                // Maximize on the screen the hub is on, not the primary one.
                                let sc = win.scale().max(0.5);
                                let cx = cur_x + (f64::from(cur_w) * sc / 2.0) as i32;
                                let cy = cur_y + (f64::from(cur_h) * sc / 2.0) as i32;
                                if let Some(m) = sess.monitors().into_iter().find(|m| {
                                    let b = &m.bounds_px;
                                    cx >= b.x
                                        && cy >= b.y
                                        && cx < b.x + b.width
                                        && cy < b.y + b.height
                                }) {
                                    mon = Some(m);
                                }
                            }
                            if let Some(m) = mon
                                && let Some(win) = sess.window_mut(SurfaceRole::HubWindow)
                            {
                                let sc = m.scale.max(0.5);
                                let mw = ((f64::from(m.work_area_px.width) / sc).floor() as u32)
                                    .max(720);
                                let mh = ((f64::from(m.work_area_px.height) / sc).floor() as u32)
                                    .max(520);
                                win.set_position(m.work_area_px.x, m.work_area_px.y);
                                win.set_size(mw, mh);
                                let _ = self.engine.resize_surface(
                                    SurfaceRole::HubWindow,
                                    mw,
                                    mh,
                                    win.scale(),
                                );
                                hub.set_maximized(&mut self.engine, true);
                                hub.on_resized(&mut self.engine, mw, mh);
                            }
                        } else if let Some((nx, ny, nw, nh)) = hub.normal_bounds.take()
                            && let Some(win) = sess.window_mut(SurfaceRole::HubWindow)
                        {
                            win.set_position(nx, ny);
                            win.set_size(nw, nh);
                            let _ = self.engine.resize_surface(
                                SurfaceRole::HubWindow,
                                nw,
                                nh,
                                win.scale(),
                            );
                            hub.set_maximized(&mut self.engine, false);
                            hub.on_resized(&mut self.engine, nw, nh);
                        }
                    }
                }
                HubAction::PickDesignFile => {
                    if let Some(sess) = session.as_deref_mut() {
                        self.state.file_picks.open(
                            sess,
                            Some(SurfaceRole::HubWindow),
                            &FilePickerOptions {
                                title: "Import a Holm design".to_string(),
                                allow_multiple: false,
                                filters: vec![FileFilterSpec {
                                    name: "Holm design".to_string(),
                                    extensions: vec!["json".to_string()],
                                }],
                            },
                            FilePickPurpose::Design,
                        );
                    }
                }
                HubAction::PickProfilePicture => {
                    if let Some(sess) = session.as_deref_mut() {
                        self.state.file_picks.open(
                            sess,
                            Some(SurfaceRole::HubWindow),
                            &FilePickerOptions {
                                title: "Choose a profile picture".to_string(),
                                allow_multiple: false,
                                filters: vec![image_filter()],
                            },
                            FilePickPurpose::ProfilePicture,
                        );
                    }
                }
                HubAction::RestartApp => {
                    self.shutdown_services();
                    if let Ok(exe) = std::env::current_exe() {
                        let _ = std::process::Command::new(exe).arg("--restart").spawn();
                    }
                    self.should_quit = true;
                    if let Some(sess) = session.as_deref_mut() {
                        sess.quit();
                    }
                }
                HubAction::AutoUpdatesToggled(_) => {
                    if let Some(ref notch) = self.notch {
                        let motion = &mut self.engine.motion;
                        notch.start_update_checks(motion, &self.state.settings, now_s);
                    }
                    self.sharing.merge_owned_settings(&mut self.state.settings);
                    self.state.settings.save();
                    self.sharing.on_settings_saved(&self.state.settings);
                    self.account.on_local_settings_change();
                    self.account.on_settings_saved(&self.state.settings);
                }
                HubAction::AvailableUpdateChanged(rel) => {
                    if let Some(ref mut notch) = self.notch {
                        notch.set_available_update(rel);
                    }
                }
                HubAction::QuitForUpdate => {
                    self.shutdown_services();
                    self.should_quit = true;
                    if let Some(sess) = session.as_deref_mut() {
                        sess.quit();
                    }
                }
                HubAction::AccountSignOut => self.account.sign_out(),
                HubAction::AccountDelete => self.account.delete_account(),
                HubAction::ChooseIdentity { use_account } => {
                    self.account.choose_identity(use_account);
                }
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
            if let Some(why) = self.stream.take_viewer_reconnecting() {
                sv.reconnecting(&mut self.engine, &why);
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
            let reconnecting = self.stream.has_reconnecting_viewers();
            if self.stream.poll_badge_dirty() || badge.reconnecting != reconnecting {
                let names = self.stream.viewer_names();
                badge.show_viewers_with_reconnecting(&mut self.engine, &names, reconnecting);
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

        // 4b. Video CallWindow lifecycle & frame/state rendering
        let active_call = self.sharing.active_call_window();
        if let Some(ref ctrl) = active_call {
            let snap = ctrl.snapshot();
            if !snap.close_requested && !ctrl.window_closed().is_cancelled() {
                let needs_open = match self.call_window {
                    None => true,
                    Some(ref cur) => !Arc::ptr_eq(cur, ctrl),
                };
                if needs_open && let Some(sess) = session.as_deref_mut() {
                    let _ = self.open_call_window(sess, Arc::clone(ctrl));
                }
            }
        }
        if let Some(ctrl) = self.call_window.clone() {
            if active_call.is_none() {
                ctrl.tick();
            }
            let snap = ctrl.snapshot();
            let should_close = snap.close_requested || (active_call.is_none() && !snap.ended);
            if should_close {
                if let Some(sess) = session.as_deref_mut() {
                    self.close_surface(sess, SurfaceRole::CallWindow);
                }
            } else {
                if snap.fullscreen != self.call_window_fullscreen {
                    self.call_window_fullscreen = snap.fullscreen;
                    if let Some(sess) = session.as_deref_mut()
                        && let Some(win) = sess.window_mut(SurfaceRole::CallWindow)
                    {
                        win.set_fullscreen(snap.fullscreen);
                    }
                }
                let surf_size = self
                    .engine
                    .surfaces
                    .get(&SurfaceRole::CallWindow)
                    .map(|s| (s.width, s.height));
                if self.call_window_snapshot.as_ref() != Some(&snap)
                    || self.call_window_size != surf_size
                {
                    self.render_call_window_scene(&ctrl);
                }
            }
        }

        // 5. Drain SocialCommand queues from SharingHooks, AccountHooks, and StreamHooks
        self.drain_social_commands(session, now_s);
    }

    fn drain_settings_sync_commands(
        &mut self,
        session: &mut Option<&mut dyn HostSession>,
        now_s: f64,
    ) {
        let mut social_cmds = self.sharing.poll_ui_commands();
        social_cmds.extend(self.account.poll_ui_commands());
        social_cmds.extend(self.stream.poll_ui_commands());
        if social_cmds.is_empty() {
            return;
        }
        let mut sync_cmds = Vec::new();
        for cmd in social_cmds {
            match cmd {
                SocialCommand::SyncSettingsToUi(_) | SocialCommand::SettingsMutated => {
                    sync_cmds.push(cmd);
                }
                other => self.deferred_social_commands.push(other),
            }
        }
        if !sync_cmds.is_empty() {
            self.execute_social_commands(sync_cmds, session, now_s);
        }
    }

    fn drain_social_commands(
        &mut self,
        session: &mut Option<&mut dyn HostSession>,
        now_s: f64,
    ) {
        let mut social_cmds = std::mem::take(&mut self.deferred_social_commands);
        social_cmds.extend(self.sharing.poll_ui_commands());
        social_cmds.extend(self.account.poll_ui_commands());
        social_cmds.extend(self.stream.poll_ui_commands());
        if !social_cmds.is_empty() {
            self.execute_social_commands(social_cmds, session, now_s);
        }
    }

    fn collect_capture_mask_rects(&self, session: Option<&dyn HostSession>) -> Vec<(i32, i32, i32, i32)> {
        let mut rects = Vec::new();
        let mon = session.and_then(|sess| {
            NotchShape::chosen_screen(sess, &self.state.settings)
                .or_else(|| sess.primary_monitor())
        });
        let mon_scale = mon
            .as_ref()
            .map(|m| if m.scale > 0.0 { m.scale.max(0.5) } else { 1.0 })
            .unwrap_or_else(|| {
                self.notch
                    .as_ref()
                    .map(|n| {
                        if n.shape.render_scale > 0.0 {
                            n.shape.render_scale.max(0.5)
                        } else {
                            1.0
                        }
                    })
                    .unwrap_or(1.0)
            });

        if let Some(ref notch) = self.notch
            && self.open_surfaces.contains_key(&SurfaceRole::OverlayNotch)
        {
            let (win_left_px, win_top_px) = if let Some(ref m) = mon {
                if self.backend_kind == HostBackendKind::Wayland {
                    // Wayland monitor bounds are logical; scale back to capture pixels.
                    let win_w_dip = notch.shape.window_width.round() as i32;
                    let left_dip = NotchPlacement::left(
                        m.bounds_px.x,
                        m.bounds_px.x + m.bounds_px.width,
                        win_w_dip,
                        self.state.settings.notch_position,
                    );
                    (
                        (f64::from(left_dip) * mon_scale).round() as i32,
                        (f64::from(m.bounds_px.y + self.dev_top) * mon_scale).round() as i32,
                    )
                } else {
                    let win_w_px = (notch.shape.window_width * mon_scale).round() as i32;
                    let left_px = NotchPlacement::left(
                        m.bounds_px.x,
                        m.bounds_px.x + m.bounds_px.width,
                        win_w_px,
                        self.state.settings.notch_position,
                    );
                    (left_px, m.bounds_px.y + self.dev_top)
                }
            } else {
                (0, self.dev_top)
            };
            let pill_w_dip = notch.last_resolved.width.max(1.0) * notch.last_resolved.scale.max(0.1);
            let pill_h_dip = notch.last_resolved.height.max(1.0) * notch.last_resolved.scale.max(0.1);
            let offset_x_dip = (notch.shape.window_width - pill_w_dip) * 0.5;
            let pill_x_px = win_left_px + (offset_x_dip * mon_scale).round() as i32;
            let pill_w_px = (pill_w_dip * mon_scale).round().max(1.0) as i32;
            let pill_h_px = (pill_h_dip * mon_scale).round().max(1.0) as i32;
            rects.push((pill_x_px, win_top_px, pill_w_px, pill_h_px));
        }
        if self.open_surfaces.contains_key(&SurfaceRole::StreamBadge)
            && let Some(sess) = session
            && let Some((bx, by)) = self.compute_stream_badge_pos(sess)
        {
            let (bw_dip, bh_dip) = sess
                .window(SurfaceRole::StreamBadge)
                .map(|w| w.logical_size())
                .unwrap_or((220, 32));
            let bw_px = (f64::from(bw_dip.max(1)) * mon_scale).round().max(1.0) as i32;
            let bh_px = (f64::from(bh_dip.max(1)) * mon_scale).round().max(1.0) as i32;
            rects.push((bx, by, bw_px, bh_px));
        }
        if self.open_surfaces.contains_key(&SurfaceRole::HubWindow)
            && self.hub.as_ref().is_some_and(|h| h.visible)
            && let Some(sess) = session
            && let Some((hx, hy)) = self.last_hub_pos
        {
            let hub_scale = sess
                .window(SurfaceRole::HubWindow)
                .map(|w| w.scale())
                .filter(|&s| s > 0.0)
                .unwrap_or(mon_scale);
            let (hw_dip, hh_dip) = sess
                .window(SurfaceRole::HubWindow)
                .map(|w| w.logical_size())
                .unwrap_or((980, 740));
            let hw_px = (f64::from(hw_dip.max(1)) * hub_scale).round().max(1.0) as i32;
            let hh_px = (f64::from(hh_dip.max(1)) * hub_scale).round().max(1.0) as i32;
            rects.push((hx, hy, hw_px, hh_px));
        }
        if self.open_surfaces.contains_key(&SurfaceRole::CallWindow)
            && let Some(sess) = session
            && let Some((cx, cy)) = self.last_call_pos
        {
            let call_scale = sess
                .window(SurfaceRole::CallWindow)
                .map(|w| w.scale())
                .filter(|&s| s > 0.0)
                .unwrap_or(mon_scale);
            let (cw_dip, ch_dip) = self
                .engine
                .surfaces
                .get(&SurfaceRole::CallWindow)
                .map(|s| (s.width, s.height))
                .or_else(|| sess.window(SurfaceRole::CallWindow).map(|w| w.logical_size()))
                .unwrap_or((CALL_WINDOW_WIDTH as u32, CALL_WINDOW_HEIGHT as u32));
            let cw_px = (f64::from(cw_dip.max(1)) * call_scale).round().max(1.0) as i32;
            let ch_px = (f64::from(ch_dip.max(1)) * call_scale).round().max(1.0) as i32;
            rects.push((cx, cy, cw_px, ch_px));
        }
        rects
    }

    fn update_stream_exclusion_and_mask(&mut self, session: Option<&dyn HostSession>) {
        let mut windows = Vec::new();
        for role in [
            SurfaceRole::OverlayNotch,
            SurfaceRole::HubWindow,
            SurfaceRole::StreamBadge,
            SurfaceRole::CallWindow,
        ] {
            if let Some(&nw) = self.open_surfaces.get(&role) {
                windows.push(nw);
            }
        }
        let excluded = if self.stream.is_streaming() && !windows.is_empty() {
            self.stream.configure_capture_exclusion(&windows)
        } else {
            false
        };
        let rects = if excluded {
            Vec::new()
        } else {
            self.collect_capture_mask_rects(session)
        };
        self.stream.set_capture_mask_rects(rects);
    }

    fn apply_notch_state_mut(
        &mut self,
        session: &mut Option<&mut dyn HostSession>,
        animate: bool,
        now_s: f64,
    ) {
        if let Some(ref mut notch) = self.notch {
            self.sharing.merge_owned_settings(&mut self.state.settings);
            notch.apply_state(
                &mut self.engine,
                &mut self.state,
                &self.platform,
                &mut *self.sharing,
                session,
                self.dev_top,
                animate,
                now_s,
            );
        }
    }

    fn execute_social_commands(
        &mut self,
        cmds: Vec<SocialCommand>,
        session: &mut Option<&mut dyn HostSession>,
        now_s: f64,
    ) {
        for cmd in cmds {
            match cmd {
                SocialCommand::ShowPeek {
                    glyph,
                    title,
                    subtitle,
                    duration_s,
                } => {
                    if let Some(ref mut notch) = self.notch
                        && !notch.popups_muted
                        && !self.state.inputs.hidden_for_fullscreen
                        && self.state.notch_state != crate::state::NotchState::Expanded
                    {
                        let full_title = match glyph {
                            Some(g) if !g.is_empty() => format!("{g} {title}"),
                            _ => title,
                        };
                        notch.notify.show_peek(
                            &full_title,
                            &subtitle,
                            duration_s,
                            now_s,
                            &mut self.engine.motion,
                        );
                        self.apply_notch_state_mut(session, true, now_s);
                    }
                }
                SocialCommand::ShowTask {
                    tag,
                    title,
                    detail,
                    extra_label,
                    primary_label,
                    secondary_label,
                    auto_hide_s,
                } => {
                    let is_notification_tag = tag.starts_with("chat-msg:")
                        || tag.starts_with("chat-gif:")
                        || tag.starts_with("group-chat:")
                        || tag.starts_with("wave:")
                        || tag.starts_with("add-back:")
                        || tag.starts_with("friend-req:")
                        || tag.starts_with("ach:");

                    if tag.starts_with("ach:")
                        && self
                            .notch
                            .as_ref()
                            .is_some_and(|n| n.hovered || n.expanded_request)
                    {
                        if let Some(ref mut notch) = self.notch {
                            notch.held_achievements.push(SocialCommand::ShowTask {
                                tag,
                                title,
                                detail,
                                extra_label,
                                primary_label,
                                secondary_label,
                                auto_hide_s,
                            });
                        }
                        continue;
                    }

                    let muted_or_fs = self.notch.as_ref().is_some_and(|n| n.popups_muted)
                        || self.state.inputs.hidden_for_fullscreen;
                    if is_notification_tag && muted_or_fs {
                        continue;
                    }

                    let busy = self.notch.as_ref().is_some_and(|n| {
                        n.notify.is_task_active()
                            || n.dragging_files
                            || self.sharing.has_active_share()
                            || self.state.inputs.hidden_for_fullscreen
                    });
                    if is_notification_tag && busy {
                        if let Some(ref mut notch) = self.notch
                            && !notch.popups_muted
                        {
                            let (glyph, peek_title, peek_sub, dur) =
                                if let Some(rest) = tag.strip_prefix("ach:") {
                                    let mut parts = rest.splitn(3, '|');
                                    let g = parts
                                        .next()
                                        .filter(|s| !s.is_empty())
                                        .map(str::to_string);
                                    let _head = parts.next();
                                    let ach_name = parts.next().unwrap_or(&title);
                                    (g, title.clone(), ach_name.to_string(), 5.0)
                                } else if tag.starts_with("chat-msg:")
                                    || tag.starts_with("chat-gif:")
                                    || tag.starts_with("group-chat:")
                                {
                                    (
                                        Some("\u{E8BD}".to_string()),
                                        format!("Message from {title}"),
                                        String::new(),
                                        4.0,
                                    )
                                } else {
                                    (
                                        Some("\u{E8FA}".to_string()),
                                        title.clone(),
                                        String::new(),
                                        4.0,
                                    )
                                };
                            let full_title = match glyph {
                                Some(g) => format!("{g} {peek_title}"),
                                None => peek_title,
                            };
                            notch.notify.show_peek(
                                &full_title,
                                &peek_sub,
                                dur,
                                now_s,
                                &mut self.engine.motion,
                            );
                            self.apply_notch_state_mut(session, true, now_s);
                        }
                        continue;
                    }

                    if let Some(ref mut notch) = self.notch {
                        let progress = if tag.starts_with("pack-")
                            || tag.starts_with("send-")
                            || tag.starts_with("recv-")
                        {
                            parse_progress_pct(&detail)
                        } else {
                            None
                        };

                        let (gif_player, gif_url) = if let Some(rest) =
                            tag.strip_prefix("chat-gif:")
                        {
                            let mut parts = rest.splitn(3, ':');
                            let _fk = parts.next();
                            let _mid = parts.next();
                            if let Some(url) = parts.next().filter(|u| !u.is_empty()) {
                                let now_ms = (now_s.max(0.0) * 1000.0).round() as u64;
                                let player = GifPlayer::new(
                                    34.0,
                                    34.0,
                                    17.0,
                                    self.state.look.faint_notch,
                                    self.state.look.faint_notch,
                                )
                                .with_options(self.state.settings.animations, true, false);
                                let p_clone = player.clone();
                                let cache = Arc::clone(&self.gif_cache);
                                let url_owned = url.to_string();
                                let disp = Arc::clone(&self.dispatcher);
                                if let Some(ref rt) = self.runtime_handle {
                                    rt.spawn(async move {
                                        let _ = p_clone
                                            .load_from_cache(&cache, &url_owned, 96, 60, now_ms)
                                            .await;
                                        disp.post(Box::new(|| {}));
                                    });
                                }
                                (Some(player), Some(url.to_string()))
                            } else {
                                (None, None)
                            }
                        } else {
                            (None, None)
                        };

                        let icon_glyph = if tag.starts_with("ach:") {
                            Some('\u{E734}')
                        } else if tag.starts_with("wave:") {
                            Some('\u{E76E}')
                        } else if tag.starts_with("add-back:") || tag.starts_with("friend-req:") {
                            Some('\u{E8FA}')
                        } else if tag.starts_with("pack-")
                            || tag.starts_with("send-")
                            || tag.starts_with("recv-")
                            || tag.starts_with("beam-")
                            || tag.starts_with("phone-")
                        {
                            Some('\u{E896}')
                        } else {
                            Some('\u{E8BD}')
                        };

                        let pending = Arc::clone(&self.pending_task_actions);
                        let disp = Arc::clone(&self.dispatcher);
                        notch.notify.show_task_card(
                            &tag,
                            &title,
                            &detail,
                            primary_label.as_deref(),
                            secondary_label.as_deref(),
                            extra_label.as_deref(),
                            progress,
                            gif_player,
                            gif_url.as_deref(),
                            icon_glyph,
                            auto_hide_s,
                            now_s,
                            &mut self.engine.motion,
                            Arc::new(move |t, idx| {
                                pending
                                    .lock()
                                    .unwrap_or_else(|e| e.into_inner())
                                    .push((t, idx));
                                disp.post(Box::new(|| {}));
                            }),
                        );
                        self.apply_notch_state_mut(session, true, now_s);
                    }
                }
                SocialCommand::HideTask => {
                    if let Some(ref mut notch) = self.notch {
                        notch.notify.hide_task_with_motion(now_s, &mut self.engine.motion);
                        self.apply_notch_state_mut(session, true, now_s);
                    }
                }
                SocialCommand::HideTaskIfTag(tag) => {
                    if let Some(ref mut notch) = self.notch
                        && notch.notify.active_task_tag() == Some(tag.as_str())
                    {
                        notch.notify.hide_task_with_motion(now_s, &mut self.engine.motion);
                        self.apply_notch_state_mut(session, true, now_s);
                    }
                }
                SocialCommand::PlayIncomingFileWav => {
                    self.platform.sound.play_wav(crate::assets::INCOMING_FILE_WAV);
                }
                SocialCommand::VerityCheer => {
                    if let Some(ref mut notch) = self.notch {
                        notch.verity.react(VerityCue::Cheer, now_s);
                        let idle_node = notch.verity.idle_face_node;
                        let compact_node = notch.verity.compact_face_node;
                        let lane_node = notch.verity.lane_node;
                        if let Some(scene) = self.engine.scene_mut(SurfaceRole::OverlayNotch) {
                            scene.mark_dirty(idle_node, DirtyFlags::PAINT);
                            scene.mark_dirty(compact_node, DirtyFlags::PAINT);
                            scene.mark_dirty(lane_node, DirtyFlags::PAINT);
                        }
                    }
                }
                SocialCommand::OpenHubPage(page) => {
                    let norm = normalize_hub_page(&page);
                    if let Some(ref mut notch) = self.notch {
                        notch.expanded_request = false;
                        notch.hovered = false;
                    }
                    self.apply_notch_state_mut(session, true, now_s);
                    if let Some(sess) = session.as_mut() {
                        let _ = self.open_settings(&mut **sess, Some(&norm));
                    } else {
                        self.last_hub_page = Some(norm);
                    }
                }
                SocialCommand::ShowHubDialog(HubDialogRequest {
                    kind_tag,
                    title,
                    message,
                    buttons,
                }) => {
                    if self.hub.is_none()
                        && let Some(sess) = session.as_mut()
                    {
                        let _ = self.open_settings(&mut **sess, None);
                    }
                    if let Some(ref mut hub) = self.hub {
                        match kind_tag.as_str() {
                            "SignOut" => hub.show_sign_out_dialog(&mut self.engine),
                            "DeleteAccount" => hub.show_delete_account_dialog(&mut self.engine),
                            "WhichFriendCode" => hub.show_which_friend_code_dialog(&mut self.engine),
                            _ => hub.show_dialog(
                                &mut self.engine,
                                HubDialogSpec {
                                    kind: DialogKind::InfoOnly,
                                    title,
                                    message,
                                    buttons: if buttons.is_empty() {
                                        vec![("OK".to_string(), 0)]
                                    } else {
                                        buttons
                                    },
                                },
                            ),
                        }
                    }
                }
                SocialCommand::RefreshHubBadges => {
                    if let Some(ref hub) = self.hub {
                        hub.refresh_badges(&mut self.engine, &*self.sharing);
                    }
                    if self.notch.is_some() {
                        self.apply_notch_state_mut(session, true, now_s);
                    }
                }
                SocialCommand::RefreshHubView => {
                    self.sharing.merge_owned_settings(&mut self.state.settings);
                    if let Some(ref mut hub) = self.hub {
                        hub.refresh_me_card(&mut self.engine, &self.state.settings);
                        hub.refresh_badges(&mut self.engine, &*self.sharing);
                        if !hub.has_unsaved_changes(&self.state.settings, &self.platform)
                            && hub.dialog_open.is_none()
                        {
                            hub.refresh_from_settings(
                                &mut self.engine,
                                &self.state.settings,
                                &self.platform,
                                now_s,
                            );
                        }
                        hub.refresh_social_page_if_open(&mut *self.sharing);
                    }
                }
                SocialCommand::SyncSettingsToUi(new_settings) => {
                    let prev_settings = std::mem::replace(&mut self.state.settings, *new_settings);
                    self.sharing.merge_owned_settings(&mut self.state.settings);
                    self.state.look = Look::from_settings(&self.state.settings);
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
                    if let Some(ref mut hub) = self.hub {
                        hub.refresh_me_card(&mut self.engine, &self.state.settings);
                        hub.refresh_badges(&mut self.engine, &*self.sharing);
                        if hub.dialog_open != Some(DialogKind::ResetDefaults) {
                            if !hub.has_unsaved_changes(&prev_settings, &self.platform) {
                                hub.refresh_from_settings(
                                    &mut self.engine,
                                    &self.state.settings,
                                    &self.platform,
                                    now_s,
                                );
                            } else {
                                // Preserve user-edited switch drafts while syncing any
                                // untouched switches so a subsequent Apply does not
                                // overwrite incoming SyncSettingsToUi changes.
                                let autostart = self.platform.autostart.is_enabled();
                                let keys_to_sync: Vec<_> = hub
                                    .switches
                                    .rows
                                    .iter()
                                    .filter_map(|row| {
                                        let old_v = row.key.get(&prev_settings, autostart);
                                        let new_v = row.key.get(&self.state.settings, autostart);
                                        if row.toggle.is_on() == old_v && new_v != old_v {
                                            Some((row.key, new_v, row.toggle_node))
                                        } else {
                                            None
                                        }
                                    })
                                    .collect();
                                for (key, val, toggle_node) in keys_to_sync {
                                    hub.switches.set_draft(key, val, false, now_s);
                                    if let Some(scene) =
                                        self.engine.scene_mut(SurfaceRole::HubWindow)
                                    {
                                        scene.mark_dirty(toggle_node, DirtyFlags::PAINT);
                                    }
                                }
                                hub.sync_profile_from_settings(
                                    &mut self.engine,
                                    &self.state.settings,
                                );
                                hub.refresh_apply_state(
                                    &mut self.engine,
                                    &self.state.settings,
                                    &self.platform,
                                );
                            }
                        }
                    }
                }
                SocialCommand::SettingsMutated => {
                    self.sharing.merge_owned_settings(&mut self.state.settings);
                    self.state.look = Look::from_settings(&self.state.settings);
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
                    if let Some(ref mut hub) = self.hub {
                        hub.refresh_me_card(&mut self.engine, &self.state.settings);
                        hub.refresh_badges(&mut self.engine, &*self.sharing);
                        if !hub.has_unsaved_changes(&self.state.settings, &self.platform)
                            && hub.dialog_open.is_none()
                        {
                            hub.refresh_from_settings(
                                &mut self.engine,
                                &self.state.settings,
                                &self.platform,
                                now_s,
                            );
                        }
                    }
                }
                SocialCommand::CopyToClipboard(text) => {
                    let ok = session
                        .as_ref()
                        .is_some_and(|sess| sess.clipboard().set_text(&text));
                    self.sharing.report_clipboard_result(ok);
                }
                SocialCommand::PickFiles {
                    title,
                    multiple,
                    tag,
                } => {
                    if let Some(sess) = session.as_mut() {
                        let parent = if self.open_surfaces.contains_key(&SurfaceRole::HubWindow) {
                            Some(SurfaceRole::HubWindow)
                        } else if self.open_surfaces.contains_key(&SurfaceRole::OverlayNotch) {
                            Some(SurfaceRole::OverlayNotch)
                        } else {
                            None
                        };
                        let (filters, purpose) = if tag == "profile-picture" {
                            (vec![image_filter()], FilePickPurpose::ProfilePicture)
                        } else {
                            (Vec::new(), FilePickPurpose::Social(tag))
                        };
                        self.state.file_picks.open(
                            &mut **sess,
                            parent,
                            &FilePickerOptions {
                                title,
                                allow_multiple: multiple,
                                filters,
                            },
                            purpose,
                        );
                    }
                }
                SocialCommand::OpenStreamViewer {
                    friend_key: _,
                    friend_name,
                    initials: _,
                    color_hex,
                } => {
                    if let Some(sess) = session.as_mut() {
                        let color = color_hex
                            .as_deref()
                            .and_then(Designs::try_color)
                            .map(Color32)
                            .unwrap_or(Color32(0xFF0A_84FF));
                        let _ = self.open_stream_viewer_with_color(&mut **sess, &friend_name, color);
                    }
                }
                SocialCommand::OpenStreamBadge => {
                    if let Some(sess) = session.as_mut() {
                        let _ = self.open_stream_badge(&mut **sess);
                        if self.stream.is_streaming() {
                            self.update_stream_exclusion_and_mask(Some(&**sess));
                        }
                        if !self.selftest_mode {
                            self.engine.motion.set_timer(
                                timers::TIMER_SOCIAL_1S,
                                0.10,
                                true,
                                now_s,
                            );
                        }
                    }
                }
                SocialCommand::CloseStreamBadge => {
                    if let Some(sess) = session.as_mut() {
                        self.close_surface(&mut **sess, SurfaceRole::StreamBadge);
                        for role in [
                            SurfaceRole::OverlayNotch,
                            SurfaceRole::HubWindow,
                            SurfaceRole::CallWindow,
                        ] {
                            if let Some(&nw) = self.open_surfaces.get(&role) {
                                let _ = self.platform.screen.hide_from_capture(nw, false);
                            }
                        }
                        self.stream.set_capture_mask_rects(Vec::new());
                        if !self.selftest_mode
                            && self
                                .engine
                                .motion
                                .timers
                                .get(&timers::TIMER_SOCIAL_1S)
                                .is_some_and(|t| t.enabled)
                        {
                            self.engine.motion.set_timer(
                                timers::TIMER_SOCIAL_1S,
                                1.0,
                                true,
                                now_s,
                            );
                        }
                    }
                }
                SocialCommand::StreamViewerEnded(why) => {
                    if let Some(ref sv) = self.stream_viewer {
                        sv.ended(&mut self.engine, &why);
                    }
                }
                SocialCommand::UpdateStreamMask => {
                    self.update_stream_exclusion_and_mask(session.as_ref().map(|s| &**s));
                }
                SocialCommand::PhoneUiUpdated
                | SocialCommand::ShareUiUpdated
                | SocialCommand::RequestNotchApply => {
                    if self.notch.is_some() {
                        self.apply_notch_state_mut(session, true, now_s);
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
                    self.sharing.merge_owned_settings(&mut self.state.settings);
                    self.state.settings.save();
                    self.sharing.on_settings_saved(&self.state.settings);
                    self.account.on_local_settings_change();
                    self.account.on_settings_saved(&self.state.settings);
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
                NotchCommand::ShowAchievementsHeldBack => {
                    let held = self
                        .notch
                        .as_mut()
                        .map(NotchWindow::take_held_achievements)
                        .unwrap_or_default();
                    let count = held.len();
                    if count > 0 {
                        let merged = if count == 1 {
                            held
                        } else if let Some(SocialCommand::ShowTask {
                            tag,
                            detail,
                            extra_label,
                            primary_label,
                            secondary_label,
                            auto_hide_s,
                            ..
                        }) = held.into_iter().next()
                        {
                            vec![SocialCommand::ShowTask {
                                tag,
                                title: format!("{count} achievements unlocked"),
                                detail,
                                extra_label,
                                primary_label,
                                secondary_label,
                                auto_hide_s,
                            }]
                        } else {
                            Vec::new()
                        };
                        if !merged.is_empty() {
                            self.execute_social_commands(merged, session, self.last_step_s);
                        }
                    }
                }
                NotchCommand::Quit => {
                    self.shutdown_services();
                    self.should_quit = true;
                    if let Some(sess) = session.as_deref_mut() {
                        sess.quit();
                    }
                }
            }
        }
    }

    /// A file picker answered: hand the files to whoever opened it (an empty list: cancelled).
    fn finish_file_pick(&mut self, request: u64, paths: Vec<PathBuf>, now_s: f64) {
        let Some(purpose) = self.state.file_picks.take(request) else {
            return;
        };
        match purpose {
            FilePickPurpose::Social(tag) => self.sharing.on_files_picked(&tag, paths),
            FilePickPurpose::BeamFiles => {
                if !paths.is_empty() {
                    self.sharing.handle_dropped_paths(&paths);
                }
            }
            FilePickPurpose::AiApp => {
                if let Some(path) = paths.first()
                    && let Some(ref mut notch) = self.notch
                {
                    notch.choose_ai_app(&mut self.engine, &mut self.state, path);
                }
            }
            FilePickPurpose::TotpBackup => {
                if let Some(path) = paths.first()
                    && let Some(ref mut hub) = self.hub
                    && let Some(ref mut tp) = hub.totp_page
                    && let Some(scene) = self.engine.scene_mut(SurfaceRole::HubWindow)
                {
                    let unix_s = jiff::Timestamp::now().as_second();
                    let now_ms_i64 = (now_s.max(0.0) * 1000.0).round() as i64;
                    let _ = tp.import_from_path(scene, &hub.theme, path, unix_s, now_ms_i64);
                }
            }
            FilePickPurpose::Design => {
                if let Some(path) = paths.first()
                    && let Some(ref mut hub) = self.hub
                {
                    self.sharing.merge_owned_settings(&mut self.state.settings);
                    hub.import_design_path(&mut self.engine, &mut self.state.settings, path);
                    self.sharing.on_settings_saved(&self.state.settings);
                    self.account.on_local_settings_change();
                    self.account.on_settings_saved(&self.state.settings);
                }
            }
            FilePickPurpose::ProfilePicture => {
                if let Some(path) = paths.first()
                    && let Some(ref mut hub) = self.hub
                {
                    hub.set_profile_picture_path(
                        &mut self.engine,
                        &self.state.settings,
                        &self.platform,
                        path,
                    );
                }
            }
        }
    }

    /// Handles one event and steps a frame for it.
    pub fn handle_event(
        &mut self,
        session: &mut dyn HostSession,
        event: HostEvent,
        now_s: f64,
    ) -> LoopControl {
        if self.dispatch_event(session, event, now_s) == LoopControl::Exit {
            return LoopControl::Exit;
        }
        self.step_after_events(session, now_s)
    }

    /// The frame after one or more dispatched events.
    pub fn step_after_events(&mut self, session: &mut dyn HostSession, now_s: f64) -> LoopControl {
        self.step_frame_with_session(Some(session), now_s);
        if self.should_quit {
            LoopControl::Exit
        } else {
            LoopControl::Continue
        }
    }

    /// Handles one event without stepping a frame: the main loop steps once per batch, so a
    /// burst of pointer moves costs one frame, not one each.
    pub fn dispatch_event(
        &mut self,
        session: &mut dyn HostSession,
        event: HostEvent,
        now_s: f64,
    ) -> LoopControl {
        if let HostEvent::PointerLeave(role) = &event {
            self.engine.hide_tooltip(*role);
        }
        // The mouse's back button goes back a page in the Holm window, as Alt+Left does
        // (`SettingsWindow`, XButton1); nothing else uses it.
        if let HostEvent::PointerDown { role, button: holm_ui::PointerButton::Back, .. }
        | HostEvent::PointerUp { role, button: holm_ui::PointerButton::Back, .. } = event
        {
            if role == SurfaceRole::HubWindow
                && matches!(event, HostEvent::PointerDown { .. })
                && let Some(ref mut hub) = self.hub
            {
                hub.on_key_down(
                    &mut self.engine,
                    holm_ui::KeyCode::Left,
                    holm_ui::Modifiers::ALT,
                    &self.state.settings,
                    &self.platform,
                );
            }
            return LoopControl::Continue;
        }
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
            self.drain_settings_sync_commands(&mut sess_opt, now_s);
            let cmds = if let Some(ref mut notch) = self.notch {
                self.sharing.merge_owned_settings(&mut self.state.settings);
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
        if !handled_by_notch && self.hub.is_some() {
            self.sharing.merge_owned_settings(&mut self.state.settings);
        }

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
                        if let Some(ref mut qs) = self.qr_snip {
                            qs.on_resized(&mut self.engine, width, height, scale);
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
                    SurfaceRole::CallWindow => {
                        if let Some(ctrl) = self.call_window.clone() {
                            self.render_call_window_scene(&ctrl);
                        }
                        if self.stream.is_streaming() {
                            self.update_stream_exclusion_and_mask(Some(session));
                        }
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
                    self.last_hub_pos = Some((x, y));
                    let scale = session
                        .window(SurfaceRole::HubWindow)
                        .map(|w| w.scale())
                        .unwrap_or(1.0);
                    hub.on_moved(&mut self.engine, x, y, scale, &self.state.settings);
                } else if role == SurfaceRole::CallWindow {
                    self.last_call_pos = Some((x, y));
                    if self.stream.is_streaming() {
                        self.update_stream_exclusion_and_mask(Some(session));
                    }
                } else if role == SurfaceRole::OverlayNotch {
                    self.reposition_stream_badge(session);
                }
            }
            HostEvent::Focused { role, focused } if role != SurfaceRole::OverlayNotch => {
                match role {
                    SurfaceRole::HubWindow => {
                        let now_ms = (now_s.max(0.0) * 1000.0).round() as u64;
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
                        if let Some(ref mut qs) = self.qr_snip {
                            qs.on_focus(focused);
                        }
                    }
                    _ => {}
                }
            }
            HostEvent::MonitorsChanged(_) => {
                if let Some(mon) = NotchShape::chosen_screen(session, &self.state.settings)
                    .or_else(|| session.primary_monitor())
                {
                    self.stream.set_capture_area(
                        mon.bounds_px.x,
                        mon.bounds_px.y,
                        mon.bounds_px.width,
                        mon.bounds_px.height,
                    );
                }
                self.reposition_stream_badge(session);
                if self.stream.is_streaming() {
                    self.update_stream_exclusion_and_mask(Some(session));
                }
            }
            HostEvent::ClipboardReady => {
                let privacy = session.clipboard().read_privacy();
                // Every change gets its own number; a password is armed only while it is still
                // the latest (`NotchWindow.PasswordWipe.cs`). Skip (no history) isn't a password.
                if let Some(ref mut notch) = self.notch {
                    let seq = notch.notify.clipboard_wipe.changed();
                    let wipe_timer = crate::windows::notch::notify_center::notify_timers::CLIP_WIPE;
                    if privacy == ClipPrivacy::Private && self.state.settings.clear_passwords {
                        notch.notify.clipboard_wipe.arm(seq);
                        self.engine.motion.set_timer(wipe_timer, 30.0, true, now_s);
                    } else {
                        notch.notify.clipboard_wipe.disarm();
                        self.engine.motion.set_timer_enabled(wipe_timer, false, now_s);
                    }
                }
                let text_opt = session.clipboard().read_text();
                // Beam learns every change, an empty one too, so it never acts on an old code.
                let keep_text = text_opt.as_deref().filter(|_| privacy == ClipPrivacy::Keep);
                self.sharing.on_clipboard_changed(keep_text.unwrap_or(""));
                if privacy == ClipPrivacy::Keep {
                    if let Some(ref text) = text_opt {
                        if self.state.settings.clipboard_history
                            && let Some(ref mut notch) = self.notch
                            && let Some(surf) =
                                self.engine.surfaces.get_mut(&SurfaceRole::OverlayNotch)
                        {
                            let _ = notch.tools.record_clipboard_text(
                                &mut surf.scene,
                                &self.state.look,
                                text,
                                privacy,
                                jiff::Timestamp::now(),
                            );
                        }
                    } else if self.state.settings.clipboard_history
                        && let Some(ref mut notch) = self.notch
                        && let Some(img) = session.clipboard().read_image_bgra()
                        && let Some(surf) = self.engine.surfaces.get_mut(&SurfaceRole::OverlayNotch)
                    {
                        let _ = notch.tools.record_clipboard_image(
                            &mut surf.scene,
                            &mut self.engine.textures,
                            &self.state.look,
                            &img,
                            jiff::Timestamp::now(),
                        );
                    }
                    let mut sess_ref: Option<&mut dyn HostSession> = Some(&mut *session);
                    if let Some(ref mut notch) = self.notch {
                        self.sharing.merge_owned_settings(&mut self.state.settings);
                        notch.on_clipboard_ready(
                            &mut self.engine,
                            &mut self.state,
                            &self.platform,
                            &mut *self.sharing,
                            &mut sess_ref,
                            self.dev_top,
                            now_s,
                        );
                    }
                }
            }
            HostEvent::PointerMove { role, x, y } | HostEvent::PointerEnter { role, x, y }
                if role != SurfaceRole::OverlayNotch =>
            {
                if role == SurfaceRole::ColorPickerOverlay {
                    if let Some(ref mut cp) = self.color_picker {
                        cp.move_to(&mut self.engine, x, y);
                    }
                    if let Some(ref mut qs) = self.qr_snip {
                        qs.on_pointer_move(&mut self.engine, x, y);
                    }
                }
                self.engine.dispatch_pointer_move(role, x as f32, y as f32);
                let cursor = if role == SurfaceRole::ColorPickerOverlay {
                    holm_ui::CursorKind::Crosshair
                } else if let Some(edge) = self.resize_grip(role, x, y) {
                    edge.cursor()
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
                let grip = (button == holm_ui::PointerButton::Left)
                    .then(|| self.resize_grip(role, x, y))
                    .flatten();
                if let Some(edge) = grip {
                    if let Some(win) = session.window_mut(role) {
                        win.begin_resize_drag(edge);
                    }
                } else if role == SurfaceRole::ColorPickerOverlay {
                    if let Some(ref mut cp) = self.color_picker {
                        cp.on_pointer_down(&mut self.engine, x, y, button);
                    } else if let Some(ref mut qs) = self.qr_snip {
                        qs.on_pointer_down(&mut self.engine, x, y, button);
                    } else {
                        self.engine
                            .dispatch_pointer_down(role, x as f32, y as f32, button);
                    }
                } else {
                    if role == SurfaceRole::CallWindow
                        && let Some(ref ctrl) = self.call_window
                    {
                        ctrl.set_host_time_s(now_s);
                    }
                    self.engine
                        .dispatch_pointer_down(role, x as f32, y as f32, button);
                }
            }
            HostEvent::PointerUp { role, x, y, button }
                if role != SurfaceRole::OverlayNotch =>
            {
                if role == SurfaceRole::ColorPickerOverlay
                    && let Some(ref mut qs) = self.qr_snip
                {
                    qs.on_pointer_up(&mut self.engine, x, y, button);
                } else {
                    self.engine
                        .dispatch_pointer_up(role, x as f32, y as f32, button);
                    if role == SurfaceRole::HubWindow
                        && let Some(ref mut hub) = self.hub
                    {
                        hub.on_pointer_up(&mut self.engine, x, button, &self.state.settings);
                    }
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
                                && (!res.handled
                                    || (key == holm_ui::KeyCode::Escape && res.escaped))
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
                            if let Some(ref mut qs) = self.qr_snip {
                                qs.on_key_down(key);
                            }
                        }
                        SurfaceRole::StreamViewer => {
                            if let Some(ref mut sv) = self.stream_viewer {
                                sv.on_key_down(key);
                            }
                        }
                        SurfaceRole::CallWindow => {
                            if let Some(ref ctrl) = self.call_window
                                && !modifiers.intersects(
                                    holm_ui::Modifiers::CTRL
                                        | holm_ui::Modifiers::ALT
                                        | holm_ui::Modifiers::SUPER,
                                )
                            {
                                let key_name = match key {
                                    holm_ui::KeyCode::F11 => Some("F11"),
                                    holm_ui::KeyCode::Escape => Some("Escape"),
                                    holm_ui::KeyCode::V => Some("V"),
                                    holm_ui::KeyCode::Char('v' | 'V') => Some("V"),
                                    holm_ui::KeyCode::Char('m' | 'M') => Some("M"),
                                    _ => None,
                                };
                                if let Some(name) = key_name {
                                    let _ = ctrl.handle_key(name);
                                }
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
                    self.shutdown_services();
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
            HostEvent::FilesPicked { request, paths } => self.finish_file_pick(request, paths, now_s),
            HostEvent::TimerDue | HostEvent::Wakeup => {}
            HostEvent::Quit => {
                self.shutdown_services();
                return LoopControl::Exit;
            }
            _ => {}
        }
        if self.should_quit {
            LoopControl::Exit
        } else {
            LoopControl::Continue
        }
    }
}

fn parse_progress_pct(detail: &str) -> Option<f32> {
    let idx = detail.find('%')?;
    let prefix = &detail[..idx];
    let num_str: String = prefix
        .chars()
        .rev()
        .take_while(|c| c.is_ascii_digit() || *c == '.')
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    let pct = num_str.parse::<f32>().ok()?;
    Some((pct / 100.0).clamp(0.0, 1.0))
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
    fn window_registry_opens_all_6_surface_roles_and_trims_on_hub_close() {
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

        let call_ctrl = CallWindowController::new(
            "Alice".to_string(),
            None,
            Arc::new(|| {}),
            Arc::new(|| {}),
            Arc::new(|| {}),
        );

        let sess = ev_loop.session_mut();
        reg.open_notch(sess).unwrap();
        reg.open_settings(sess, Some("general")).unwrap();
        reg.open_color_picker(sess).unwrap();
        reg.open_stream_viewer(sess, "Alice").unwrap();
        reg.open_stream_badge(sess).unwrap();
        reg.open_call_window(sess, call_ctrl).unwrap();

        assert_eq!(reg.open_surfaces.len(), 6);
        assert_eq!(reg.engine.surfaces.len(), 6);
        assert_eq!(reg.last_hub_page.as_deref(), Some("general"));
        assert!(reg.engine.scene(SurfaceRole::OverlayNotch).is_some());
        assert!(reg.engine.scene(SurfaceRole::CallWindow).is_some());

        reg.close_surface(sess, SurfaceRole::HubWindow);
        assert_eq!(reg.open_surfaces.len(), 5);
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

    #[test]
    fn window_registry_call_window_lifecycle_shortcuts_capture_exclusion_and_texture_release() {
        use holm_platform::CameraFrame;
        use holm_ui::{KeyCode, Modifiers, NodeKind, PointerButton};
        use image::ExtendedColorType;
        use image::codecs::jpeg::JpegEncoder;
        use std::sync::atomic::AtomicUsize;

        struct TestCallSharing {
            active: Arc<Mutex<Option<Arc<CallWindowController>>>>,
        }
        impl SharingHooks for TestCallSharing {
            fn active_call_window(&self) -> Option<Arc<CallWindowController>> {
                self.active.lock().unwrap().clone()
            }
        }

        type MaskRectSlot = Arc<Mutex<Vec<(i32, i32, i32, i32)>>>;

        struct TestStreamExclude {
            streaming: Arc<AtomicBool>,
            excluded_calls: Arc<Mutex<Vec<Vec<NativeWindow>>>>,
            mask_rects: MaskRectSlot,
        }
        impl StreamHooks for TestStreamExclude {
            fn is_streaming(&self) -> bool {
                self.streaming.load(Ordering::Acquire)
            }
            fn configure_capture_exclusion(&mut self, windows: &[NativeWindow]) -> bool {
                self.excluded_calls.lock().unwrap().push(windows.to_vec());
                false
            }
            fn set_capture_mask_rects(&mut self, rects: Vec<(i32, i32, i32, i32)>) {
                *self.mask_rects.lock().unwrap() = rects;
            }
        }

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

        let active_call = Arc::new(Mutex::new(None));
        let streaming = Arc::new(AtomicBool::new(true));
        let excluded_calls = Arc::new(Mutex::new(Vec::new()));
        let mask_rects = Arc::new(Mutex::new(Vec::new()));

        reg.install_social_hooks(
            Box::new(TestCallSharing {
                active: Arc::clone(&active_call),
            }),
            Box::new(NoAccountHooks),
            Box::new(TestStreamExclude {
                streaming: Arc::clone(&streaming),
                excluded_calls: Arc::clone(&excluded_calls),
                mask_rects: Arc::clone(&mask_rects),
            }),
            false,
        );

        let mic_toggles = Arc::new(AtomicUsize::new(0));
        let cam_toggles = Arc::new(AtomicUsize::new(0));
        let hang_ups = Arc::new(AtomicUsize::new(0));
        let ctrl = CallWindowController::new(
            "Bob".to_string(),
            Some("#FF2D55".to_string()),
            {
                let c = Arc::clone(&mic_toggles);
                Arc::new(move || {
                    c.fetch_add(1, Ordering::Relaxed);
                })
            },
            {
                let c = Arc::clone(&cam_toggles);
                Arc::new(move || {
                    c.fetch_add(1, Ordering::Relaxed);
                })
            },
            {
                let c = Arc::clone(&hang_ups);
                Arc::new(move || {
                    c.fetch_add(1, Ordering::Relaxed);
                })
            },
        );
        *active_call.lock().unwrap() = Some(Arc::clone(&ctrl));

        // Step frame -> CallWindow opens automatically and registers in stream mask/exclusion
        reg.step_frame_with_session(Some(ev_loop.session_mut()), 1.0);
        assert!(reg.open_surfaces.contains_key(&SurfaceRole::CallWindow));
        assert!(reg.call_window.is_some());
        assert!(reg.surface_render_count(SurfaceRole::CallWindow) >= 1);
        assert!(!excluded_calls.lock().unwrap().is_empty());
        assert!(!mask_rects.lock().unwrap().is_empty());

        // Remote JPEG + self camera frame -> textures uploaded into TextureStore
        let mut jpeg = Vec::new();
        JpegEncoder::new_with_quality(&mut jpeg, 75)
            .encode(&[140u8; 16 * 12 * 3], 16, 12, ExtendedColorType::Rgb8)
            .unwrap();
        ctrl.connected();
        ctrl.show_theirs(true, true);
        ctrl.show_their_picture(&jpeg, None, None);
        ctrl.show_my_picture(&CameraFrame {
            width: 8,
            height: 6,
            bgra: vec![0x99; 8 * 6 * 4],
        });
        reg.step_frame_with_session(Some(ev_loop.session_mut()), 1.1);
        assert_eq!(reg.engine.textures.iter().count(), 2);

        // Keyboard shortcuts: M (mute), V (camera), F11 (fullscreen), Escape (exit fullscreen without closing)
        for key in [
            KeyCode::Char('m'),
            KeyCode::V,
            KeyCode::F11,
        ] {
            reg.handle_event(
                ev_loop.session_mut(),
                HostEvent::KeyDown {
                    role: SurfaceRole::CallWindow,
                    key,
                    modifiers: Modifiers::empty(),
                },
                1.2,
            );
        }
        assert_eq!(mic_toggles.load(Ordering::Relaxed), 1);
        assert_eq!(cam_toggles.load(Ordering::Relaxed), 1);
        assert!(ctrl.snapshot().fullscreen);
        assert!(reg.call_window_fullscreen);

        reg.handle_event(
            ev_loop.session_mut(),
            HostEvent::KeyDown {
                role: SurfaceRole::CallWindow,
                key: KeyCode::Escape,
                modifiers: Modifiers::empty(),
            },
            1.3,
        );
        assert!(!ctrl.snapshot().fullscreen);
        assert!(!reg.call_window_fullscreen);
        assert!(reg.open_surfaces.contains_key(&SurfaceRole::CallWindow));

        // Escape when not fullscreen does NOT close CallWindow
        reg.handle_event(
            ev_loop.session_mut(),
            HostEvent::KeyDown {
                role: SurfaceRole::CallWindow,
                key: KeyCode::Escape,
                modifiers: Modifiers::empty(),
            },
            1.4,
        );
        assert!(reg.open_surfaces.contains_key(&SurfaceRole::CallWindow));

        // Double-click on stage toggles fullscreen; clicking mic button runs mic callback without fullscreen
        for t in [1.5, 1.6] {
            reg.handle_event(
                ev_loop.session_mut(),
                HostEvent::PointerDown {
                    role: SurfaceRole::CallWindow,
                    x: 120.0,
                    y: 120.0,
                    button: PointerButton::Left,
                    click_count: 1,
                },
                t,
            );
            reg.handle_event(
                ev_loop.session_mut(),
                HostEvent::PointerUp {
                    role: SurfaceRole::CallWindow,
                    x: 120.0,
                    y: 120.0,
                    button: PointerButton::Left,
                },
                t + 0.01,
            );
        }
        assert!(ctrl.snapshot().fullscreen);

        // Two quick clicks on the mic button trigger mic callback twice and do NOT toggle fullscreen
        let mic_btn_center = {
            let scene = reg.engine.scene(SurfaceRole::CallWindow).unwrap();
            let mic_icon_id = scene
                .nodes
                .iter()
                .find_map(|(id, n)| {
                    matches!(n.kind, NodeKind::Icon { codepoint: '\u{E720}', .. }).then_some(id)
                })
                .expect("mic icon must exist");
            let r = scene.nodes.get(mic_icon_id).unwrap().window_rect;
            (f64::from(r.x + r.width * 0.5), f64::from(r.y + r.height * 0.5))
        };
        for t in [1.62, 1.66] {
            reg.handle_event(
                ev_loop.session_mut(),
                HostEvent::PointerDown {
                    role: SurfaceRole::CallWindow,
                    x: mic_btn_center.0,
                    y: mic_btn_center.1,
                    button: PointerButton::Left,
                    click_count: 1,
                },
                t,
            );
            reg.handle_event(
                ev_loop.session_mut(),
                HostEvent::PointerUp {
                    role: SurfaceRole::CallWindow,
                    x: mic_btn_center.0,
                    y: mic_btn_center.1,
                    button: PointerButton::Left,
                },
                t + 0.01,
            );
        }
        assert_eq!(mic_toggles.load(Ordering::Relaxed), 3);
        assert!(ctrl.snapshot().fullscreen);

        // Resize updates layout cleanly
        reg.handle_event(
            ev_loop.session_mut(),
            HostEvent::Resized {
                role: SurfaceRole::CallWindow,
                width: 800,
                height: 540,
                scale: 1.0,
            },
            1.7,
        );
        assert_eq!(reg.call_window_size, Some((800, 540)));

        // End call cleanly: window stays open for the 3-second banner, then closes & releases textures
        ctrl.ended("Bob hung up");
        *active_call.lock().unwrap() = None;
        reg.step_frame_with_session(Some(ev_loop.session_mut()), 1.8);
        assert!(reg.open_surfaces.contains_key(&SurfaceRole::CallWindow));
        let ended_visible = reg
            .engine
            .scene(SurfaceRole::CallWindow)
            .unwrap()
            .nodes
            .values()
            .any(|n| matches!(&n.kind, NodeKind::Text(t) if t.text == "Bob hung up"));
        assert!(ended_visible);

        ctrl.force_close_timer_elapsed_for_test();
        reg.step_frame_with_session(Some(ev_loop.session_mut()), 5.0);
        assert!(!reg.open_surfaces.contains_key(&SurfaceRole::CallWindow));
        assert!(reg.call_window.is_none());
        assert_eq!(reg.engine.textures.iter().count(), 0);

        // User closing via OS close button hangs up and does not reopen while active_call is winding down
        let hang_ups_2 = Arc::new(AtomicUsize::new(0));
        let ctrl2 = CallWindowController::new(
            "Ada".to_string(),
            None,
            Arc::new(|| {}),
            Arc::new(|| {}),
            {
                let c = Arc::clone(&hang_ups_2);
                Arc::new(move || {
                    c.fetch_add(1, Ordering::Relaxed);
                })
            },
        );
        *active_call.lock().unwrap() = Some(Arc::clone(&ctrl2));
        reg.step_frame_with_session(Some(ev_loop.session_mut()), 5.1);
        assert!(reg.open_surfaces.contains_key(&SurfaceRole::CallWindow));

        reg.handle_event(
            ev_loop.session_mut(),
            HostEvent::CloseRequested(SurfaceRole::CallWindow),
            5.2,
        );
        assert!(!reg.open_surfaces.contains_key(&SurfaceRole::CallWindow));
        assert!(ctrl2.window_closed().is_cancelled());
        assert_eq!(hang_ups_2.load(Ordering::Relaxed), 1);

        // Even before LiveCall clears active_call, window must NOT reopen once closed by user
        reg.step_frame_with_session(Some(ev_loop.session_mut()), 5.3);
        assert!(!reg.open_surfaces.contains_key(&SurfaceRole::CallWindow));
    }

    #[test]
    fn window_registry_stream_viewer_and_badge_reconnect_ui() {
        use holm_ui::NodeKind;
        use holm_ui::display_list::Brush;
        use image::ExtendedColorType;
        use image::codecs::jpeg::JpegEncoder;
        use taffy::Display;

        struct ReconnectStreamHooks {
            names: Arc<Mutex<Vec<String>>>,
            badge_dirty: Arc<AtomicBool>,
            reconnecting_viewers: Arc<AtomicBool>,
            viewer_frames: Arc<Mutex<Vec<Vec<u8>>>>,
            viewer_reconnecting: Arc<Mutex<Option<String>>>,
            viewer_ended: Arc<Mutex<Option<String>>>,
        }

        impl StreamHooks for ReconnectStreamHooks {
            fn is_streaming(&self) -> bool {
                true
            }
            fn viewer_names(&self) -> Vec<String> {
                self.names.lock().unwrap().clone()
            }
            fn poll_badge_dirty(&mut self) -> bool {
                self.badge_dirty.swap(false, Ordering::AcqRel)
            }
            fn has_reconnecting_viewers(&self) -> bool {
                self.reconnecting_viewers.load(Ordering::Acquire)
            }
            fn drain_viewer_frames(&mut self) -> Vec<Vec<u8>> {
                std::mem::take(&mut *self.viewer_frames.lock().unwrap())
            }
            fn take_viewer_reconnecting(&mut self) -> Option<String> {
                self.viewer_reconnecting.lock().unwrap().take()
            }
            fn take_viewer_ended(&mut self) -> Option<String> {
                self.viewer_ended.lock().unwrap().take()
            }
        }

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

        let names = Arc::new(Mutex::new(Vec::<String>::new()));
        let badge_dirty = Arc::new(AtomicBool::new(false));
        let reconnecting_viewers = Arc::new(AtomicBool::new(false));
        let viewer_frames = Arc::new(Mutex::new(Vec::<Vec<u8>>::new()));
        let viewer_reconnecting = Arc::new(Mutex::new(None));
        let viewer_ended = Arc::new(Mutex::new(None));

        reg.install_social_hooks(
            Box::new(NoSharingHooks),
            Box::new(NoAccountHooks),
            Box::new(ReconnectStreamHooks {
                names: Arc::clone(&names),
                badge_dirty: Arc::clone(&badge_dirty),
                reconnecting_viewers: Arc::clone(&reconnecting_viewers),
                viewer_frames: Arc::clone(&viewer_frames),
                viewer_reconnecting: Arc::clone(&viewer_reconnecting),
                viewer_ended: Arc::clone(&viewer_ended),
            }),
            false,
        );

        reg.open_stream_viewer(ev_loop.session_mut(), "Alice").unwrap();
        reg.open_stream_badge(ev_loop.session_mut()).unwrap();

        let mut jpeg = Vec::new();
        JpegEncoder::new_with_quality(&mut jpeg, 75)
            .encode(&[200u8; 4 * 4 * 3], 4, 4, ExtendedColorType::Rgb8)
            .unwrap();

        // Deliver initial frame -> StreamViewer shows image at opacity 1.0, hides state banner
        viewer_frames.lock().unwrap().push(jpeg.clone());
        reg.step_frame_with_session(Some(ev_loop.session_mut()), 1.0);
        assert!(reg.stream_viewer.as_ref().unwrap().got_frame);
        assert!(!reg.stream_viewer.as_ref().unwrap().is_reconnecting());

        // Trigger viewer + badge reconnect
        *viewer_reconnecting.lock().unwrap() =
            Some("Connection lost · Reconnecting to Alice (1/5)…".to_string());
        reconnecting_viewers.store(true, Ordering::Release);
        badge_dirty.store(true, Ordering::Release);
        reg.step_frame_with_session(Some(ev_loop.session_mut()), 1.1);

        assert!(reg.stream_viewer.as_ref().unwrap().is_reconnecting());
        let sv_scene = reg.engine.scene(SurfaceRole::StreamViewer).unwrap();
        let has_reconn_banner = sv_scene.nodes.values().any(|n| {
            n.style.display != Display::None
                && matches!(&n.kind, NodeKind::Text(t) if t.text == "Connection lost · Reconnecting to Alice (1/5)…")
        });
        assert!(has_reconn_banner);
        let has_dimmed_picture = sv_scene.nodes.values().any(|n| {
            matches!(&n.kind, NodeKind::Image(_)) && (n.transform.opacity - 0.45).abs() < 1e-3
        });
        assert!(has_dimmed_picture);

        let badge = reg.stream_badge.as_ref().unwrap();
        assert!(badge.reconnecting);
        assert_eq!(badge.viewer_text, "Reconnecting…");
        assert_eq!(badge.tooltip_text, "Reconnecting…");
        let badge_scene = reg.engine.scene(SurfaceRole::StreamBadge).unwrap();
        let dot_visible = badge_scene.nodes.values().any(|n| {
            n.style.display != Display::None
                && matches!(
                    &n.kind,
                    NodeKind::Container { bg: Some(Brush::Solid(c)), .. } if *c == Color32(0xFFFF_9F0A)
                )
        });
        assert!(dot_visible);

        // Viewer reconnects while another viewer is watching: tooltip includes both viewer + Reconnecting
        *names.lock().unwrap() = vec!["Alice".to_string()];
        badge_dirty.store(true, Ordering::Release);
        reg.step_frame_with_session(Some(ev_loop.session_mut()), 1.2);
        let badge = reg.stream_badge.as_ref().unwrap();
        assert_eq!(badge.viewer_text, "Alice is watching");
        assert_eq!(badge.tooltip_text, "Alice · Reconnecting…");

        // Reconnect succeeds: new frame restores picture opacity 1.0, clears badge reconnect flag
        reconnecting_viewers.store(false, Ordering::Release);
        viewer_frames.lock().unwrap().push(jpeg);
        reg.step_frame_with_session(Some(ev_loop.session_mut()), 1.3);
        assert!(!reg.stream_viewer.as_ref().unwrap().is_reconnecting());
        let sv_scene = reg.engine.scene(SurfaceRole::StreamViewer).unwrap();
        let has_full_picture = sv_scene.nodes.values().any(|n| {
            matches!(&n.kind, NodeKind::Image(_)) && (n.transform.opacity - 1.0).abs() < 1e-3
        });
        assert!(has_full_picture);
        let badge = reg.stream_badge.as_ref().unwrap();
        assert!(!badge.reconnecting);
        assert_eq!(badge.tooltip_text, "Alice");
        let badge_scene = reg.engine.scene(SurfaceRole::StreamBadge).unwrap();
        let dot_hidden = badge_scene.nodes.values().all(|n| {
            !matches!(
                &n.kind,
                NodeKind::Container { bg: Some(Brush::Solid(c)), .. } if *c == Color32(0xFFFF_9F0A)
            ) || n.style.display == Display::None
        });
        assert!(dot_hidden);

        // Stream ends -> opacity 0.25 and ended text visible
        *viewer_ended.lock().unwrap() = Some("Alice stopped streaming".to_string());
        reg.step_frame_with_session(Some(ev_loop.session_mut()), 1.4);
        let sv_scene = reg.engine.scene(SurfaceRole::StreamViewer).unwrap();
        let has_ended = sv_scene.nodes.values().any(|n| {
            n.style.display != Display::None
                && matches!(&n.kind, NodeKind::Text(t) if t.text == "Alice stopped streaming")
        });
        assert!(has_ended);
    }
}

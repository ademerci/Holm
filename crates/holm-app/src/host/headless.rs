//! Deterministic headless host backend for `HOLM_SELFTEST` and unit/integration tests.

use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use holm_platform::{ClipPrivacy, ClipboardFormats, HitRect, NativeWindow, ScreenImage};
use holm_ui::{CursorKind, SurfaceRole};

use super::{
    DragOutcome, FilePickerOptions, HostBackendKind, HostClipboard, HostClipboardBridge, HostError,
    HostEvent, HostEventLoopDriver, HostSession, HostWaker, HostWindow, HostWindowSpec,
    MenuItemSpec, ScreenMonitorInfo, WakerImpl,
};

#[derive(Default)]
struct HeadlessWakeInner {
    woken: Mutex<bool>,
    cv: Condvar,
}

struct HeadlessWaker(Arc<HeadlessWakeInner>);

impl WakerImpl for HeadlessWaker {
    fn wake(&self) {
        let mut g = self.0.woken.lock().unwrap_or_else(|e| e.into_inner());
        *g = true;
        self.0.cv.notify_all();
    }

    fn clear_wake(&self) {
        let mut g = self.0.woken.lock().unwrap_or_else(|e| e.into_inner());
        *g = false;
    }
}

#[derive(Default)]
struct ClipboardState {
    text: Option<String>,
    image: Option<ScreenImage>,
    formats: Vec<String>,
    history_allowed: Option<bool>,
}

#[derive(Clone, Default)]
pub struct HeadlessClipboard {
    inner: Arc<Mutex<ClipboardState>>,
}

impl HeadlessClipboard {
    pub fn set_formats(&self, formats: Vec<String>, history_allowed: Option<bool>) {
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        g.formats = formats;
        g.history_allowed = history_allowed;
    }
}

impl HostClipboard for HeadlessClipboard {
    fn read_privacy(&self) -> ClipPrivacy {
        let g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        ClipboardFormats::judge(g.formats.iter().map(String::as_str), g.history_allowed)
    }

    fn read_text(&self) -> Option<String> {
        self.inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .text
            .clone()
    }

    fn set_text(&self, text: &str) -> bool {
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        g.text = Some(text.to_string());
        true
    }

    fn clear(&self) -> bool {
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        g.text = None;
        g.image = None;
        g.formats.clear();
        g.history_allowed = None;
        true
    }

    fn read_image_bgra(&self) -> Option<ScreenImage> {
        self.inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .image
            .clone()
    }

    fn set_image_bgra(&self, img: &ScreenImage) -> bool {
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        g.image = Some(img.clone());
        true
    }
}

pub struct HeadlessWindow {
    pub spec: HostWindowSpec,
    pub visible: bool,
    pub position: (i32, i32),
    pub size: (u32, u32),
    pub scale: f64,
    pub cursor: CursorKind,
    pub redraw_count: usize,
    pub closed: bool,
}

impl HostWindow for HeadlessWindow {
    fn role(&self) -> SurfaceRole {
        self.spec.role
    }

    fn native_window(&self) -> NativeWindow {
        NativeWindow::Headless
    }

    fn logical_size(&self) -> (u32, u32) {
        self.size
    }

    fn scale(&self) -> f64 {
        self.scale
    }

    fn set_title(&mut self, title: &str) {
        self.spec.title = title.to_string();
    }

    fn set_position(&mut self, x: i32, y: i32) {
        self.position = (x, y);
    }

    fn set_size(&mut self, width: u32, height: u32) {
        self.size = (width.max(1), height.max(1));
    }

    fn set_visible(&mut self, visible: bool) {
        self.visible = visible;
    }

    fn set_fullscreen(&mut self, fullscreen: bool) {
        self.spec.fullscreen = fullscreen;
    }

    fn activate(&mut self) {}

    fn begin_move_drag(&mut self) {}

    fn set_cursor(&mut self, cursor: CursorKind) {
        self.cursor = cursor;
    }

    fn set_allow_drop(&mut self, allow: bool) {
        self.spec.allow_drop = allow;
    }

    fn request_redraw(&mut self) {
        self.redraw_count += 1;
    }

    fn start_file_drag(&mut self, _paths: &[PathBuf]) -> DragOutcome {
        DragOutcome::None
    }

    fn close(&mut self) {
        self.closed = true;
        self.visible = false;
    }
}

pub struct HeadlessSession {
    waker: HostWaker,
    monitors: Vec<ScreenMonitorInfo>,
    windows: HashMap<SurfaceRole, HeadlessWindow>,
    clipboard: HeadlessClipboard,
    pending_events: VecDeque<HostEvent>,
    picked_files: Vec<PathBuf>,
    last_menu: Option<(SurfaceRole, Vec<MenuItemSpec>)>,
    quit: bool,
}

impl HeadlessSession {
    pub fn new(waker: HostWaker) -> Self {
        Self {
            waker,
            monitors: vec![ScreenMonitorInfo {
                id: "headless-0".to_string(),
                name: "Headless 1080p".to_string(),
                bounds_px: HitRect::new(0, 0, 1920, 1080),
                work_area_px: HitRect::new(0, 0, 1920, 1040),
                scale: 1.0,
                is_primary: true,
            }],
            windows: HashMap::new(),
            clipboard: HeadlessClipboard::default(),
            pending_events: VecDeque::new(),
            picked_files: Vec::new(),
            last_menu: None,
            quit: false,
        }
    }

    pub fn set_monitors(&mut self, monitors: Vec<ScreenMonitorInfo>) {
        self.monitors = monitors.clone();
        self.pending_events
            .push_back(HostEvent::MonitorsChanged(monitors));
        self.waker.wake();
    }

    pub fn push_event(&mut self, event: HostEvent) {
        self.pending_events.push_back(event);
        self.waker.wake();
    }

    pub fn set_picked_files(&mut self, files: Vec<PathBuf>) {
        self.picked_files = files;
    }

    pub fn last_menu(&self) -> Option<&(SurfaceRole, Vec<MenuItemSpec>)> {
        self.last_menu.as_ref()
    }

    pub fn headless_clipboard(&self) -> &HeadlessClipboard {
        &self.clipboard
    }

    pub fn headless_window(&self, role: SurfaceRole) -> Option<&HeadlessWindow> {
        self.windows.get(&role)
    }
}

impl HostSession for HeadlessSession {
    fn waker(&self) -> HostWaker {
        self.waker.clone()
    }

    fn monitors(&self) -> Vec<ScreenMonitorInfo> {
        self.monitors.clone()
    }

    fn create_window(&mut self, spec: HostWindowSpec) -> Result<NativeWindow, HostError> {
        let role = spec.role;
        let scale = self
            .primary_monitor()
            .map(|m| m.scale)
            .unwrap_or(1.0)
            .max(0.5);
        let pos = spec.position.unwrap_or((0, 0));
        let size = (spec.width.max(1), spec.height.max(1));
        self.windows.insert(
            role,
            HeadlessWindow {
                spec,
                visible: true,
                position: pos,
                size,
                scale,
                cursor: CursorKind::Default,
                redraw_count: 0,
                closed: false,
            },
        );
        self.pending_events.push_back(HostEvent::WindowReady(role));
        Ok(NativeWindow::Headless)
    }

    fn window(&self, role: SurfaceRole) -> Option<&dyn HostWindow> {
        self.windows.get(&role).map(|w| w as &dyn HostWindow)
    }

    fn window_mut(&mut self, role: SurfaceRole) -> Option<&mut dyn HostWindow> {
        self.windows.get_mut(&role).map(|w| w as &mut dyn HostWindow)
    }

    fn close_window(&mut self, role: SurfaceRole) {
        if let Some(mut w) = self.windows.remove(&role) {
            w.close();
            self.pending_events.push_back(HostEvent::Closed(role));
        }
    }

    fn clipboard(&self) -> &dyn HostClipboard {
        &self.clipboard
    }

    fn show_context_menu(
        &mut self,
        role: SurfaceRole,
        _x: f64,
        _y: f64,
        items: &[MenuItemSpec],
    ) -> bool {
        self.last_menu = Some((role, items.to_vec()));
        true
    }

    fn open_files(
        &mut self,
        _parent: Option<SurfaceRole>,
        options: &FilePickerOptions,
        request: u64,
    ) {
        let paths = if options.allow_multiple {
            self.picked_files.clone()
        } else {
            self.picked_files.first().cloned().into_iter().collect()
        };
        self.pending_events
            .push_back(HostEvent::FilesPicked { request, paths });
    }

    fn quit(&mut self) {
        self.quit = true;
        self.pending_events.push_back(HostEvent::Quit);
        self.waker.wake();
    }
}

pub struct HeadlessHostDriver {
    wake_inner: Arc<HeadlessWakeInner>,
    waker: HostWaker,
    session: HeadlessSession,
}

impl Default for HeadlessHostDriver {
    fn default() -> Self {
        Self::new()
    }
}

impl HeadlessHostDriver {
    pub fn new() -> Self {
        let wake_inner = Arc::new(HeadlessWakeInner::default());
        let waker = HostWaker::new(Arc::new(HeadlessWaker(Arc::clone(&wake_inner))));
        let session = HeadlessSession::new(waker.clone());
        Self {
            wake_inner,
            waker,
            session,
        }
    }

    pub fn session_concrete_mut(&mut self) -> &mut HeadlessSession {
        &mut self.session
    }
}

impl HostEventLoopDriver for HeadlessHostDriver {
    fn backend_kind(&self) -> HostBackendKind {
        HostBackendKind::Headless
    }

    fn session(&self) -> &dyn HostSession {
        &self.session
    }

    fn session_mut(&mut self) -> &mut dyn HostSession {
        &mut self.session
    }

    fn waker(&self) -> HostWaker {
        self.waker.clone()
    }

    fn wait_and_drain(&mut self, timeout: Option<Duration>, out: &mut Vec<HostEvent>) {
        if self.session.pending_events.is_empty() && !self.session.quit {
            let mut g = self
                .wake_inner
                .woken
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            if !*g {
                match timeout {
                    Some(dur) if !dur.is_zero() => {
                        let (guard, timed_out) = self
                            .wake_inner
                            .cv
                            .wait_timeout(g, dur)
                            .unwrap_or_else(|e| e.into_inner());
                        g = guard;
                        if timed_out.timed_out() && !*g {
                            self.session.pending_events.push_back(HostEvent::TimerDue);
                        }
                    }
                    Some(_) => {
                        self.session.pending_events.push_back(HostEvent::TimerDue);
                    }
                    None => {
                        while !*g {
                            g = self
                                .wake_inner
                                .cv
                                .wait(g)
                                .unwrap_or_else(|e| e.into_inner());
                        }
                    }
                }
            }
            if *g {
                *g = false;
                if self.session.pending_events.is_empty() {
                    self.session.pending_events.push_back(HostEvent::Wakeup);
                }
            }
        } else {
            let mut g = self
                .wake_inner
                .woken
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            *g = false;
        }

        while let Some(ev) = self.session.pending_events.pop_front() {
            out.push(ev);
        }
    }

    fn should_quit(&self) -> bool {
        self.session.quit
    }
}

pub fn clipboard_bridge(clip: &dyn HostClipboard) -> HostClipboardBridge<'_> {
    HostClipboardBridge(clip)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::host::{HostEventLoop, LoopControl};
    use holm_ui::ClipboardBridge;

    #[test]
    fn headless_clipboard_privacy_and_bridge_roundtrip() {
        let driver = HeadlessHostDriver::new();
        let clip = driver.session.headless_clipboard();

        assert_eq!(clip.read_privacy(), ClipPrivacy::Keep);
        assert!(clip.set_text("hello holm"));
        assert_eq!(clip.read_text().as_deref(), Some("hello holm"));

        {
            let mut bridge = clipboard_bridge(clip);
            assert_eq!(bridge.get_text().as_deref(), Some("hello holm"));
            bridge.set_text("from bridge");
        }
        assert_eq!(clip.read_text().as_deref(), Some("from bridge"));

        clip.set_formats(vec!["x-kde-passwordManagerHint".into()], None);
        assert_eq!(clip.read_privacy(), ClipPrivacy::Private);
        clip.set_formats(vec!["text/plain".into()], Some(false));
        assert_eq!(clip.read_privacy(), ClipPrivacy::Skip);

        assert!(clip.clear());
        assert_eq!(clip.read_text(), None);
        assert_eq!(clip.read_privacy(), ClipPrivacy::Keep);
    }

    #[test]
    fn headless_event_loop_blocks_until_waker_or_timer_without_spinning() {
        let mut ev_loop = HostEventLoop::new(Box::new(HeadlessHostDriver::new()));
        let waker = ev_loop.waker();
        let queue = ev_loop.wake_queue();

        let ran = Arc::new(Mutex::new(false));
        let ran_bg = Arc::clone(&ran);
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(15));
            queue
                .lock()
                .unwrap()
                .push_back(Box::new(move || *ran_bg.lock().unwrap() = true));
            waker.wake();
        });

        let mut seen = Vec::new();
        // timeout = None tests indefinite blocking wakeup from background thread
        let ctrl = ev_loop.step_once(
            |_, _| None,
            |sess, ev| {
                seen.push(ev);
                sess.quit();
                LoopControl::Exit
            },
        );
        assert_eq!(ctrl, LoopControl::Exit);
        assert!(*ran.lock().unwrap());
        assert_eq!(seen, vec![HostEvent::Wakeup]);
    }
}

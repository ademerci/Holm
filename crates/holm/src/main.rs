//! The program `holm`. So far it runs the overlay window of `overlay-window.md`: the core's area `Overlay`, the notch
//! window made with `winit` and handed to the backend, the order rule and the present loop (`run.rs`). The other
//! areas, the settings from disk and the UI's pointer intents come with wave 4 (findings-pkg-3-1.md).

mod call_links;
mod jobs;
mod phone_inbox;
mod run;

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use holm_base::msg::{Mono, Now, OpId, Seed, Wall, WorkerId};
use holm_core::overlay::{Effect as Ov, Event as OvEvent, NotchFrame, Settings};
use holm_core::{Core, Effect, Event};
use holm_platform::{EventSender, PlatformEvent, Rect, Threads, WindowId, WindowKind};
use run::{After, Presented, Runner, Windows};
use winit::application::ApplicationHandler;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use winit::window::{Window, WindowAttributes};

#[cfg(windows)]
type Plat = Arc<holm_platform_windows::WindowsPlatform>;
#[cfg(target_os = "linux")]
type Plat = Arc<holm_platform_linux::system::LinuxPlatform>;

struct Spawn;
impl Threads for Spawn {
    fn spawn(&self, worker: WorkerId, stack: usize, body: Box<dyn FnOnce() + Send>) {
        let _ = std::thread::Builder::new()
            .name(format!("{worker:?}"))
            .stack_size(stack)
            .spawn(body);
    }
    fn took(&self, _: OpId) {}
}

fn start_platform(send: EventSender) -> Plat {
    #[cfg(windows)]
    return holm_platform_windows::WindowsPlatform::start(send, Arc::new(Spawn));
    #[cfg(target_os = "linux")]
    return Arc::new(holm_platform_linux::system::LinuxPlatform::start(
        send,
        Arc::new(Spawn),
        None,
    ));
}

/// The windows of the program and the calls that hand them to the backend.
struct Wins<'a> {
    el: &'a ActiveEventLoop,
    map: &'a mut HashMap<WindowId, Window>,
    plat: &'a Plat,
}

impl Windows for Wins<'_> {
    fn create(&mut self, id: WindowId, kind: WindowKind) -> Result<(), &'static str> {
        let overlay = kind == WindowKind::Overlay;
        #[allow(unused_mut)]
        let mut a = WindowAttributes::default()
            .with_title("Holm")
            .with_visible(false)
            .with_transparent(overlay)
            .with_decorations(!overlay)
            .with_resizable(!overlay)
            .with_active(!overlay);
        #[cfg(windows)]
        {
            use winit::platform::windows::WindowAttributesExtWindows;
            a = a.with_drag_and_drop(false);
        }
        let w = self.el.create_window(a).map_err(|_| "window not made")?;
        let raw = w.window_handle().map_err(|_| "no window handle")?.as_raw();
        #[cfg(windows)]
        {
            let RawWindowHandle::Win32(h) = raw else {
                return Err("not a Win32 window");
            };
            self.plat.attach(id, kind, h.hwnd.get(), None)?;
        }
        #[cfg(target_os = "linux")]
        {
            let xid = match raw {
                RawWindowHandle::Xlib(h) => h.window as u32,
                RawWindowHandle::Xcb(h) => h.window.get(),
                _ => return Err("not an X11 window"),
            };
            self.plat.adopt_window(xid, id, kind);
        }
        self.map.insert(id, w);
        Ok(())
    }

    fn destroy(&mut self, id: WindowId) {
        #[cfg(windows)]
        let _ = holm_platform::OverlayWindow::destroy(&**self.plat, id);
        #[cfg(target_os = "linux")]
        self.plat.forget_window(id);
        self.map.remove(&id);
    }

    fn present(&mut self, id: WindowId, buffer: &[u8], area: Rect, changed: &[Rect]) -> Presented {
        #[cfg(windows)]
        return match self.plat.present(id, buffer, area, changed) {
            holm_platform_windows::Presented::Done => Presented::Done,
            holm_platform_windows::Presented::Failed => Presented::Failed,
        };
        #[cfg(target_os = "linux")]
        return match self.plat.present(id, buffer, area, changed) {
            holm_platform_linux::x11::Presented::Done => Presented::Done,
            holm_platform_linux::x11::Presented::NotYet => Presented::NotYet,
            holm_platform_linux::x11::Presented::Failed => Presented::Failed,
        };
    }
}

/// The last picture of the notch, kept for a present that must be tried again.
struct Pending {
    buffer: Vec<u8>,
    area: Rect,
}

struct App {
    start: Instant,
    send: EventSender,
    plat: Option<Plat>,
    core: Core,
    run: Runner,
    windows: HashMap<WindowId, Window>,
    pending: Option<Pending>,
    retry_at: Option<Instant>,
}

impl App {
    fn now(&self) -> Now {
        let wall = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_millis() as i64);
        Now {
            mono: Mono(self.start.elapsed().as_millis() as u64),
            wall: Wall(wall),
        }
    }

    fn seed() -> Seed {
        // shortcut: the seed from the clock until the program takes it from the system's random source (wave 4).
        let mut s = [0u8; 32];
        let t = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        s[..16].copy_from_slice(&t.to_le_bytes());
        Seed(s)
    }

    /// One call of the core and everything its batch asks for, in order; answers the program gives go back in.
    fn handle(&mut self, el: &ActiveEventLoop, e: Event) {
        let mut queue = vec![e];
        while let Some(e) = queue.pop() {
            let out = self.core.handle(e, self.now(), Self::seed());
            let mut batch = Vec::new();
            for x in out {
                match x {
                    Effect::Overlay(o) => batch.push(o),
                    Effect::System(holm_core::common::SystemEffect::Exit { code }) => {
                        el.exit();
                        if code != 0 {
                            std::process::exit(code as i32);
                        }
                    }
                    _ => {}
                }
            }
            let Some(plat) = self.plat.as_ref() else {
                return;
            };
            let mut w = Wins {
                el,
                map: &mut self.windows,
                plat,
            };
            let (later, back) = self.run.carry_out(batch, &mut w, &**plat);
            for v in later {
                match v {
                    Ov::Frame(f) => {
                        if let Some(ev) = self.frame(el, f) {
                            queue.push(Event::Overlay(ev));
                        }
                    }
                    Ov::NotchStartFailed { reason } => {
                        eprintln!("holm: the notch window could not be made ({reason})");
                        el.exit();
                    }
                    // shortcut: fades, the dialog, menus and saving settings wait for the UI and the disk of wave 4.
                    _ => {}
                }
            }
            queue.extend(back.into_iter().map(Event::Overlay));
        }
        self.schedule(el);
    }

    /// Draws the notch buffer of a frame and presents it.
    fn frame(&mut self, el: &ActiveEventLoop, f: NotchFrame) -> Option<OvEvent> {
        // shortcut: the closed shape until `motion.md` hands the drawn shape to the UI (package 3.5).
        let shape = holm_view::motion::Shape {
            w: 185.0,
            h: 32.0,
            radius: 10.0,
            ear: 10.0,
            scale: 1.0,
            lean: 0.0,
        };
        let a = f.buffer;
        let buffer = holm_ui::paint::notch_buffer(
            &shape,
            f.notch_x - a.x as f64,
            f.fit_scale * f.scaling,
            a.width.max(0) as u16,
            a.height.max(0) as u16,
        );
        self.pending = Some(Pending { buffer, area: a });
        self.present(el)
    }

    fn present(&mut self, el: &ActiveEventLoop) -> Option<OvEvent> {
        let (Some(p), Some(plat)) = (self.pending.as_ref(), self.plat.as_ref()) else {
            return None;
        };
        let mut w = Wins {
            el,
            map: &mut self.windows,
            plat,
        };
        let all = Rect {
            x: 0,
            y: 0,
            width: p.area.width,
            height: p.area.height,
        };
        match self
            .run
            .present(&mut w, WindowId::Notch, &p.buffer, p.area, &[all])
        {
            After::Nothing => {
                self.retry_at = None;
                None
            }
            After::Retry => {
                self.retry_at = Some(Instant::now() + Duration::from_millis(10));
                None
            }
            After::Event(e) => {
                self.retry_at = None;
                self.pending = None;
                Some(e)
            }
        }
    }

    fn schedule(&self, el: &ActiveEventLoop) {
        let core = self
            .core
            .wake(self.now())
            .map(|m| self.start + Duration::from_millis(m.0));
        match [core, self.retry_at].into_iter().flatten().min() {
            Some(at) => el.set_control_flow(ControlFlow::WaitUntil(at)),
            None => el.set_control_flow(ControlFlow::Wait),
        }
    }
}

impl ApplicationHandler<PlatformEvent> for App {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.plat.is_some() {
            return;
        }
        self.plat = Some(start_platform(self.send.clone()));
        let top = std::env::var("HOLM_DEV_TOP")
            .ok()
            .filter(|_| cfg!(debug_assertions))
            .and_then(|v| v.parse().ok());
        self.handle(el, Event::Overlay(OvEvent::TopOffset(top.unwrap_or(0))));
        // shortcut: default settings until the disk of `storage.md` is wired in (wave 4).
        self.handle(el, Event::Overlay(OvEvent::Settings(Settings::default())));
        self.handle(el, Event::System(holm_core::common::SystemEvent::Started));
    }

    fn user_event(&mut self, el: &ActiveEventLoop, e: PlatformEvent) {
        if let Some(ev) = self.run.translate(e) {
            self.handle(el, Event::Overlay(ev));
        }
    }

    fn window_event(&mut self, el: &ActiveEventLoop, id: winit::window::WindowId, e: WindowEvent) {
        let notch = self.windows.get(&WindowId::Notch).map(|w| w.id());
        // X11: a frame waiting for the window's new size is presented again at the resize event.
        if let WindowEvent::Resized(_) = e
            && Some(id) == notch
            && self.retry_at.is_some()
            && let Some(ev) = self.present(el)
        {
            self.handle(el, Event::Overlay(ev));
        }
    }

    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        if self.retry_at.is_some_and(|t| t <= Instant::now())
            && let Some(ev) = self.present(el)
        {
            self.handle(el, Event::Overlay(ev));
        }
        for k in self.core.take_due(self.now()) {
            self.handle(el, Event::Timer(k));
        }
        self.schedule(el);
    }
}

fn main() {
    let el = match EventLoop::<PlatformEvent>::with_user_event().build() {
        Ok(el) => el,
        Err(e) => {
            eprintln!("holm: no event loop ({e})");
            std::process::exit(1);
        }
    };
    let proxy = el.create_proxy();
    let send: EventSender = Arc::new(move |e| {
        let _ = proxy.send_event(e);
    });
    let mut app = App {
        start: Instant::now(),
        send,
        plat: None,
        core: Core::new(),
        run: Runner::default(),
        windows: HashMap::new(),
        pending: None,
        retry_at: None,
    };
    if let Err(e) = el.run_app(&mut app) {
        eprintln!("holm: {e}");
        std::process::exit(1);
    }
}

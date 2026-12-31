//! Prototype shell (docs/design/prototype.md). With no `--piece` it is job M1, the floor: an empty
//! transparent, click-through, always-on-top window at the top of the primary screen, with our
//! presenter and one half see-through square as the probe target. No core, no network, no data folder.
mod painter;
#[cfg(windows)]
#[path = "present_windows.rs"]
mod present;
#[cfg(target_os = "linux")]
#[path = "present_x11.rs"]
mod present;

use painter::{NoPainter, Painter};
use std::io::Write;
use std::path::PathBuf;
use std::time::{Duration, Instant};
use winit::application::ApplicationHandler;
use winit::dpi::{PhysicalPosition, PhysicalSize};
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, EventLoop, EventLoopProxy};
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use winit::window::{Window, WindowId, WindowLevel};

const WIDTH: f64 = 560.0; // the fixed box of the closed notch (overlay-window.md OVL-001)
const HEIGHT: f64 = 80.0;
const SQUARE: (f64, f64) = (150.0, 30.0); // the closed shape of P2, here a plain probe square

#[derive(Default)]
struct Args {
    piece: Option<String>,
    pose: Option<String>,
    snow: Option<String>,
    pictures: Option<PathBuf>,
    log: Option<PathBuf>,
    resumed_after: Option<f64>,
}

fn parse() -> Result<Args, String> {
    let mut a = Args::default();
    let mut it = std::env::args().skip(1);
    while let Some(flag) = it.next() {
        let mut val = || it.next().ok_or(format!("{flag} needs a value"));
        match flag.as_str() {
            "--piece" => a.piece = Some(val()?),
            "--pose" => match val()?.as_str() {
                p @ ("closed" | "open" | "hold") => a.pose = Some(p.into()),
                p => return Err(format!("--pose {p}: closed, open or hold (P4 stays open)")),
            },
            "--snow" => match val()?.as_str() {
                v @ ("flakes" | "all") => a.snow = Some(v.into()),
                v => return Err(format!("--snow {v}: flakes or all")),
            },
            "--pictures" => a.pictures = Some(val()?.into()),
            "--log" => a.log = Some(val()?.into()),
            "--resumed-after" => a.resumed_after = Some(val()?.parse().map_err(|_| "--resumed-after <seconds>")?),
            f => return Err(format!("unknown option {f}")),
        }
    }
    Ok(a)
}

enum UserEvent {
    /// Stands in for the backend's `Resumed`; answered with `ReassertKinds` (overlay-window.md).
    Resumed,
}

struct App {
    args: Args,
    started: Instant,
    proxy: EventLoopProxy<UserEvent>,
    window: Option<Window>,
    presenter: Option<present::Presenter>,
    painter: NoPainter,
    size: (u32, u32),
    square: (i32, i32, u32, u32),
    log: Vec<String>,
    presented: bool,
    exit_code: i32,
}

impl App {
    fn note(&mut self, line: String) {
        println!("{line}");
        self.log.push(line);
    }

    fn frame(&mut self) -> Vec<u32> {
        let (w, h) = self.size;
        self.painter.begin(w, h);
        let mut px = self.painter.finish().to_vec();
        let (sx, sy, sw, sh) = self.square;
        for y in sy..sy + sh as i32 {
            for x in sx..sx + sw as i32 {
                px[(y as u32 * w + x as u32) as usize] = 0x8040_4040; // half see-through, premultiplied
            }
        }
        px
    }

    fn present(&mut self) {
        let px = self.frame();
        let (w, h) = self.size;
        let ok = self.presenter.as_mut().is_some_and(|p| p.present(&px, w, h));
        if !self.presented {
            self.presented = true;
            let ms = self.started.elapsed().as_millis();
            self.note(format!("first picture: {} after {ms} ms", if ok { "presented" } else { "FAILED" }));
            if !ok {
                self.exit_code = 1;
            }
        }
    }

    fn write_log(&self) {
        if let Some(dir) = &self.args.log {
            let _ = std::fs::create_dir_all(dir);
            if let Ok(mut f) = std::fs::File::create(dir.join("m1.log")) {
                let _ = writeln!(f, "{}", self.log.join("\n"));
            }
        }
    }
}

impl ApplicationHandler<UserEvent> for App {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let monitor = el.primary_monitor().or_else(|| el.available_monitors().next());
        let (mpos, msize, scale) = monitor
            .map(|m| (m.position(), m.size(), m.scale_factor()))
            .unwrap_or((PhysicalPosition::new(0, 0), PhysicalSize::new(1920, 1080), 1.0));
        let system = if cfg!(windows) { "Windows" } else { "Linux" };
        self.note(format!("system: {system}"));
        self.note(format!("scaling: {scale}"));

        #[cfg(feature = "paint-vello")]
        if let Some(dir) = self.args.pictures.clone() {
            self.exit_code = paint_vello::pictures(&dir, system, scale).map_or_else(|e| { eprintln!("pictures: {e}"); 1 }, |_| 0);
            el.exit();
            return;
        }
        #[cfg(feature = "paint-skia")]
        if let Some(dir) = self.args.pictures.clone() {
            self.exit_code = paint_skia::pictures(&dir, system, scale).map_or_else(|e| { eprintln!("pictures: {e}"); 1 }, |_| 0);
            el.exit();
            return;
        }
        if let Some(dir) = self.args.pictures.clone() {
            // No painter is built yet (B4), so only report.txt; no picture is faked.
            let _ = std::fs::create_dir_all(&dir);
            let report = format!("system: {system}\nbackend: none (M1, no painter)\nscaling: {scale}\n");
            self.exit_code = std::fs::write(dir.join("report.txt"), report).map_or(1, |_| 0);
            el.exit();
            return;
        }

        let size = PhysicalSize::new((WIDTH * scale).round() as u32, (HEIGHT * scale).round() as u32);
        let pos = PhysicalPosition::new(mpos.x + (msize.width as i32 - size.width as i32) / 2, mpos.y);
        let (sw, sh) = ((SQUARE.0 * scale).round() as u32, (SQUARE.1 * scale).round() as u32);
        self.size = (size.width, size.height);
        self.square = (((size.width - sw) / 2) as i32, 0, sw, sh);

        #[allow(unused_mut)]
        let mut attrs = Window::default_attributes()
            .with_title("Holm prototype")
            .with_decorations(false)
            .with_transparent(true)
            .with_resizable(false)
            .with_active(false)
            .with_window_level(WindowLevel::AlwaysOnTop)
            .with_inner_size(size)
            .with_position(pos);
        #[cfg(windows)]
        {
            use winit::platform::windows::WindowAttributesExtWindows;
            attrs = attrs.with_skip_taskbar(true);
        }
        #[cfg(target_os = "linux")]
        {
            use winit::platform::x11::{WindowAttributesExtX11, WindowType};
            attrs = attrs.with_x11_window_type(vec![WindowType::Dock]);
        }
        let window = match el.create_window(attrs) {
            Ok(w) => w,
            Err(e) => {
                self.note(format!("window: FAILED {e}"));
                self.exit_code = 1;
                el.exit();
                return;
            }
        };
        let raw = window.window_handle().map(|h| h.as_raw());
        let presenter = match raw {
            #[cfg(windows)]
            Ok(RawWindowHandle::Win32(h)) => Some(present::Presenter::new(h.hwnd.get())),
            #[cfg(target_os = "linux")]
            Ok(RawWindowHandle::Xlib(h)) => present::Presenter::new(h.window as u32).ok(),
            #[cfg(target_os = "linux")]
            Ok(RawWindowHandle::Xcb(h)) => present::Presenter::new(h.window.get()).ok(),
            _ => None,
        };
        let Some(mut presenter) = presenter else {
            self.note("presenter: FAILED".into());
            self.exit_code = 1;
            el.exit();
            return;
        };
        let input = presenter.set_input_rect(self.square);
        self.note(format!("backend: {}", presenter.backend()));
        self.note(format!("window: {}x{} at {},{}", size.width, size.height, pos.x, pos.y));
        self.note(format!("input region: {} {:?}", if input { "set" } else { "FAILED" }, self.square));
        if cfg!(windows) {
            self.note(format!("capture exclusion: {}", if presenter.excluded { "on" } else { "refused" }));
        }
        if !input {
            self.exit_code = 1;
        }
        self.presenter = Some(presenter);
        self.window = Some(window);
        self.present();

        if let Some(secs) = self.args.resumed_after {
            let proxy = self.proxy.clone();
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_secs_f64(secs));
                let _ = proxy.send_event(UserEvent::Resumed);
            });
        }
    }

    fn user_event(&mut self, _: &ActiveEventLoop, event: UserEvent) {
        match event {
            UserEvent::Resumed => {
                if let Some(w) = &self.window {
                    w.set_window_level(WindowLevel::AlwaysOnTop);
                }
                if let Some(p) = &self.presenter {
                    p.reassert_kinds();
                }
                self.note("resumed: kinds reasserted".into());
                self.write_log();
            }
        }
    }

    fn window_event(&mut self, el: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::RedrawRequested => self.present(),
            WindowEvent::CloseRequested => el.exit(),
            _ => {}
        }
        if self.presented && self.log.len() < 16 {
            self.write_log();
        }
    }
}

fn main() {
    let args = match parse() {
        Ok(a) => a,
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(2);
        }
    };
    #[cfg(any(feature = "paint-vello", feature = "paint-skia"))]
    if let Some(p) = args.piece.as_deref().filter(|p| pieces::NAMES.contains(p)) {
        std::process::exit(pieces::run(p, args.pose.as_deref(), args.snow.as_deref(), args.log.as_deref()));
    }
    if let Some(p) = &args.piece {
        // The pieces come with the painters (prototype.md B4); M1 is the run without --piece.
        eprintln!("piece {p} (pose {}) is not built yet", args.pose.as_deref().unwrap_or("closed"));
        std::process::exit(2);
    }
    let el = EventLoop::<UserEvent>::with_user_event().build().expect("event loop");
    let mut app = App {
        args,
        started: Instant::now(),
        proxy: el.create_proxy(),
        window: None,
        presenter: None,
        painter: NoPainter::default(),
        size: (0, 0),
        square: (0, 0, 0, 0),
        log: Vec::new(),
        presented: false,
        exit_code: 0,
    };
    if let Err(e) = el.run_app(&mut app) {
        eprintln!("event loop: {e}");
        app.exit_code = 1;
    }
    app.write_log();
    std::process::exit(app.exit_code);
}

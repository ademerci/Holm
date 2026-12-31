//! The piece runs of prototype.md part A: P1, P2, P3, P6, P7, drawn with candidate 1 (`paint-vello`)
//! or, with feature `skia`, candidate 2 (`paint-skia`). The shell calls `run` for `--piece <name>`; each
//! run but P1 and the snow of P7 (M2 and M5 run until stopped) ends by itself, writes `<name>.log` and
//! returns 0 if its pass line held, else 1.
#[cfg(windows)]
#[path = "../../shell/src/present_windows.rs"]
#[allow(dead_code)]
mod present;
#[cfg(target_os = "linux")]
#[path = "../../shell/src/present_x11.rs"]
#[allow(dead_code)]
mod present;
mod inject;
pub mod spring;

#[cfg(feature = "skia")]
use paint_skia::{self as paint, SkiaPainter as ThePainter};
#[cfg(not(feature = "skia"))]
use paint_vello::{self as paint, VelloPainter as ThePainter};
use paint::painter::{Brush, Glyph, Path as Shape, Picture, Seg};
use paint::{Painter, Text, argb, draw_text, notch, rounded};
use spring::{CLOSED, GROW, OPEN, SHRINK, Spring};
use std::path::Path;
use std::time::{Duration, Instant};
use winit::application::ApplicationHandler;
use winit::dpi::{PhysicalPosition, PhysicalSize};
use winit::event::{ElementState, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{Key, NamedKey};
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use winit::window::{Window, WindowId, WindowLevel};

pub const NAMES: [&str; 7] = ["p1", "p2", "p3", "p6", "p7", "m7", "m7-giveback"];
const MS: Duration = Duration::from_millis(1);

/// `pose`: closed or open (P1); `snow`: flakes or all (P7, job M5).
pub fn run(name: &str, pose: Option<&str>, snow: Option<&str>, log: Option<&Path>) -> i32 {
    let piece: Box<dyn Piece> = match name {
        "p1" => Box::new(P1 { open: pose == Some("open"), win: None }),
        "p2" => Box::new(P2::default()),
        "p3" => Box::new(P3::default()),
        "p6" => Box::new(P6::default()),
        "m7" | "m7-giveback" => Box::new(M7::new(name == "m7-giveback")),
        _ => Box::new(P7 { snow: snow.map(|s| s == "all"), ..Default::default() }),
    };
    let mut r = Runner { piece, c: None, started: false, done: false };
    let ok = match EventLoop::new().map(|el| el.run_app(&mut r)) {
        Ok(Ok(())) => r.c.as_ref().is_some_and(|c| c.ok),
        e => {
            eprintln!("event loop: {e:?}");
            false
        }
    };
    if let (Some(dir), Some(c)) = (log, &r.c) {
        let _ = std::fs::create_dir_all(dir);
        let _ = std::fs::write(dir.join(format!("{name}.log")), c.log.join("\n") + "\n");
    }
    println!("{name}: {}", if ok { "passed" } else { "FAILED" });
    if ok { 0 } else { 1 }
}

/// What every piece shares: log, pass flag, clock, painter, text and the primary screen.
struct Ctx {
    log: Vec<String>,
    ok: bool,
    t0: Instant,
    p: ThePainter,
    text: Text,
    scale: f64,
    origin: (i32, i32),
    screen: (u32, u32),
}

impl Ctx {
    fn note(&mut self, s: String) {
        self.log.push(s);
    }
    fn check(&mut self, ok: bool, s: String) {
        self.ok &= ok;
        self.log.push(format!("{} {s}", if ok { "ok" } else { "FAILED" }));
    }
    fn ms(&self, t: Instant) -> f64 {
        t.duration_since(self.t0).as_secs_f64() * 1000.0
    }
    fn px(&self, v: f64) -> u32 {
        (v * self.scale).round() as u32
    }
}

struct Win {
    w: Window,
    pres: present::Presenter,
    size: (u32, u32),
}

impl Win {
    /// A window of `size` logical px with its top left at `at` logical px from the screen's top left.
    /// `shown` false: created hidden, for a window that gets an accesskit adapter first (P7).
    fn open(el: &ActiveEventLoop, c: &Ctx, title: &str, size: (f64, f64), at: (f64, f64), notch: bool, shown: bool) -> Win {
        let sz = PhysicalSize::new(c.px(size.0), c.px(size.1));
        let pos = PhysicalPosition::new(c.origin.0 + c.px(at.0) as i32, c.origin.1 + c.px(at.1) as i32);
        #[allow(unused_mut)]
        let mut a = Window::default_attributes()
            .with_title(title)
            .with_decorations(false)
            // Only the notch is see-through: X redirects ARGB windows, and a redirected cover would never occlude P6.
            .with_transparent(notch)
            .with_resizable(false)
            .with_visible(shown)
            .with_inner_size(sz)
            .with_position(pos);
        if notch {
            a = a.with_active(false).with_window_level(WindowLevel::AlwaysOnTop);
            #[cfg(target_os = "linux")]
            {
                use winit::platform::x11::{WindowAttributesExtX11, WindowType};
                a = a.with_x11_window_type(vec![WindowType::Dock]);
            }
        }
        let w = el.create_window(a).expect("window");
        let pres = Self::presenter(&w);
        Win { w, pres, size: (sz.width, sz.height) }
    }
    fn presenter(w: &Window) -> present::Presenter {
        match w.window_handle().map(|h| h.as_raw()) {
            #[cfg(windows)]
            Ok(RawWindowHandle::Win32(h)) => present::Presenter::new(h.hwnd.get()),
            #[cfg(target_os = "linux")]
            Ok(RawWindowHandle::Xlib(h)) => present::Presenter::new(h.window as u32).expect("presenter"),
            #[cfg(target_os = "linux")]
            Ok(RawWindowHandle::Xcb(h)) => present::Presenter::new(h.window.get()).expect("presenter"),
            h => panic!("no presenter for {h:?}"),
        }
    }
    fn show(&mut self, px: &[u32]) -> bool {
        self.pres.present(px, self.size.0, self.size.1)
    }
    fn fill(&mut self, c: u32) -> bool {
        let px = vec![c; (self.size.0 * self.size.1) as usize];
        self.show(&px)
    }
    fn screen_pos(&self) -> (i32, i32) {
        self.w.inner_position().map(|p| (p.x, p.y)).unwrap_or_default()
    }
}

trait Piece {
    fn start(&mut self, c: &mut Ctx, el: &ActiveEventLoop);
    /// Called after each round of events; returns when to be called again, or None when done.
    fn tick(&mut self, c: &mut Ctx, el: &ActiveEventLoop, now: Instant) -> Option<Instant>;
    fn event(&mut self, _c: &mut Ctx, _id: WindowId, _e: &WindowEvent) {}
}

struct Runner {
    piece: Box<dyn Piece>,
    c: Option<Ctx>,
    started: bool,
    done: bool,
}

impl ApplicationHandler for Runner {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.started {
            return;
        }
        self.started = true;
        let m = el.primary_monitor().or_else(|| el.available_monitors().next());
        let (pos, size, scale) =
            m.map(|m| (m.position(), m.size(), m.scale_factor())).unwrap_or((PhysicalPosition::new(0, 0), PhysicalSize::new(1920, 1080), 1.0));
        let mut c = Ctx {
            log: vec![format!("system: {}", if cfg!(windows) { "Windows" } else { "Linux" }), format!("backend: {}", paint::BACKEND), format!("scaling: {scale}")],
            ok: true,
            t0: Instant::now(),
            p: ThePainter::default(),
            text: Text::default(),
            scale,
            origin: (pos.x, pos.y),
            screen: (size.width, size.height),
        };
        self.piece.start(&mut c, el);
        self.c = Some(c);
    }
    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        let Some(c) = self.c.as_mut().filter(|_| !self.done) else { return };
        match self.piece.tick(c, el, Instant::now()) {
            Some(at) => el.set_control_flow(ControlFlow::WaitUntil(at)),
            None => {
                self.done = true; // winit may call once more before it exits
                el.exit()
            }
        }
    }
    fn window_event(&mut self, _: &ActiveEventLoop, id: WindowId, e: WindowEvent) {
        if let Some(c) = self.c.as_mut() {
            self.piece.event(c, id, &e);
        }
    }
}

fn median(v: &mut [f64]) -> f64 {
    v.sort_by(f64::total_cmp);
    v.get(v.len() / 2).copied().unwrap_or(0.0)
}

// ---------------------------------------------------------------------------------------------
// P2: opening and closing with the springs, frames at most 33 ms apart inside one move.

#[derive(Default)]
struct P2 {
    win: Option<Win>,
    sp: Option<[Spring; 5]>,
    opening: bool,
    moving: bool,
    last: Option<Instant>,
    frames: u32,
    gaps: Vec<f64>,
    draws: Vec<f64>,
    idle_from: Option<Instant>,
    redraws_idle: u32,
}

impl P2 {
    fn draw(&mut self, c: &mut Ctx) -> bool {
        let v: Vec<f32> = self.sp.as_ref().unwrap().iter().map(|sp| sp.value as f32).collect();
        draw_notch(c, self.win.as_mut().unwrap(), &v)
    }
}

/// The notch of P1 and P2 at spring values `v` (width, height, radius, ear, scale), Classic, with `09:41`.
fn draw_notch(c: &mut Ctx, win: &mut Win, v: &[f32]) -> bool {
    let s = c.scale as f32;
    c.p.begin(win.size.0, win.size.1);
    let (w, h, r, e) = (v[0] * v[4], v[1] * v[4], v[2] * v[4], v[3] * v[4]);
    let left = (560.0 - w) / 2.0;
    let shape = notch(left, w, h, r, e, s);
    c.p.fill_path(&shape, &Brush::Solid(argb(paint::CLASSIC.fill)));
    // shortcut: the row of eight icons is left out (the icon font is not in fixtures yet); add it with the font.
    c.p.push_clip(&shape);
    let l = c.text.layout("09:41", 40.0, 300.0, s, None);
    draw_text(&mut c.p, &l, (left + 22.0) * s, 20.0 * s, &Brush::Solid(argb(0xFFFFFFFF)));
    c.p.pop_clip();
    let px = c.p.finish().to_vec();
    win.show(&px)
}

// ---------------------------------------------------------------------------------------------
// P1 for job M2: the closed (or open) notch drawn once, then at rest until stopped.

struct P1 {
    open: bool,
    win: Option<Win>,
}

impl Piece for P1 {
    fn start(&mut self, c: &mut Ctx, el: &ActiveEventLoop) {
        let at = ((c.screen.0 as f64 / c.scale - 560.0) / 2.0, 0.0);
        // The fixed box of P2 (560 x 310), as the real overlay keeps it; the input rectangle is the shape's.
        let mut win = Win::open(el, c, "Holm prototype P1", (560.0, 310.0), at, true, true);
        let v = if self.open { OPEN } else { CLOSED }.map(|v| v as f32);
        let shown = draw_notch(c, &mut win, &v);
        let (w, h) = (c.px(v[0] as f64), c.px(v[1] as f64));
        let input = win.pres.set_input_rect(((win.size.0 - w) as i32 / 2, 0, w, h));
        c.check(shown && input, format!("{} notch presented with its input rectangle", if self.open { "open" } else { "closed" }));
        self.win = Some(win);
    }
    fn tick(&mut self, _: &mut Ctx, _: &ActiveEventLoop, now: Instant) -> Option<Instant> {
        Some(now + Duration::from_secs(3600)) // at rest: nothing to do until measure.py stops it
    }
}

impl Piece for P2 {
    fn start(&mut self, c: &mut Ctx, el: &ActiveEventLoop) {
        let at = ((c.screen.0 as f64 / c.scale - 560.0) / 2.0, 0.0);
        self.win = Some(Win::open(el, c, "Holm prototype P2", (560.0, 310.0), at, true, true));
        self.sp = Some(spring::springs(CLOSED));
        self.opening = true;
        c.note("frame: index time_ms gap_ms draw_ms (gap empty for the first frame of a move)".into());
    }

    fn tick(&mut self, c: &mut Ctx, _: &ActiveEventLoop, now: Instant) -> Option<Instant> {
        if let Some(from) = self.idle_from {
            if now < from + Duration::from_secs(10) {
                return Some(from + Duration::from_secs(10));
            }
            let (max, med) = (self.gaps.iter().cloned().fold(0.0, f64::max), median(&mut self.gaps.clone()));
            c.note(format!("gaps: longest {max:.1} ms, median {med:.1} ms; drawing median {:.2} ms", median(&mut self.draws)));
            c.check(self.frames >= 120, format!("frames presented: {}", self.frames));
            c.check(max <= 33.0, format!("longest gap inside a move: {max:.1} ms (limit 33)"));
            c.check(self.redraws_idle == 0, format!("frames in the 10 s at rest: {}", self.redraws_idle));
            c.note("timer resolution: not raised".into());
            return None;
        }
        let sp = self.sp.as_mut().unwrap();
        if !self.moving {
            let (to, values) = if self.opening { (OPEN, GROW) } else { (CLOSED, SHRINK) };
            sp.iter_mut().enumerate().for_each(|(i, s)| s.retarget(to[i], values[i]));
            self.moving = true;
            self.last = None; // the pause between moves is not counted
        } else {
            let dt = now.duration_since(self.last.unwrap()).clamp(MS, 50 * MS).as_secs_f64();
            sp.iter_mut().for_each(|s| s.step(dt));
        }
        let t = Instant::now();
        let ok = self.draw(c);
        let draw = t.elapsed().as_secs_f64() * 1000.0;
        let gap = self.last.map(|l| now.duration_since(l).as_secs_f64() * 1000.0);
        gap.inspect(|g| self.gaps.push(*g));
        self.draws.push(draw);
        self.frames += 1;
        c.note(format!("frame {} {:.1} {} {draw:.2}{}", self.frames, c.ms(now), gap.map_or(String::new(), |g| format!("{g:.1}")), if ok { "" } else { " present FAILED" }));
        c.ok &= ok;
        self.last = Some(now);
        if self.sp.as_ref().unwrap().iter().all(|s| s.rest) {
            self.moving = false;
            self.opening = !self.opening;
            if self.frames >= 120 {
                self.idle_from = Some(now);
                c.note(format!("at rest after {} frames at {:.0} ms; watching 10 s", self.frames, c.ms(now)));
                return Some(now + Duration::from_secs(10));
            }
        }
        // The frame entry of motion.md M3: a 16 ms period from this frame (timer resolution not raised).
        Some(now + 16 * MS)
    }

    fn event(&mut self, _: &mut Ctx, _: WindowId, e: &WindowEvent) {
        if self.idle_from.is_some() && matches!(e, WindowEvent::RedrawRequested) {
            self.redraws_idle += 1; // a redraw the system asked for while at rest is drawn by nobody, but counted
        }
    }
}

// ---------------------------------------------------------------------------------------------
// P3: a click 1 px outside the hit rectangle reaches the probe below; a click on the rim reaches the notch.

#[derive(Default)]
struct P3 {
    probe: Option<Win>,
    notch: Option<Win>,
    rect: (i32, i32, i32, i32), // hit rectangle on the screen: left, top, right, bottom (exclusive)
    step: u32,
    next: Option<Instant>,
    probe_presses: u32,
    notch_presses: u32,
}

impl Piece for P3 {
    fn start(&mut self, c: &mut Ctx, el: &ActiveEventLoop) {
        let sw = c.screen.0 as f64 / c.scale;
        let mut probe = Win::open(el, c, "Holm prototype P3 probe", (760.0, 200.0), ((sw - 760.0) / 2.0, 0.0), false, true);
        probe.fill(0xFFFFFFFF); // a white window, as the rim check asks
        let mut n = Win::open(el, c, "Holm prototype P3", (560.0, 80.0), ((sw - 560.0) / 2.0, 0.0), true, true);
        let s = c.scale as f32;
        // The hit rectangle is painted with alpha 1 (overlay-window.md conflict 2), the shape over it.
        // shortcut: drawn in Classic black, not design Paper; the rim pixel is alpha 1 black either way.
        let hit = (c.px(205.0), 0, c.px(150.0), c.px(30.0));
        c.p.begin(n.size.0, n.size.1);
        c.p.fill_path(&rounded(hit.0 as f32, 0.0, hit.2 as f32, hit.3 as f32, 0.0), &Brush::Solid([0, 0, 0, 1]));
        c.p.fill_path(&notch(205.0, 150.0, 30.0, 15.0, 10.0, s), &Brush::Solid(argb(paint::CLASSIC.fill)));
        let px = c.p.finish().to_vec();
        let shown = n.show(&px) && n.pres.set_input_rect((hit.0 as i32, 0, hit.2, hit.3));
        n.pres.reassert_kinds();
        c.check(shown, "notch presented with its input rectangle".into());
        let (x, y) = n.screen_pos();
        self.rect = (x + hit.0 as i32, y, x + (hit.0 + hit.2) as i32, y + hit.3 as i32);
        c.note(format!("hit rectangle on screen: {:?}", self.rect));
        (self.probe, self.notch) = (Some(probe), Some(n));
    }

    fn tick(&mut self, c: &mut Ctx, _: &ActiveEventLoop, now: Instant) -> Option<Instant> {
        let next = *self.next.get_or_insert(now + Duration::from_secs(1));
        if now < next {
            return Some(next);
        }
        let (l, t, r, b) = self.rect;
        let s = c.scale;
        match self.step {
            0 => {
                // 1 px right of the rectangle, below the ear (ear 10 px), so only the probe is there.
                let (x, y) = (r, t + (20.0 * s) as i32);
                c.note(format!("click outside at {x},{y}"));
                inject::click(x, y);
            }
            1 => {
                c.check(self.probe_presses == 1 && self.notch_presses == 0, format!("outside click: probe {} notch {}", self.probe_presses, self.notch_presses));
                // The rim: inside the rectangle, outside the round bottom-left corner of radius 15.
                let (x, y) = (l + 1, b - 2);
                c.note(format!("click on the rim at {x},{y}"));
                inject::click(x, y);
            }
            2 => {
                c.check(self.notch_presses == 1, format!("rim click: notch {} probe {}", self.notch_presses, self.probe_presses));
                // Exclusion off on both, so the capture sees the white probe and the rim over it.
                [&self.notch, &self.probe].iter().flat_map(|w| w.as_ref()).for_each(|w| inject::capture_exclusion(&w.w, false));
            }
            _ => {
                #[cfg(windows)]
                {
                    // Exclusion off: the alpha 1 rim over the white probe against the probe alone.
                    let (rim, white) = (inject::pixel(l + 1, b - 2), inject::pixel(l - (30.0 * s) as i32, b - 2));
                    let d = (0..3).map(|i| rim[i].abs_diff(white[i])).max().unwrap();
                    c.check(d <= 1 && white.iter().all(|v| *v >= 250), format!("rim in a capture (probe must read white): {rim:?} against {white:?}, difference {d} (limit 1)"));
                }
                return None;
            }
        }
        self.step += 1;
        self.next = Some(now + 600 * MS);
        self.next
    }

    fn event(&mut self, c: &mut Ctx, id: WindowId, e: &WindowEvent) {
        if let WindowEvent::MouseInput { state: ElementState::Pressed, .. } = e {
            let probe = self.probe.as_ref().is_some_and(|w| w.w.id() == id);
            if probe { self.probe_presses += 1 } else { self.notch_presses += 1 }
            c.note(format!("button press on {}", if probe { "probe" } else { "notch" }));
        }
    }
}

// ---------------------------------------------------------------------------------------------
// P6: one GIF, frames at their own times; none while hidden, minimized or covered; dropped at close.

const GIF: &[u8] = include_bytes!("../../../fixtures/test.gif");
// Phases: shown 3 s, hidden 5 s, shown 3 s, minimized (Windows) or covered (Linux) 5 s, shown 3 s, closed.
const PHASES: [(&str, u64); 6] = [("shown", 3), ("hidden", 5), ("shown", 3), (if cfg!(windows) { "minimized" } else { "covered" }, 5), ("shown", 3), ("closed", 0)];

#[derive(Default)]
struct P6 {
    win: Option<Win>,
    cover: Option<Win>,
    frames: Vec<Vec<u8>>,
    starts: Vec<u64>, // ms from the loop start at which each frame begins
    total: u64,
    gif_t0: Option<Instant>,
    phase: usize,
    phase_at: Option<Instant>,
    hidden: bool,
    occluded: bool,
    shown: Option<(usize, u64)>, // (frame, loop) last drawn
    late_max: f64,
    drawn: u32,
    drawn_bad: u32,
}

fn decode_gif() -> Result<(Vec<Vec<u8>>, Vec<u64>), gif::DecodingError> {
    let mut d = gif::DecodeOptions::new();
    d.set_color_output(gif::ColorOutput::RGBA);
    let mut g = d.read_info(GIF)?;
    let (w, h) = (g.width() as usize, g.height() as usize);
    let mut canvas = vec![0u8; w * h * 4];
    let (mut frames, mut delays) = (Vec::new(), Vec::new());
    while let Some(f) = g.read_next_frame()? {
        // shortcut: frames are laid over the last one; disposal methods are ignored (the test GIF has full frames).
        for row in 0..f.height as usize {
            for col in 0..f.width as usize {
                let (src, dst) = ((row * f.width as usize + col) * 4, ((f.top as usize + row) * w + f.left as usize + col) * 4);
                if f.buffer[src + 3] != 0 {
                    canvas[dst..dst + 4].copy_from_slice(&f.buffer[src..src + 4]);
                }
            }
        }
        frames.push(canvas.clone()); // opaque GIF pixels: premultiplied equals straight
        delays.push(f.delay as u64 * 10);
    }
    Ok((frames, delays))
}

impl Piece for P6 {
    fn start(&mut self, c: &mut Ctx, el: &ActiveEventLoop) {
        match decode_gif() {
            Ok((frames, delays)) => {
                c.note(format!("decoded frames: {}", frames.len()));
                self.starts = delays.iter().scan(0, |t, d| { let s = *t; *t += d; Some(s) }).collect();
                self.total = delays.iter().sum();
                self.frames = frames;
            }
            Err(e) => c.check(false, format!("gif: {e}")),
        }
        // shortcut: a 480 x 360 window of its own stands in for the window of P4.
        self.win = Some(Win::open(el, c, "Holm prototype P6", (480.0, 360.0), (100.0, 100.0), false, true));
        c.note("frame: index time_ms late_ms".into());
    }

    fn tick(&mut self, c: &mut Ctx, el: &ActiveEventLoop, now: Instant) -> Option<Instant> {
        if self.total == 0 {
            return None;
        }
        let phase_at = *self.phase_at.get_or_insert(now);
        let t0 = *self.gif_t0.get_or_insert(now);
        if now >= phase_at + Duration::from_secs(PHASES[self.phase].1) {
            self.phase += 1;
            self.phase_at = Some(now);
            let name = PHASES[self.phase].0;
            c.note(format!("{:.0} {name}", c.ms(now)));
            let win = self.win.as_mut().unwrap();
            match name {
                "hidden" => {
                    win.w.set_visible(false);
                    self.hidden = true;
                }
                "minimized" => win.w.set_minimized(true),
                "covered" => {
                    let mut cover = Win::open(el, c, "Holm prototype P6 cover", (480.0, 360.0), (100.0, 100.0), false, true);
                    cover.fill(0xFF808080);
                    self.cover = Some(cover);
                }
                "shown" => {
                    win.w.set_visible(true);
                    win.w.set_minimized(false);
                    self.cover = None;
                    self.hidden = false;
                }
                _ => {
                    let n = self.frames.len();
                    self.frames = Vec::new();
                    c.note(format!("decoded frames dropped at close: {n}"));
                    self.win = None;
                    c.check(self.drawn > 0, format!("frames drawn: {}", self.drawn));
                    c.check(self.late_max <= 16.0, format!("latest frame: {:.1} ms (limit 16)", self.late_max));
                    c.check(self.drawn_bad == 0, format!("frames drawn while hidden, minimized or covered: {}", self.drawn_bad));
                    c.check(n == 30, format!("dropped {n} of 30"));
                    return None;
                }
            }
        }
        let el_ms = now.duration_since(t0).as_millis() as u64;
        let (lp, pos) = (el_ms / self.total, el_ms % self.total);
        let idx = self.starts.iter().rposition(|s| *s <= pos).unwrap_or(0);
        let due = t0 + Duration::from_millis(lp * self.total + self.starts[idx]);
        let win = self.win.as_mut().unwrap();
        let away = self.hidden || win.w.is_minimized() == Some(true) || self.occluded;
        if !away && self.shown != Some((idx, lp)) {
            let late = now.duration_since(due).as_secs_f64() * 1000.0;
            let (s, w, h) = (c.scale as f32, win.size.0, win.size.1);
            c.p.begin(w, h);
            c.p.picture(&Picture { width: 320, height: 240, pixels: &self.frames[idx] }, 0.0, 0.0, 480.0 * s, 360.0 * s);
            let px = c.p.finish().to_vec();
            win.show(&px);
            self.drawn += 1;
            let bad = PHASES[self.phase].0 != "shown" && now > phase_at + 300 * MS; // 300 ms for the system to report the change
            self.drawn_bad += bad as u32;
            // shortcut: frames in the first 300 ms after the window comes back (the restore animation) are logged,
            // not held to 16 ms; drop this grace if a hand check shows late frames there.
            let settling = self.phase > 0 && now < phase_at + 300 * MS;
            if !settling {
                self.late_max = self.late_max.max(late);
            }
            c.note(format!("frame {idx} {:.0} {late:.1}{}", c.ms(now), if bad { " DRAWN WHILE AWAY" } else if settling { " (coming back)" } else { "" }));
            self.shown = Some((idx, lp));
        }
        let next_frame = t0 + Duration::from_millis(lp * self.total + self.starts.get(idx + 1).copied().unwrap_or(self.total));
        Some(next_frame.min(phase_at + Duration::from_secs(PHASES[self.phase].1)))
    }

    fn event(&mut self, c: &mut Ctx, id: WindowId, e: &WindowEvent) {
        if let WindowEvent::Occluded(o) = e {
            if self.win.as_ref().is_some_and(|w| w.w.id() == id) {
                self.occluded = *o;
                c.note(format!("{:.0} occluded: {o}", c.ms(Instant::now())));
            }
        }
    }
}

// ---------------------------------------------------------------------------------------------
// P7: 200 bubbles that scroll; only bubbles in view are laid out and drawn; one changed bubble
// redraws only its rectangle.

const BUBBLES: &str = include_str!("../../../fixtures/bubbles.txt");
const VIEW: (f32, f32) = (980.0, 740.0);

#[derive(Clone, Copy, Debug)]
enum Act {
    Wheel(f32),
    Key(NamedKey),
    Change,
}
const SCRIPT: [Act; 9] = [
    Act::Wheel(3.0),
    Act::Key(NamedKey::ArrowDown),
    Act::Key(NamedKey::PageDown),
    Act::Change,
    Act::Key(NamedKey::End),
    Act::Key(NamedKey::ArrowUp),
    Act::Key(NamedKey::PageUp),
    Act::Key(NamedKey::Home),
    Act::Wheel(-1.0),
];

#[derive(Default)]
struct P7 {
    win: Option<Win>,
    texts: Vec<String>,
    heights: Vec<Option<f32>>,
    scroll: f32,
    step: usize,
    next: Option<Instant>,
    buf: Vec<u32>,
    /// Job M5: Some(false) redraws only the old and new boxes of the flakes, Some(true) everything.
    snow: Option<bool>,
    snow_t0: Option<Instant>,
    flakes: Vec<[f32; 5]>,                // x, y, speed, phase, size (winter-and-verity.md W6)
    boxes: Vec<(f32, f32, f32, f32)>,     // where the flakes were drawn last, logical px
    scene: Vec<(parley::Layout<()>, (f32, f32, f32, f32), u32)>, // bubbles in view: layout, box, fill
    a11y: Option<accesskit_winit::Adapter>,
}

const FLAKES: usize = 44;

/// The screen reader tree of step 5 (shell code): the window, the text field `Test` of P4 and all
/// 200 bubbles of P7 as list items, in view or not.
fn a11y_tree(texts: &[String]) -> accesskit::TreeUpdate {
    use accesskit::{Node, NodeId, Role, Tree, TreeUpdate};
    let mut win = Node::new(Role::Window);
    win.set_label("Holm prototype P7");
    win.set_children(vec![NodeId(1), NodeId(2)]);
    // shortcut: P4 is not built, so its field stands here with a fixed value; it moves to P4's window with P4.
    let mut field = Node::new(Role::TextInput);
    field.set_label("Test");
    field.set_value("Grüße, 日本語, مرحبا");
    let mut list = Node::new(Role::List);
    list.set_label("Bubbles");
    list.set_children((0..texts.len()).map(|i| NodeId(3 + i as u64)).collect::<Vec<_>>());
    let mut nodes = vec![(NodeId(0), win), (NodeId(1), field), (NodeId(2), list)];
    for (i, t) in texts.iter().enumerate() {
        let mut n = Node::new(Role::ListItem);
        n.set_label(t.as_str());
        nodes.push((NodeId(3 + i as u64), n));
    }
    TreeUpdate { nodes, tree: Some(Tree::new(NodeId(0))), focus: NodeId(1) }
}

struct InitialTree(Option<accesskit::TreeUpdate>);
impl accesskit::ActivationHandler for InitialTree {
    fn request_initial_tree(&mut self) -> Option<accesskit::TreeUpdate> {
        self.0.take() // the tree never changes in the prototype, so it is sent once
    }
}
struct NoActions;
impl accesskit::ActionHandler for NoActions {
    fn do_action(&mut self, _: accesskit::ActionRequest) {}
}
impl accesskit::DeactivationHandler for NoActions {
    fn deactivate_accessibility(&mut self) {}
}

/// A path of several shapes in one (filled nonzero: their union).
fn union(parts: impl Iterator<Item = Shape>) -> Shape {
    Shape(parts.flat_map(|p| p.0).collect::<Vec<Seg>>())
}

impl P7 {
    fn height_of(&self, i: usize) -> f32 {
        // shortcut: a bubble not yet seen counts as an estimate from its length (Inter 13 px, about 7 px a
        // character); positions below it shift once it is laid out. Cache real heights from layout if they jump.
        self.heights[i].unwrap_or_else(|| ((self.texts[i].chars().count() as f32 * 7.0 / 360.0).ceil().max(1.0)) * 16.0 + 12.0)
    }
    fn total(&self) -> f32 {
        (0..self.texts.len()).map(|i| self.height_of(i) + 6.0).sum::<f32>() + 6.0
    }
    /// Lays out and draws the bubbles in view (only `only` if given). Returns (laid out, drawn, rectangle of `only`).
    fn draw(&mut self, c: &mut Ctx, only: Option<usize>) -> (usize, usize, (f32, f32, f32, f32)) {
        let s = c.scale as f32;
        let (mut y, mut laid, mut drawn, mut rect) = (6.0 - self.scroll, 0, 0, (0.0, 0.0, 0.0, 0.0));
        for i in 0..self.texts.len() {
            let est = self.height_of(i);
            if y > VIEW.1 {
                break;
            }
            if y + est < 0.0 || only.is_some_and(|o| o != i) {
                y += est + 6.0;
                continue;
            }
            let l = c.text.layout(&self.texts[i], 13.0, 400.0, s, Some(360.0));
            laid += 1;
            let (bw, bh) = (l.width() / s + 20.0, l.height() / s + 12.0);
            self.heights[i] = Some(bh);
            let bx = if i % 2 == 0 { 12.0 } else { VIEW.0 - 12.0 - bw };
            let fill = Brush::Solid(argb(if i % 2 == 0 { 0x14FFFFFF } else { 0xFF0A84FF }));
            c.p.fill_path(&rounded(bx * s, y * s, bw * s, bh * s, 14.0 * s), &fill);
            draw_text(&mut c.p, &l, (bx + 10.0) * s, (y + 6.0) * s, &Brush::Solid(argb(0xFFFFFFFF)));
            drawn += 1;
            rect = (bx, y, bw, bh);
            y += bh + 6.0;
        }
        (laid, drawn, rect)
    }
    /// M5: one snow frame at `now`. Flakes are behind the bubbles (W6); the bubbles' layouts are kept.
    /// Flakes only: just the flakes' old and new boxes are drawn and sent.
    fn snow_frame(&mut self, c: &mut Ctx, now: Instant) {
        let (s, all) = (c.scale as f32, self.snow == Some(true));
        let t = now.duration_since(*self.snow_t0.get_or_insert(now)).as_secs_f32();
        let (w, h) = (VIEW.0, VIEW.1);
        // shortcut: every flake is a dot of radius `size`; the crystals of W6 (three lines) are left out.
        let at: Vec<(f32, f32, f32)> = self.flakes.iter().map(|&[x, y, speed, phase, size]| {
            let left = 18.0 + x * (w - 36.0) + (phase + speed * t / 28.0).sin() * (3.0 + 3.0 * size);
            let top = (y + speed * t / (h + 8.0)).fract() * (h + 8.0) - 4.0;
            (left, top, size)
        }).collect();
        let new: Vec<_> = at.iter().map(|&(x, y, r)| (x - r - 1.0, y - r - 1.0, 2.0 * r + 2.0, 2.0 * r + 2.0)).collect();
        let (pw, ph) = self.win.as_ref().unwrap().size;
        if all {
            c.p.begin(pw, ph);
            Self::paint_snow(c, &self.scene, &at, (0.0, 0.0), (pw, ph));
            self.buf.copy_from_slice(c.p.finish());
            self.win.as_mut().unwrap().show(&self.buf);
        } else {
            // Each flake's old and new box together, or apart when that is too large (it wrapped to the top,
            // or the frame was late), drawn in an `f` x `f` frame so the painter keeps its surface.
            let f = (8.0 * s).ceil() as u32 + 2;
            let dev = |(x, y, bw, bh): (f32, f32, f32, f32)| {
                let (x0, y0) = (((x * s).floor().max(0.0) as u32).min(pw), ((y * s).floor().max(0.0) as u32).min(ph));
                let (x1, y1) = ((((x + bw) * s).ceil().max(0.0) as u32).min(pw), (((y + bh) * s).ceil().max(0.0) as u32).min(ph));
                (x0, y0, x1, y1)
            };
            let old = if self.boxes.is_empty() { &new } else { &self.boxes };
            let mut rects = Vec::with_capacity(2 * new.len());
            for (&o, &n) in old.iter().zip(&new) {
                let ((a0, b0, a1, b1), (c0, d0, c1, d1)) = (dev(o), dev(n));
                let u = (a0.min(c0), b0.min(d0), a1.max(c1), b1.max(d1));
                if u.2 - u.0 <= f && u.3 - u.1 <= f {
                    rects.push(u);
                } else {
                    rects.extend([(a0, b0, a1, b1), (c0, d0, c1, d1)]);
                }
            }
            rects.retain(|r| r.2 > r.0 && r.3 > r.1);
            for &(x0, y0, x1, y1) in &rects {
                c.p.begin(f, f);
                Self::paint_snow(c, &self.scene, &at, (x0 as f32, y0 as f32), (f, f));
                let fresh = c.p.finish();
                for row in 0..y1 - y0 {
                    let a = ((y0 + row) * pw + x0) as usize;
                    self.buf[a..a + (x1 - x0) as usize].copy_from_slice(&fresh[(row * f) as usize..][..(x1 - x0) as usize]);
                }
            }
            let rects: Vec<_> = rects.iter().map(|&(x0, y0, x1, y1)| (x0, y0, x1 - x0, y1 - y0)).collect();
            self.win.as_mut().unwrap().pres.present_rects(&self.buf, pw, ph, &rects);
        }
        self.boxes = new;
    }
    /// Draws the snow scene seen from device pixel `o` into a frame of `size`: background, flakes, bubbles
    /// (only those that reach into the frame).
    fn paint_snow(c: &mut Ctx, scene: &[(parley::Layout<()>, (f32, f32, f32, f32), u32)], at: &[(f32, f32, f32)], o: (f32, f32), size: (u32, u32)) {
        let s = c.scale as f32;
        let (fw, fh) = (size.0 as f32, size.1 as f32);
        let meets = |x: f32, y: f32, w: f32, h: f32| x - o.0 < fw && x + w - o.0 > 0.0 && y - o.1 < fh && y + h - o.1 > 0.0;
        c.p.fill_path(&rounded(0.0, 0.0, fw, fh, 0.0), &Brush::Solid(argb(paint::CLASSIC.fill)));
        let dots = at.iter().map(|&(x, y, r)| ((x - r) * s, (y - r) * s, 2.0 * r * s)).filter(|&(x, y, d)| meets(x - 1.0, y - 1.0, d + 2.0, d + 2.0));
        c.p.fill_path(&union(dots.map(|(x, y, d)| rounded(x - o.0, y - o.1, d, d, d / 2.0))), &Brush::Solid(argb(0xCCFFFFFF)));
        for (l, (bx, by, bw, bh), fill) in scene {
            if !meets(bx * s, by * s, bw * s, bh * s) {
                continue;
            }
            c.p.fill_path(&rounded(bx * s - o.0, by * s - o.1, bw * s, bh * s, 14.0 * s), &Brush::Solid(argb(*fill)));
            // Only the glyphs that reach into the frame (a glyph stays within one font size of its origin).
            let (x, y) = ((bx + 10.0) * s - o.0, (by + 6.0) * s - o.1);
            for line in l.lines() {
                for item in line.items() {
                    if let parley::PositionedLayoutItem::GlyphRun(gr) = item {
                        let (font, size) = (gr.run().font().data.data(), gr.run().font_size());
                        let glyphs: Vec<Glyph> = gr.positioned_glyphs().map(|g| Glyph { id: g.id, x: x + g.x, y: y + g.y })
                            .filter(|g| g.x > -size && g.x < fw + size && g.y > -size && g.y < fh + size).collect();
                        if !glyphs.is_empty() {
                            c.p.glyphs(font, size, &glyphs, &Brush::Solid(argb(0xFFFFFFFF)));
                        }
                    }
                }
            }
        }
    }
    fn frame(&mut self, c: &mut Ctx, what: String) {
        let (w, h) = self.win.as_ref().unwrap().size;
        c.p.begin(w, h);
        c.p.fill_path(&rounded(0.0, 0.0, w as f32, h as f32, 0.0), &Brush::Solid(argb(paint::CLASSIC.fill)));
        let (laid, drawn, _) = self.draw(c, None);
        self.buf = c.p.finish().to_vec();
        let ok = self.win.as_mut().unwrap().show(&self.buf.clone());
        c.check(ok && laid == drawn && laid < self.texts.len(), format!("{what}: scroll {:.0}, bubbles laid out {laid}, drawn {drawn} of {}", self.scroll, self.texts.len()));
    }
    fn act(&mut self, c: &mut Ctx, a: Act) {
        let page = VIEW.1 - 50.0;
        let max = (self.total() - VIEW.1).max(0.0);
        self.scroll = match a {
            Act::Wheel(n) => self.scroll + n * 50.0,
            Act::Key(NamedKey::ArrowDown) => self.scroll + 50.0,
            Act::Key(NamedKey::ArrowUp) => self.scroll - 50.0,
            Act::Key(NamedKey::PageDown) => self.scroll + page,
            Act::Key(NamedKey::PageUp) => self.scroll - page,
            Act::Key(NamedKey::Home) => 0.0,
            Act::Key(NamedKey::End) => max,
            Act::Key(_) => return,
            Act::Change => return self.change(c),
        }
        .clamp(0.0, max);
        self.frame(c, format!("{a:?}"));
    }
    /// One bubble in view gets a new text of the same length; only its rectangle is drawn again.
    fn change(&mut self, c: &mut Ctx) {
        let s = c.scale as f32;
        let mut y = 6.0 - self.scroll;
        let mut i = 0;
        while y < 0.0 {
            y += self.height_of(i) + 6.0;
            i += 1;
        }
        let before = self.heights[i];
        let mut t: Vec<char> = self.texts[i].chars().collect();
        let last = t.len() - 1;
        t[last] = if t[last] == 'x' { 'y' } else { 'x' };
        self.texts[i] = t.into_iter().collect();
        let (w, h) = self.win.as_ref().unwrap().size;
        c.p.begin(w, h);
        // Lay out first to learn the rectangle, then clear and draw it under a clip.
        let (_, _, (bx, by, bw, bh)) = self.draw(c, Some(i));
        c.p.begin(w, h);
        let r = rounded(bx * s, by * s, bw * s, bh * s, 0.0);
        c.p.push_clip(&r);
        c.p.fill_path(&r, &Brush::Solid(argb(paint::CLASSIC.fill)));
        let (laid, drawn, _) = self.draw(c, Some(i));
        c.p.pop_clip();
        let fresh = c.p.finish().to_vec();
        let (x0, y0) = (((bx * s).floor().max(0.0)) as u32, ((by * s).floor().max(0.0)) as u32);
        let (x1, y1) = ((((bx + bw) * s).ceil() as u32).min(w), (((by + bh) * s).ceil() as u32).min(h));
        for row in y0..y1 {
            let a = (row * w + x0) as usize..(row * w + x1) as usize;
            self.buf[a.clone()].copy_from_slice(&fresh[a]);
        }
        // shortcut: the presenter still sends the whole buffer; a damaged-rectangle present comes with M5.
        let ok = self.win.as_mut().unwrap().show(&self.buf.clone());
        let same = before == self.heights[i];
        c.check(ok && same && laid == 1 && drawn == 1, format!("text of bubble {i} changed, height same: {same}; rectangles redrawn: 1 ({x0} {y0} {} {}), bubbles laid out {laid}", x1 - x0, y1 - y0));
    }
}

impl Piece for P7 {
    fn start(&mut self, c: &mut Ctx, el: &ActiveEventLoop) {
        self.texts = BUBBLES.lines().map(String::from).collect();
        self.heights = vec![None; self.texts.len()];
        let win = Win::open(el, c, "Holm prototype P7", (VIEW.0 as f64, VIEW.1 as f64), (40.0, 40.0), false, false);
        let tree = a11y_tree(&self.texts);
        c.note(format!("screen reader nodes: {} (window, field Test, list, {} bubbles)", tree.nodes.len(), self.texts.len()));
        self.a11y = Some(accesskit_winit::Adapter::with_direct_handlers(el, &win.w, InitialTree(Some(tree)), NoActions, NoActions));
        let mut win = win;
        win.w.set_visible(true);
        // Windows refused UpdateLayeredWindow on a window made layered while hidden: take the presenter again.
        #[cfg(windows)]
        {
            win.pres = Win::presenter(&win.w);
        }
        self.win = Some(win);
        self.frame(c, "first picture".into());
        if self.snow.is_some() {
            // Flakes made once per run (W6), here from a fixed seed so every run draws the same snow.
            let mut seed = 0x2545_F491_u32;
            let mut rnd = || { seed ^= seed << 13; seed ^= seed >> 17; seed ^= seed << 5; seed as f32 / u32::MAX as f32 };
            self.flakes = (0..FLAKES).map(|i| [(i as f32 + rnd()) / FLAKES as f32, rnd(), 14.0 + 19.0 * rnd(), std::f32::consts::TAU * rnd(), 0.7 + 1.15 * rnd()]).collect();
            // The bubbles in view at scroll 0, laid out once.
            let s = c.scale as f32;
            let mut y = 6.0;
            for (i, t) in self.texts.iter().enumerate() {
                if y > VIEW.1 {
                    break;
                }
                let l = c.text.layout(t, 13.0, 400.0, s, Some(360.0));
                let (bw, bh) = (l.width() / s + 20.0, l.height() / s + 12.0);
                let bx = if i % 2 == 0 { 12.0 } else { VIEW.0 - 12.0 - bw };
                self.scene.push((l, (bx, y, bw, bh), if i % 2 == 0 { 0x14FFFFFF } else { 0xFF0A84FF }));
                y += bh + 6.0;
            }
            c.note(format!("snow: {FLAKES} flakes every 33 ms, redrawing {}", if self.snow == Some(true) { "everything" } else { "the flakes' old and new boxes" }));
        }
    }
    fn tick(&mut self, c: &mut Ctx, _: &ActiveEventLoop, now: Instant) -> Option<Instant> {
        if self.snow.is_some() {
            // W12: armed every 33 ms; a late frame draws the flakes where they belong now, no catch-up.
            let next = self.next.map_or(now, |n| n.max(now - 33 * MS));
            if now < next {
                return Some(next);
            }
            self.snow_frame(c, now);
            self.next = Some(next + 33 * MS);
            return self.next;
        }
        let next = *self.next.get_or_insert(now + 300 * MS);
        if now < next {
            return Some(next);
        }
        let Some(a) = SCRIPT.get(self.step) else { return None };
        self.act(c, *a);
        self.step += 1;
        self.next = Some(now + 300 * MS);
        self.next
    }
    fn event(&mut self, c: &mut Ctx, _: WindowId, e: &WindowEvent) {
        if let (Some(a), Some(w)) = (self.a11y.as_mut(), self.win.as_ref()) {
            a.process_event(&w.w, e);
        }
        if self.snow.is_some() {
            return; // M5 stands still
        }
        // Real wheel and keys take the same path as the script.
        match e {
            WindowEvent::MouseWheel { delta: MouseScrollDelta::LineDelta(_, y), .. } => self.act(c, Act::Wheel(-y)),
            WindowEvent::KeyboardInput { event, .. } if event.state == ElementState::Pressed => {
                if let Key::Named(k) = event.logical_key {
                    self.act(c, Act::Key(k));
                }
            }
            _ => {}
        }
    }
}

// ---------------------------------------------------------------------------------------------
// M7, giving memory back (prototype.md C; UPD-015, WIN-008, LNX-006): at rest, then the notch opens
// and closes (P2), the GIF window (P6) and the bubble window (P7) open and close; memory is read by the
// process itself. `m7-giveback` gives memory back 6 s after start, after the notch rests and 5 s after
// the windows closed; `m7` never does.

/// Working set (Windows) or resident memory (Linux) of this process, in MiB.
fn memory_mb() -> f64 {
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
        use windows_sys::Win32::System::Threading::GetCurrentProcess;
        let mut m: PROCESS_MEMORY_COUNTERS = std::mem::zeroed();
        m.cb = std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
        K32GetProcessMemoryInfo(GetCurrentProcess(), &mut m, m.cb);
        m.WorkingSetSize as f64 / 1048576.0
    }
    #[cfg(target_os = "linux")]
    {
        let s = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
        let kb = s.lines().find_map(|l| l.strip_prefix("VmRSS:")).and_then(|v| v.trim().trim_end_matches("kB").trim().parse::<f64>().ok());
        kb.unwrap_or(0.0) / 1024.0
    }
}

/// The remedy itself: hand the pages back to the system (WIN-008) or free malloc's unused heap (LNX-006).
pub fn give_back() -> bool {
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::System::Threading::{GetCurrentProcess, SetProcessWorkingSetSize};
        SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX) != 0
    }
    #[cfg(target_os = "linux")]
    {
        unsafe extern "C" {
            fn malloc_trim(pad: usize) -> i32; // glibc
        }
        unsafe { malloc_trim(0) };
        true
    }
}

struct M7 {
    on: bool,
    step: usize,
    at: Option<Instant>,
    sub: Option<Box<dyn Piece>>,
}

impl M7 {
    fn new(on: bool) -> Self {
        M7 { on, step: 0, at: None, sub: None }
    }
    fn read(&self, c: &mut Ctx, what: &str) {
        c.note(format!("memory {what}: {:.2} MiB", memory_mb()));
    }
    fn trim(&self, c: &mut Ctx, why: &str) {
        if self.on {
            let ok = give_back();
            c.check(ok, format!("gave memory back {why}"));
        }
    }
}

impl Piece for M7 {
    fn start(&mut self, c: &mut Ctx, _: &ActiveEventLoop) {
        c.note(format!("giving memory back: {}", if self.on { "on" } else { "off" }));
        self.at = Some(c.t0 + Duration::from_secs(6));
    }
    fn tick(&mut self, c: &mut Ctx, el: &ActiveEventLoop, now: Instant) -> Option<Instant> {
        if let Some(sub) = self.sub.as_mut() {
            match sub.tick(c, el, now) {
                Some(at) => return Some(at),
                None => self.sub = None, // the piece's windows close here
            }
        }
        if let Some(at) = self.at.filter(|at| now < *at) {
            return Some(at);
        }
        let t0 = c.t0;
        let (sub, wait): (Option<Box<dyn Piece>>, Duration) = match self.step {
            0 => { self.trim(c, "6 s after start"); (None, (t0 + Duration::from_secs(25)).saturating_duration_since(now)) }
            1 => { self.read(c, "at rest (25 s)"); (Some(Box::new(P2::default())), Duration::ZERO) }
            // P2 ends 10 s after the notch came to rest (the doc's 6 s has passed).
            2 => { self.trim(c, "after the notch came to rest"); (Some(Box::new(P6::default())), Duration::ZERO) }
            // shortcut: GIF (P6) and bubbles (P7) open one after the other in two windows, not together in one
            3 => (Some(Box::new(P7::default())), Duration::ZERO),
            4 => { self.read(c, "when the windows closed"); (None, Duration::from_secs(5)) }
            5 => { self.trim(c, "5 s after the windows closed"); (None, Duration::from_secs(5)) }
            6 => { self.read(c, "10 s after closing"); (None, Duration::from_secs(50)) }
            _ => { self.read(c, "60 s after closing"); return None }
        };
        self.step += 1;
        self.at = Some(now + wait);
        if let Some(mut s) = sub {
            s.start(c, el);
            self.sub = Some(s);
            return Some(now);
        }
        self.at
    }
    fn event(&mut self, c: &mut Ctx, id: WindowId, e: &WindowEvent) {
        if let Some(s) = self.sub.as_mut() {
            s.event(c, id, e);
        }
    }
}

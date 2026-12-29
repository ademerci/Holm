//! The piece runs of prototype.md part A for candidate 1 (`paint-vello`): P2, P3, P6, P7. The shell
//! calls `run` for `--piece <name>`; each run ends by itself, writes `<name>.log` and returns 0 if its
//! pass line held, else 1.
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

use paint_vello::painter::{Brush, Picture};
use paint_vello::{Painter, Text, VelloPainter, argb, draw_text, notch, rounded};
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

pub const NAMES: [&str; 4] = ["p2", "p3", "p6", "p7"];
const MS: Duration = Duration::from_millis(1);

pub fn run(name: &str, log: Option<&Path>) -> i32 {
    let piece: Box<dyn Piece> = match name {
        "p2" => Box::new(P2::default()),
        "p3" => Box::new(P3::default()),
        "p6" => Box::new(P6::default()),
        _ => Box::new(P7::default()),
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
    p: VelloPainter,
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
    fn open(el: &ActiveEventLoop, c: &Ctx, title: &str, size: (f64, f64), at: (f64, f64), notch: bool) -> Win {
        let sz = PhysicalSize::new(c.px(size.0), c.px(size.1));
        let pos = PhysicalPosition::new(c.origin.0 + c.px(at.0) as i32, c.origin.1 + c.px(at.1) as i32);
        #[allow(unused_mut)]
        let mut a = Window::default_attributes()
            .with_title(title)
            .with_decorations(false)
            // Only the notch is see-through: X redirects ARGB windows, and a redirected cover would never occlude P6.
            .with_transparent(notch)
            .with_resizable(false)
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
        let pres = match w.window_handle().map(|h| h.as_raw()) {
            #[cfg(windows)]
            Ok(RawWindowHandle::Win32(h)) => present::Presenter::new(h.hwnd.get()),
            #[cfg(target_os = "linux")]
            Ok(RawWindowHandle::Xlib(h)) => present::Presenter::new(h.window as u32).expect("presenter"),
            #[cfg(target_os = "linux")]
            Ok(RawWindowHandle::Xcb(h)) => present::Presenter::new(h.window.get()).expect("presenter"),
            h => panic!("no presenter for {h:?}"),
        };
        Win { w, pres, size: (sz.width, sz.height) }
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
            log: vec![format!("system: {}", if cfg!(windows) { "Windows" } else { "Linux" }), format!("backend: {}", paint_vello::BACKEND), format!("scaling: {scale}")],
            ok: true,
            t0: Instant::now(),
            p: VelloPainter::default(),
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
        let s = c.scale as f32;
        let v: Vec<f32> = self.sp.as_ref().unwrap().iter().map(|sp| sp.value as f32).collect();
        let win = self.win.as_mut().unwrap();
        c.p.begin(win.size.0, win.size.1);
        let (w, h, r, e) = (v[0] * v[4], v[1] * v[4], v[2] * v[4], v[3] * v[4]);
        let left = (560.0 - w) / 2.0;
        let shape = notch(left, w, h, r, e, s);
        c.p.fill_path(&shape, &Brush::Solid(argb(paint_vello::CLASSIC.fill)));
        // shortcut: the row of eight icons is left out (the icon font is not in fixtures yet); add it with the font.
        c.p.push_clip(&shape);
        let l = c.text.layout("09:41", 40.0, 300.0, s, None);
        draw_text(&mut c.p, &l, (left + 22.0) * s, 20.0 * s, &Brush::Solid(argb(0xFFFFFFFF)));
        c.p.pop_clip();
        let px = c.p.finish().to_vec();
        win.show(&px)
    }
}

impl Piece for P2 {
    fn start(&mut self, c: &mut Ctx, el: &ActiveEventLoop) {
        let at = ((c.screen.0 as f64 / c.scale - 560.0) / 2.0, 0.0);
        self.win = Some(Win::open(el, c, "Holm prototype P2", (560.0, 310.0), at, true));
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
        let mut probe = Win::open(el, c, "Holm prototype P3 probe", (760.0, 200.0), ((sw - 760.0) / 2.0, 0.0), false);
        probe.fill(0xFFFFFFFF); // a white window, as the rim check asks
        let mut n = Win::open(el, c, "Holm prototype P3", (560.0, 80.0), ((sw - 560.0) / 2.0, 0.0), true);
        let s = c.scale as f32;
        // The hit rectangle is painted with alpha 1 (overlay-window.md conflict 2), the shape over it.
        // shortcut: drawn in Classic black, not design Paper; the rim pixel is alpha 1 black either way.
        let hit = (c.px(205.0), 0, c.px(150.0), c.px(30.0));
        c.p.begin(n.size.0, n.size.1);
        c.p.fill_path(&rounded(hit.0 as f32, 0.0, hit.2 as f32, hit.3 as f32, 0.0), &Brush::Solid([0, 0, 0, 1]));
        c.p.fill_path(&notch(205.0, 150.0, 30.0, 15.0, 10.0, s), &Brush::Solid(argb(paint_vello::CLASSIC.fill)));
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
        self.win = Some(Win::open(el, c, "Holm prototype P6", (480.0, 360.0), (100.0, 100.0), false));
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
                    let mut cover = Win::open(el, c, "Holm prototype P6 cover", (480.0, 360.0), (100.0, 100.0), false);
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
    fn frame(&mut self, c: &mut Ctx, what: String) {
        let (w, h) = self.win.as_ref().unwrap().size;
        c.p.begin(w, h);
        c.p.fill_path(&rounded(0.0, 0.0, w as f32, h as f32, 0.0), &Brush::Solid(argb(paint_vello::CLASSIC.fill)));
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
        c.p.fill_path(&r, &Brush::Solid(argb(paint_vello::CLASSIC.fill)));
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
        self.win = Some(Win::open(el, c, "Holm prototype P7", (VIEW.0 as f64, VIEW.1 as f64), (40.0, 40.0), false));
        self.frame(c, "first picture".into());
        // shortcut: the screen reader tree (all 200 as nodes) is not built here; it comes with the accesskit work of P4.
        c.note("screen reader nodes: not built".into());
    }
    fn tick(&mut self, c: &mut Ctx, _: &ActiveEventLoop, now: Instant) -> Option<Instant> {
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

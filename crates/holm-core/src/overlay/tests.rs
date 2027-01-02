//! Core tests of `overlay-window.md` *Tests* and the cells of its six state tables.

use super::*;
use crate::common::{Now, Ops, Out, Seed};
use crate::facts::AreaId;
use holm_base::msg::Wall;

struct H {
    s: State,
    ops: Ops,
    now: u64,
    eff: Vec<Effect>,
    facts: Vec<OverlayFact>,
    logs: Vec<&'static str>,
    timers: Vec<(TimerKey, Option<Due>)>,
}

fn scr(id: &str, x: i32, w: i32, h: i32, k: f64, primary: bool) -> Screen {
    Screen {
        id: ScreenId(id.into()),
        name: Some(id.into()),
        x,
        y: 0,
        width: w,
        height: h,
        work: Rect {
            x,
            y: 0,
            width: w,
            height: h - 40,
        },
        scaling: k,
        refresh_mhz: Some(60_000),
        primary,
    }
}

fn one() -> Vec<Screen> {
    vec![scr("A", 0, 1920, 1080, 1.0, true)]
}

fn open_shape() -> Shape {
    Shape {
        w: 520.0,
        h: 190.0,
        radius: 24.0,
        ear: 10.0,
        scale: 1.0,
        lean: 0.0,
    }
}

fn quit() -> SystemEvent {
    SystemEvent::Ending {
        reason: crate::common::EndReason::Quit,
    }
}

impl H {
    fn new() -> Self {
        H {
            s: State::default(),
            ops: Ops::default(),
            now: 0,
            eff: vec![],
            facts: vec![],
            logs: vec![],
            timers: vec![],
        }
    }

    fn go(&mut self, i: Input<'_, Event, TimerKey>) -> Vec<Effect> {
        let now = Now {
            mono: Mono(self.now),
            wall: Wall(self.now as i64),
        };
        let mut ctx = Ctx::new(AreaId::Overlay, now, Seed([1; 32]), &mut self.ops);
        self.s.handle(&mut ctx, i);
        let (e, t, f) = ctx.into_parts();
        let mut mine = vec![];
        for x in e {
            match x {
                Out::Own(x) => mine.push(x),
                Out::System(SystemEffect::Log(Log::Error { cause, .. })) => self.logs.push(cause),
                Out::System(_) => {}
            }
        }
        self.timers = t;
        self.facts = f
            .into_iter()
            .filter_map(|f| match f {
                Fact::Overlay(o) => Some(o),
                _ => None,
            })
            .collect();
        self.eff = mine.clone();
        mine
    }
    fn ev(&mut self, e: Event) -> Vec<Effect> {
        self.go(Input::Own(e))
    }
    fn sys(&mut self, e: SystemEvent) -> Vec<Effect> {
        self.go(Input::System(&e))
    }
    fn tick(&mut self, k: TimerKey) -> Vec<Effect> {
        self.go(Input::Timer(k))
    }
    fn i(&mut self, i: Intent) -> Vec<Effect> {
        self.ev(Event::Intent(i))
    }
    fn create_op(&self, w: WindowId) -> Option<OpId> {
        self.eff.iter().find_map(|e| match e {
            Effect::Create(op, x, _) if *x == w => Some(*op),
            _ => None,
        })
    }
    fn hotkey_op(&self) -> Option<OpId> {
        match &self.s.shortcut {
            Shortcut::Asking { op, .. } => Some(*op),
            _ => None,
        }
    }
    fn has(&self, f: &OverlayFact) -> bool {
        self.facts.contains(f)
    }
    fn peeks(&self) -> Vec<&Peek> {
        self.facts
            .iter()
            .filter_map(|f| match f {
                OverlayFact::Peek(p) => Some(p),
                _ => None,
            })
            .collect()
    }
    /// Started, screens, window ok, shortcut registered: `Shown`.
    fn shown() -> Self {
        Self::shown_with(Settings::default(), one())
    }
    fn shown_with(st: Settings, screens: Vec<Screen>) -> Self {
        let mut h = H::new();
        h.ev(Event::Settings(st));
        h.sys(SystemEvent::Started);
        let op = h.create_op(WindowId::Notch).unwrap();
        let hk = h.hotkey_op();
        h.ev(Event::ScreensChanged(screens));
        h.ev(Event::WindowCreated(op, WindowId::Notch, Ok(())));
        if let Some(hk) = hk {
            h.ev(Event::HotKeyResult(hk, true));
        }
        assert_eq!(h.s.life, Life::Shown);
        h
    }
}

fn kinds(e: &[Effect]) -> Vec<&'static str> {
    e.iter()
        .map(|e| match e {
            Effect::WantFront => "WantFront",
            Effect::Create(..) => "Create",
            Effect::Activate(_) => "Activate",
            Effect::Destroy(_) => "Destroy",
            Effect::Show(_) => "Show",
            Effect::Hide(_) => "Hide",
            Effect::ReassertKinds(_) => "ReassertKinds",
            Effect::Place(..) => "Place",
            Effect::SetHitRect(..) => "SetHitRect",
            Effect::TakeKeyboard(..) => "TakeKeyboard",
            Effect::GiveKeyboard(_) => "GiveKeyboard",
            Effect::Raise(_) => "Raise",
            Effect::CheckFront => "CheckFront",
            Effect::WatchClicks(_) => "WatchClicks",
            Effect::GrabEscape(_) => "GrabEscape",
            Effect::RegisterHotKey(..) => "RegisterHotKey",
            Effect::UnregisterHotKey => "UnregisterHotKey",
            Effect::ExcludeFromCapture(..) => "ExcludeFromCapture",
            Effect::CloseMenu => "CloseMenu",
            Effect::NotchStartFailed { .. } => "NotchStartFailed",
            Effect::Set(_) => "Set",
            Effect::Frame(_) => "Frame",
            Effect::Fade { .. } => "Fade",
            Effect::Dialog(_) => "Dialog",
            Effect::Cards(_) => "Cards",
        })
        .collect()
}

// --- Window life ---

#[test]
fn start_creates_once_and_shows_with_the_first_picture() {
    let mut h = H::new();
    assert_eq!(
        kinds(&h.sys(SystemEvent::Started)),
        ["WantFront", "Create", "RegisterHotKey"]
    );
    let op = h.create_op(WindowId::Notch).unwrap();
    assert_eq!(h.s.life, Life::Creating);
    // Window first, screens later: nothing placed before the screens.
    assert!(
        h.ev(Event::WindowCreated(op, WindowId::Notch, Ok(())))
            .is_empty()
    );
    assert_eq!(h.s.life, Life::Creating);
    assert_eq!(
        kinds(&h.ev(Event::ScreensChanged(one()))),
        ["Place", "SetHitRect", "Frame", "Show"]
    );
    assert_eq!(h.s.life, Life::Shown);
    assert_eq!(h.s.window_no, 1);
}

#[test]
fn ovl_001_start_up_work_once() {
    let mut h = H::shown();
    h.ev(Event::Visibility(Vis::HiddenByChoice));
    h.tick(TimerKey::FadeOut);
    let e = h.ev(Event::Visibility(Vis::Shown));
    assert_eq!(kinds(&e), ["Show", "Fade"]);
    h.sys(SystemEvent::Started);
    assert!(h.eff.is_empty(), "no second Create or RegisterHotKey");
}

#[test]
fn ovl_001_raise_only_when_covered_and_no_menu() {
    let mut h = H::shown();
    h.ev(Event::Capability(Cap::Raise, Capability::Available));
    assert!(matches!(
        h.timers[..],
        [(
            TimerKey::FrontWindow,
            Some(Due::Every {
                period: 1500,
                tolerance: 0,
                ..
            })
        )]
    ));
    let front = |covers| Event::FrontWindow {
        fullscreen: false,
        covers_notch: covers,
        program: None,
        maximized: false,
        on_notch_display: true,
    };
    assert_eq!(kinds(&h.ev(front(true))), ["Raise"]);
    assert_eq!(
        kinds(&h.tick(TimerKey::FrontWindow)),
        ["Raise", "CheckFront"]
    );
    h.i(Intent::MenuOpened);
    assert_eq!(kinds(&h.tick(TimerKey::FrontWindow)), ["CheckFront"]);
    assert_eq!(kinds(&h.i(Intent::MenuClosed)), ["WatchClicks", "Raise"]);
    h.ev(front(false));
    for _ in 0..400 {
        assert_eq!(
            kinds(&h.tick(TimerKey::FrontWindow)),
            ["CheckFront"],
            "never raised when uncovered"
        );
    }
}

#[test]
fn ovl_001_box_not_shrunk_at_the_end_of_a_move() {
    let mut h = H::shown();
    let small = closed_shape();
    let big = open_shape();
    h.ev(Event::ShapeMoving {
        from: small,
        to: big,
    });
    h.ev(Event::ShapeAtRest(big));
    let open_box = h.s.frame_box.unwrap();
    h.ev(Event::ShapeMoving {
        from: big,
        to: small,
    });
    assert!(
        !h.eff.iter().any(|e| matches!(e, Effect::Place(..))),
        "the box of a shrinking move is the union"
    );
    h.ev(Event::ShapeAtRest(small));
    assert_eq!(h.s.frame_box.unwrap(), open_box);
    assert!(!h.eff.iter().any(|e| matches!(e, Effect::Place(..))));
    // A jump (a shape without a move) may shrink it.
    let tiny = Shape {
        w: 100.0,
        h: 20.0,
        ..small
    };
    h.ev(Event::ShapeAtRest(tiny));
    assert!(h.s.frame_box.unwrap().height < open_box.height);
}

#[test]
fn ovl_003_area_before_the_move_and_refused_area() {
    let mut h = H::shown();
    let e = h.ev(Event::ShapeMoving {
        from: closed_shape(),
        to: open_shape(),
    });
    assert_eq!(kinds(&e), ["Place", "SetHitRect", "Frame"]);
    let Effect::SetHitRect(op, _, r) = e[1] else {
        panic!()
    };
    // Same rectangle again: not sent; after a refusal it is.
    h.ev(Event::ShapeMoving {
        from: closed_shape(),
        to: open_shape(),
    });
    assert!(!kinds(&h.eff).contains(&"SetHitRect"));
    h.ev(Event::HitAreaSet(op, false));
    assert_eq!(h.logs, ["overlay.hit-area"]);
    let e = h.ev(Event::ShapeMoving {
        from: closed_shape(),
        to: open_shape(),
    });
    assert!(
        e.iter()
            .any(|x| matches!(x, Effect::SetHitRect(_, _, q) if *q == r))
    );
}

#[test]
fn ovl_005_unplug_and_replug() {
    let a = scr("A", 0, 1920, 1080, 1.0, true);
    let b = scr("B", 1920, 2560, 1440, 1.0, false);
    let st = Settings {
        monitor: Some("B".into()),
        ..Settings::default()
    };
    let mut h = H::shown_with(st, vec![a.clone(), b.clone()]);
    assert!(h.s.frame_box.unwrap().x >= 1920);
    h.ev(Event::ScreensChanged(vec![a.clone()]));
    assert!(h.s.frame_box.unwrap().x < 1920);
    h.ev(Event::ScreensChanged(vec![a, b]));
    assert!(h.s.frame_box.unwrap().x >= 1920);
    assert!(!kinds(&h.eff).contains(&"Set"), "Monitor never written");
}

#[test]
fn ovl_006_drag_to_the_right_end_survives_restart() {
    let mut h = H::shown();
    h.i(Intent::Pressed {
        x: 50.0,
        y: 2.0,
        desktop_x: 960.0,
    });
    assert!(h.has(&OverlayFact::DraggingPosition(true)));
    let e = h.i(Intent::DragMoved { desktop_x: 3000.0 });
    assert!(kinds(&e).contains(&"GrabEscape"));
    let e = h.i(Intent::Released);
    let wb = 560.0;
    let want = 1.0 - wb / (2.0 * 1920.0);
    let saved = e.iter().find_map(|x| match x {
        Effect::Set(SettingValue::Position(Some(f))) => Some(*f),
        _ => None,
    });
    assert!((saved.unwrap() - want).abs() < 1e-9, "{saved:?}");
    let h2 = H::shown_with(
        Settings {
            position: saved,
            ..Settings::default()
        },
        one(),
    );
    let bx = h2.s.frame_box.unwrap();
    assert_eq!(bx.x + bx.width, 1920);
}

#[test]
fn ovl_006_escape_puts_back_and_3px_is_a_click() {
    let mut h = H::shown();
    let start = h.s.frame_box.unwrap();
    h.i(Intent::Pressed {
        x: 50.0,
        y: 2.0,
        desktop_x: 960.0,
    });
    h.i(Intent::DragMoved { desktop_x: 1200.0 });
    assert_ne!(h.s.frame_box.unwrap(), start);
    let e = h.ev(Event::EscapePressed);
    assert!(!kinds(&e).contains(&"Set"));
    assert_eq!(h.s.frame_box.unwrap(), start);
    assert_eq!(h.s.drag, Drag::Idle);
    // 3 px: a click, nothing saved, no grab.
    h.i(Intent::Pressed {
        x: 50.0,
        y: 2.0,
        desktop_x: 960.0,
    });
    assert!(h.i(Intent::DragMoved { desktop_x: 963.0 }).is_empty());
    assert!(!kinds(&h.i(Intent::Released)).contains(&"Set"));
}

#[test]
fn a_drag_swallows_only_its_own_click() {
    let mut h = H::shown();
    h.i(Intent::Pressed {
        x: 50.0,
        y: 2.0,
        desktop_x: 960.0,
    });
    h.i(Intent::DragMoved { desktop_x: 1000.0 });
    assert!(h.s.swallow);
    h.i(Intent::PointerLost);
    h.i(Intent::Pressed {
        x: 50.0,
        y: 20.0,
        desktop_x: 960.0,
    });
    assert!(h.has(&OverlayFact::SwallowClick(false)));
    assert!(!h.s.swallow);
}

#[test]
fn drag_against_a_redraw_keeps_cx() {
    let mut h = H::shown();
    h.i(Intent::Pressed {
        x: 50.0,
        y: 2.0,
        desktop_x: 960.0,
    });
    h.i(Intent::DragMoved { desktop_x: 1100.0 });
    let cx = h.s.cx;
    h.ev(Event::Drawn(Shape {
        w: 600.0,
        h: 60.0,
        ..closed_shape()
    }));
    assert_eq!(h.s.cx, cx);
    let bx = h.s.frame_box.unwrap();
    assert!((bx.x as f64 + h.s.frame_sent.unwrap().notch_x - cx).abs() < 1e-9);
}

#[test]
fn grown_box_stays_on_the_display() {
    let mut h = H::shown_with(Settings::default(), vec![scr("A", 0, 400, 800, 1.0, true)]);
    h.ev(Event::Drawn(Shape {
        w: 900.0,
        h: 300.0,
        ..closed_shape()
    }));
    let bx = h.s.frame_box.unwrap();
    assert!(bx.x >= 0 && bx.x + bx.width <= 400, "{bx:?}");
}

#[test]
fn buffer_covers_kicks_and_shrinks_at_rest() {
    let mut h = H::shown();
    let rest = h.s.buffer;
    let pulse = Shape {
        w: 210.0,
        h: 36.0,
        ..closed_shape()
    };
    h.ev(Event::Drawn(pulse));
    let b = h.s.buffer;
    let bx = h.s.frame_box.unwrap();
    let nx = h.s.cx - bx.x as f64;
    let (frame, _) = placement::fit(&pulse, 1920.0);
    assert!(b.x as f64 <= nx - frame / 2.0 && (b.x + b.width) as f64 >= nx + frame / 2.0);
    assert!(b.height as f64 >= 36.0);
    h.ev(Event::ShapeAtRest(closed_shape()));
    assert_eq!(h.s.buffer, rest);
}

#[test]
fn window_lost_recreates_in_order_and_redraws() {
    let mut h = H::shown();
    h.ev(Event::ShareStarted);
    let e = h.ev(Event::WindowLost(WindowId::Notch));
    assert_eq!(kinds(&e), ["Destroy", "Create"]);
    assert_eq!(h.s.life, Life::Recreating);
    let op = h.create_op(WindowId::Notch).unwrap();
    let e = h.ev(Event::WindowCreated(op, WindowId::Notch, Ok(())));
    assert_eq!(
        kinds(&e),
        ["Place", "SetHitRect", "Frame", "ExcludeFromCapture", "Show"]
    );
    assert_eq!(h.s.window_no, 2, "recreated window is redrawn");
}

#[test]
fn present_failed_twice_within_60s_fails() {
    let mut h = H::shown();
    assert_eq!(
        kinds(&h.ev(Event::PresentFailed(WindowId::Notch))),
        ["Destroy", "Create"]
    );
    let op = h.create_op(WindowId::Notch).unwrap();
    h.ev(Event::WindowCreated(op, WindowId::Notch, Ok(())));
    h.now = 30_000;
    assert_eq!(
        kinds(&h.ev(Event::PresentFailed(WindowId::Notch))),
        ["Destroy"]
    );
    assert_eq!(h.s.life, Life::Failed);
    assert_eq!(h.logs, ["overlay.present"]);
    // Tried again at Resumed.
    assert_eq!(
        kinds(&h.sys(SystemEvent::Resumed { slept: true })),
        ["Create"]
    );
}

#[test]
fn start_failure_after_one_retry() {
    let mut h = H::new();
    h.sys(SystemEvent::Started);
    let op = h.create_op(WindowId::Notch).unwrap();
    h.ev(Event::WindowCreated(op, WindowId::Notch, Err("no window")));
    assert!(matches!(h.timers[..], [(TimerKey::CreateRetry, Some(_))]));
    assert_eq!(kinds(&h.tick(TimerKey::CreateRetry)), ["Create"]);
    let op = h.create_op(WindowId::Notch).unwrap();
    let e = h.ev(Event::WindowCreated(op, WindowId::Notch, Err("no window")));
    assert_eq!(
        e,
        [Effect::NotchStartFailed {
            reason: "no window"
        }]
    );
    assert_eq!(h.s.life, Life::Failed);
}

#[test]
fn fade_after_fullscreen() {
    let mut h = H::shown();
    h.ev(Event::Visibility(Vis::HiddenByChoice));
    assert_eq!(h.eff, [Effect::Fade { to: 0, ms: 220 }]);
    h.ev(Event::Visibility(Vis::HiddenFullscreen));
    assert_eq!(kinds(&h.eff), ["Hide"]);
    h.ev(Event::Visibility(Vis::Shown));
    assert_eq!(
        h.eff,
        [
            Effect::Show(WindowId::Notch),
            Effect::Fade { to: 1, ms: 160 }
        ]
    );
}

// --- Click watch ---

#[test]
fn ovl_016_click_watch() {
    let mut h = H::shown();
    let press = |in_holm| Event::PointerPressed {
        button: Button::Left,
        x: 0,
        y: 0,
        in_holm,
    };
    assert!(
        h.ev(press(false)).is_empty() && h.facts.is_empty(),
        "Off: ignored"
    );
    assert_eq!(h.ev(Event::ClosableOpen(true)), [Effect::WatchClicks(true)]);
    h.ev(press(true));
    assert!(h.facts.is_empty(), "a press on Holm is ignored");
    h.ev(press(false));
    assert!(h.has(&OverlayFact::ClickOutside));
    h.i(Intent::MenuOpened);
    assert_eq!(h.ev(press(false)), [Effect::CloseMenu]);
    h.i(Intent::MenuClosed);
    assert_eq!(
        h.ev(Event::ClosableOpen(false)),
        [Effect::WatchClicks(false)]
    );
    h.ev(Event::ClosableOpen(true));
    assert_eq!(h.sys(quit()).first(), Some(&Effect::UnregisterHotKey));
    assert!(h.eff.contains(&Effect::WatchClicks(false)));
}

// --- Keyboard ---

#[test]
fn ovl_033_typing_holds_and_escape_gives_back() {
    let mut h = H::shown();
    assert!(
        !kinds(&h.i(Intent::Pressed {
            x: 50.0,
            y: 20.0,
            desktop_x: 960.0
        }))
        .contains(&"TakeKeyboard")
    );
    let e = h.i(Intent::Typed);
    let Effect::TakeKeyboard(op, _) = e[0] else {
        panic!()
    };
    assert!(h.has(&OverlayFact::Typing(true)));
    h.ev(Event::KeyboardGranted(op, true));
    assert_eq!(h.s.kb, Kb::Held);
    // A drag does not end typing.
    h.i(Intent::Pressed {
        x: 50.0,
        y: 2.0,
        desktop_x: 960.0,
    });
    h.i(Intent::DragMoved { desktop_x: 1000.0 });
    h.i(Intent::Released);
    assert_eq!(h.s.kb, Kb::Held);
    assert_eq!(h.i(Intent::Escape), [Effect::GiveKeyboard(WindowId::Notch)]);
    assert!(h.has(&OverlayFact::Escape) && h.has(&OverlayFact::Typing(false)));
    assert_eq!(h.s.kb, Kb::Free);
}

#[test]
fn ovl_033_opened_page_does_not_hold() {
    let mut h = H::shown();
    let e = h.i(Intent::FieldFocused { by_user: false });
    let Effect::TakeKeyboard(op, _) = e[0] else {
        panic!()
    };
    assert!(!h.has(&OverlayFact::Typing(true)));
    h.ev(Event::KeyboardGranted(op, true));
    assert_eq!(h.s.kb, Kb::Offered { op, granted: true });
    h.i(Intent::Typed);
    assert!(h.eff.is_empty() && h.has(&OverlayFact::Typing(true)));
    assert_eq!(h.s.kb, Kb::Held);
}

type Setup = fn(&mut H) -> Option<OpId>;
type Step = fn(&mut H, Option<OpId>);
type KbCell<'a> = (&'a str, Setup, Step, &'a [&'a str], fn(Kb) -> bool);
type Cell<'a> = (&'a str, fn(&mut H));
type SaveCell<'a> = (&'a str, fn(&mut H), bool);

#[test]
fn keyboard_table_cells() {
    let free: Setup = |_| None;
    let offered: Setup = |h| {
        h.i(Intent::FieldFocused { by_user: false });
        match h.s.kb {
            Kb::Offered { op, .. } => Some(op),
            _ => None,
        }
    };
    let asked: Setup = |h| {
        h.i(Intent::Typed);
        match h.s.kb {
            Kb::Asked(op) => Some(op),
            _ => None,
        }
    };
    let held: Setup = |h| {
        h.i(Intent::Typed);
        let Kb::Asked(op) = h.s.kb else { return None };
        h.ev(Event::KeyboardGranted(op, true));
        Some(op)
    };
    let focus: Step = |h, _| drop(h.i(Intent::FieldFocused { by_user: false }));
    let typed: Step = |h, _| drop(h.i(Intent::Typed));
    let ok: Step = |h, op| drop(h.ev(Event::KeyboardGranted(op.unwrap_or(OpId(999)), true)));
    let no: Step = |h, op| drop(h.ev(Event::KeyboardGranted(op.unwrap_or(OpId(999)), false)));
    let other: Step = |h, _| drop(h.ev(Event::KeyboardGranted(OpId(999), true)));
    let esc: Step = |h, _| drop(h.ev(Event::EscapePressed));
    let gone: Step = |h, _| drop(h.ev(Event::KeyboardGone));
    let left: Step = |h, _| drop(h.i(Intent::FieldLeft));
    let closes: Step = |h, _| drop(h.ev(Event::NotchClosed));
    let drag: Step = |h, _| {
        h.i(Intent::Pressed {
            x: 1.0,
            y: 1.0,
            desktop_x: 960.0,
        });
        h.i(Intent::DragMoved { desktop_x: 1000.0 });
    };
    let ending: Step = |h, _| drop(h.sys(quit()));
    let is_free = |k: Kb| k == Kb::Free;
    let is_offered = |k: Kb| matches!(k, Kb::Offered { .. });
    let is_granted = |k: Kb| matches!(k, Kb::Offered { granted: true, .. });
    let is_asked = |k: Kb| matches!(k, Kb::Asked(_));
    let is_held = |k: Kb| k == Kb::Held;
    let give: &[&str] = &["GiveKeyboard"];
    let take: &[&str] = &["TakeKeyboard"];
    let none: &[&str] = &[];
    let moved: &[&str] = &["Place"];
    let cases: Vec<KbCell> = vec![
        ("free focus", free, focus, take, is_offered),
        ("free typed", free, typed, take, is_asked),
        ("free granted", free, ok, none, is_free),
        ("free gone", free, gone, none, is_free),
        ("free left", free, left, none, is_free),
        ("free closes", free, closes, none, is_free),
        ("free drag", free, drag, moved, is_free),
        ("free ending", free, ending, &["UnregisterHotKey"], is_free),
        ("offered focus", offered, focus, none, is_offered),
        ("offered typed", offered, typed, take, is_asked),
        ("offered granted", offered, ok, none, is_granted),
        ("offered refused", offered, no, none, is_free),
        ("offered escape", offered, esc, give, is_free),
        ("offered gone", offered, gone, none, is_free),
        ("offered left", offered, left, give, is_free),
        ("offered closes", offered, closes, give, is_free),
        ("offered drag", offered, drag, moved, is_offered),
        (
            "offered ending",
            offered,
            ending,
            &["UnregisterHotKey", "GiveKeyboard"],
            is_free,
        ),
        ("asked focus", asked, focus, none, is_asked),
        ("asked typed", asked, typed, none, is_asked),
        ("asked granted", asked, ok, none, is_held),
        ("asked other op", asked, other, none, is_asked),
        ("asked refused", asked, no, none, is_free),
        ("asked escape", asked, esc, give, is_free),
        ("asked gone", asked, gone, none, is_free),
        ("asked left", asked, left, give, is_free),
        ("asked closes", asked, closes, give, is_free),
        ("asked drag", asked, drag, moved, is_asked),
        (
            "asked ending",
            asked,
            ending,
            &["UnregisterHotKey", "GiveKeyboard"],
            is_free,
        ),
        ("held focus", held, focus, none, is_held),
        ("held typed", held, typed, none, is_held),
        ("held granted", held, ok, none, is_held),
        ("held refused", held, no, none, is_held),
        ("held escape", held, esc, give, is_free),
        ("held gone", held, gone, none, is_free),
        ("held left", held, left, give, is_free),
        ("held closes", held, closes, give, is_free),
        ("held drag", held, drag, moved, is_held),
        (
            "held ending",
            held,
            ending,
            &["UnregisterHotKey", "GiveKeyboard"],
            is_free,
        ),
    ];
    for (name, setup, step, want, end) in cases {
        let mut h = H::shown();
        let op = setup(&mut h);
        step(&mut h, op);
        let got: Vec<_> = kinds(&h.eff)
            .into_iter()
            .filter(|k| *k != "GrabEscape")
            .collect();
        assert_eq!(got, want, "{name}");
        assert!(end(h.s.kb), "{name}: {:?}", h.s.kb);
    }
}

// --- Shortcut ---

fn combo(s: &str) -> HotKeyCombo {
    hotkey::read(s)
}

#[test]
fn ovl_038_taken_is_told_once_per_run() {
    let mut h = H::new();
    h.sys(SystemEvent::Started);
    let op = h.hotkey_op().unwrap();
    h.ev(Event::HotKeyResult(op, false));
    assert!(h.has(&OverlayFact::ShortcutTaken(true)));
    assert_eq!(h.peeks().iter().filter(|p| p.secs == 6).count(), 1);
    assert_eq!(h.s.shortcut, Shortcut::Taken(combo("Ctrl+H")));
    // A change of HotKey or HideNotch that leaves it wanted tries again; taken again: no second 6 s peek.
    h.ev(Event::Settings(Settings {
        jelly: false,
        hot_key: true,
        hide_notch: false,
        ..Settings::default()
    }));
    assert!(h.eff.is_empty(), "other settings change nothing");
    h.ev(Event::Settings(Settings {
        hide_notch: true,
        ..Settings::default()
    }));
    let op = h.hotkey_op().unwrap();
    h.ev(Event::HotKeyResult(op, false));
    assert!(
        h.peeks().iter().all(|p| p.secs == 8),
        "the 8 s text is a text of its own"
    );
    h.ev(Event::Settings(Settings::default()));
    let op = h.hotkey_op().unwrap();
    h.ev(Event::HotKeyResult(op, false));
    assert!(h.has(&OverlayFact::ShortcutTaken(true)));
    assert!(h.peeks().is_empty());
}

#[test]
fn ovl_038_hotkey_pressed_reaches_cards_only_when_registered() {
    let mut h = H::shown();
    h.ev(Event::HotKeyPressed);
    assert!(h.has(&OverlayFact::HotKey));
    h.i(Intent::StartRecording);
    h.ev(Event::HotKeyPressed);
    assert!(h.facts.is_empty());
}

#[test]
fn ovl_039_only_k_is_refused() {
    let mut h = H::shown();
    let e = h.i(Intent::StartRecording);
    assert_eq!(kinds(&e), ["UnregisterHotKey", "Create", "Dialog"]);
    let e = h.i(Intent::KeyRecorded {
        ctrl: false,
        alt: false,
        shift: false,
        win: false,
        key: Some("K".into()),
    });
    assert!(matches!(
        &e[..],
        [Effect::Dialog(DialogView {
            hint_shown: true,
            ..
        })]
    ));
    assert!(matches!(h.s.shortcut, Shortcut::Recording { .. }));
    let e = h.i(Intent::KeyRecorded {
        ctrl: true,
        alt: false,
        shift: false,
        win: false,
        key: None,
    });
    assert!(
        matches!(&e[..], [Effect::Dialog(DialogView { hint_shown: false, pressed_text, .. })] if pressed_text == "Ctrl+…")
    );
}

#[test]
fn new_shortcut_taken_keeps_the_old_one() {
    let mut h = H::shown();
    h.i(Intent::StartRecording);
    let d = h.create_op(WindowId::ShortcutDialog).unwrap();
    let e = h.ev(Event::WindowCreated(d, WindowId::ShortcutDialog, Ok(())));
    assert_eq!(kinds(&e), ["Place", "Show", "Activate"]);
    let Effect::Place(_, r) = e[0] else { panic!() };
    assert_eq!((r.width, r.height), (380, 220));
    let e = h.i(Intent::KeyRecorded {
        ctrl: true,
        alt: false,
        shift: false,
        win: false,
        key: Some("K".into()),
    });
    assert_eq!(kinds(&e), ["Destroy", "Dialog", "RegisterHotKey"]);
    let op = h.hotkey_op().unwrap();
    let e = h.ev(Event::HotKeyResult(op, false));
    assert!(matches!(&e[..], [Effect::RegisterHotKey(_, c)] if *c == combo("Ctrl+H")));
    assert!(
        h.peeks()
            .iter()
            .any(|p| p.text == "Ctrl+K is taken by another app"
                && p.value == "The shortcut stays Ctrl+H")
    );
    assert!(!h.has(&OverlayFact::ShortcutTaken(true)));
    let op = h.hotkey_op().unwrap();
    h.ev(Event::HotKeyResult(op, true));
    assert_eq!(h.s.st.combo, "Ctrl+H");
    // HotKeyLost tells once.
    h.ev(Event::HotKeyLost);
    assert_eq!(h.peeks().len(), 1);
    assert!(matches!(h.s.shortcut, Shortcut::Taken(_)));
    h.ev(Event::HotKeyLost);
    assert!(
        h.peeks().is_empty() && h.eff.is_empty(),
        "Taken: stays, no new peek"
    );
}

#[test]
fn new_shortcut_registered_is_stored_and_peeked() {
    let mut h = H::shown();
    h.i(Intent::StartRecording);
    h.i(Intent::KeyRecorded {
        ctrl: true,
        alt: false,
        shift: true,
        win: false,
        key: Some("k".into()),
    });
    let op = h.hotkey_op().unwrap();
    let e = h.ev(Event::HotKeyResult(op, true));
    assert_eq!(
        e,
        [Effect::Set(SettingValue::HotKeyCombo(
            "Ctrl+Shift+K".into()
        ))]
    );
    assert!(
        h.peeks()
            .iter()
            .any(|p| p.secs == 4 && p.text == "Shortcut: Ctrl+Shift+K")
    );
}

#[test]
fn shortcut_table_cells() {
    // Off: wanted turns on.
    let mut h = H::shown_with(
        Settings {
            hot_key: false,
            ..Settings::default()
        },
        one(),
    );
    assert_eq!(h.s.shortcut, Shortcut::Off);
    h.ev(Event::Settings(Settings::default()));
    assert_eq!(kinds(&h.eff), ["RegisterHotKey"]);
    // Off: worker back, stored differs, recording.
    let mut h = H::shown_with(
        Settings {
            hot_key: false,
            ..Settings::default()
        },
        one(),
    );
    h.sys(SystemEvent::WorkerBack(WorkerId::Keyboard));
    assert_eq!(kinds(&h.eff), ["WantFront"]);
    h.ev(Event::Settings(Settings {
        hot_key: false,
        combo: "Alt+J".into(),
        ..Settings::default()
    }));
    assert!(h.eff.is_empty());
    h.i(Intent::StartRecording);
    assert_eq!(
        h.s.shortcut,
        Shortcut::Recording {
            previous: combo("Alt+J")
        }
    );
    // Recording while not wanted: cancel goes Off.
    h.i(Intent::CancelRecording);
    assert_eq!(h.s.shortcut, Shortcut::Off);
    // Registered: wanted off.
    let mut h = H::shown();
    assert!(matches!(h.s.shortcut, Shortcut::Registered(_)));
    h.ev(Event::Settings(Settings {
        hot_key: false,
        ..Settings::default()
    }));
    assert_eq!(kinds(&h.eff), ["UnregisterHotKey"]);
    // Registered: stored combination differs.
    let mut h = H::shown();
    h.ev(Event::Settings(Settings {
        combo: "Alt+J".into(),
        ..Settings::default()
    }));
    assert_eq!(kinds(&h.eff), ["UnregisterHotKey", "RegisterHotKey"]);
    // Registered: worker back registers again and asks.
    let mut h = H::shown();
    h.sys(SystemEvent::WorkerBack(WorkerId::Keyboard));
    assert_eq!(kinds(&h.eff), ["WantFront", "RegisterHotKey"]);
    assert!(matches!(
        h.s.shortcut,
        Shortcut::Asking { previous: None, .. }
    ));
    // Asking: wanted off with previous set stores the new one.
    let mut h = H::shown();
    h.i(Intent::StartRecording);
    h.i(Intent::KeyRecorded {
        ctrl: true,
        alt: false,
        shift: false,
        win: false,
        key: Some("K".into()),
    });
    h.ev(Event::Settings(Settings {
        hot_key: false,
        ..Settings::default()
    }));
    assert_eq!(kinds(&h.eff), ["UnregisterHotKey", "Set"]);
    assert_eq!(h.s.shortcut, Shortcut::Off);
    // Asking: StartRecording keeps previous as the old combination.
    let mut h = H::shown();
    h.i(Intent::StartRecording);
    h.i(Intent::KeyRecorded {
        ctrl: true,
        alt: false,
        shift: false,
        win: false,
        key: Some("K".into()),
    });
    h.i(Intent::StartRecording);
    assert_eq!(
        h.s.shortcut,
        Shortcut::Recording {
            previous: combo("Ctrl+H")
        }
    );
    // Recording: same combination registers it again, no peek.
    h.i(Intent::KeyRecorded {
        ctrl: true,
        alt: false,
        shift: false,
        win: false,
        key: Some("H".into()),
    });
    assert_eq!(kinds(&h.eff), ["Destroy", "Dialog", "RegisterHotKey"]);
    assert!(h.peeks().is_empty());
    // Recording: hub closed acts as cancel.
    let mut h = H::shown();
    h.i(Intent::StartRecording);
    h.ev(Event::HubClosedOrLocked);
    assert!(matches!(h.s.shortcut, Shortcut::Asking { .. }));
    // Recording: a failed dialog cancels and logs.
    let mut h = H::shown();
    h.i(Intent::StartRecording);
    let d = h.create_op(WindowId::ShortcutDialog).unwrap();
    h.ev(Event::WindowCreated(d, WindowId::ShortcutDialog, Err("x")));
    assert!(matches!(h.s.shortcut, Shortcut::Asking { .. }));
    assert_eq!(h.logs, ["overlay.dialog"]);
    // Recording: ends before the answer: the late answer is ignored.
    let mut h = H::shown();
    h.i(Intent::StartRecording);
    let d = h.create_op(WindowId::ShortcutDialog).unwrap();
    assert_eq!(
        kinds(&h.i(Intent::CancelRecording)),
        ["Destroy", "Dialog", "RegisterHotKey"]
    );
    assert!(
        h.ev(Event::WindowCreated(d, WindowId::ShortcutDialog, Ok(())))
            .is_empty()
    );
    // Recording: not wanted, a new combination is stored with the 4 s peek.
    let mut h = H::shown_with(
        Settings {
            hot_key: false,
            ..Settings::default()
        },
        one(),
    );
    h.i(Intent::StartRecording);
    h.i(Intent::KeyRecorded {
        ctrl: false,
        alt: true,
        shift: false,
        win: false,
        key: Some("J".into()),
    });
    assert!(kinds(&h.eff).contains(&"Set"));
    assert_eq!(h.s.shortcut, Shortcut::Off);
    // Taken: wanted off.
    let mut h = H::new();
    h.sys(SystemEvent::Started);
    let op = h.hotkey_op().unwrap();
    h.ev(Event::HotKeyResult(op, false));
    h.ev(Event::Settings(Settings {
        hot_key: false,
        ..Settings::default()
    }));
    assert!(h.eff.is_empty());
    assert_eq!(h.s.shortcut, Shortcut::Off);
}

// --- Capture ---

#[test]
fn capture_on_windows_before_the_test_asks() {
    let mut h = H::shown();
    let e = h.ev(Event::ShareStarted);
    assert!(matches!(
        e[..],
        [Effect::ExcludeFromCapture(_, WindowId::Notch, true)]
    ));
    assert!(matches!(&h.facts[..], [OverlayFact::BlackRects(v)] if v.len() == 1));
}

#[test]
fn capture_refused_blacks_every_window_with_the_rim() {
    let mut h = H::shown();
    let hub = Rect {
        x: 100,
        y: 200,
        width: 800,
        height: 600,
    };
    h.ev(Event::WindowShowing(WindowId::Hub, hub));
    h.ev(Event::ShareStarted);
    let ops: Vec<(OpId, WindowId)> = h
        .eff
        .iter()
        .filter_map(|e| match e {
            Effect::ExcludeFromCapture(op, w, true) => Some((*op, *w)),
            _ => None,
        })
        .collect();
    assert_eq!(ops.len(), 2);
    h.ev(Event::CaptureResult(ops[0].0, ops[0].1, true));
    h.ev(Event::CaptureResult(ops[1].0, ops[1].1, false));
    let Some(OverlayFact::BlackRects(v)) = h.facts.last() else {
        panic!("{:?}", h.facts)
    };
    assert_eq!(v.len(), 2);
    assert!(v.contains(&hub));
    let bx = h.s.frame_box.unwrap();
    let n = v.iter().find(|r| **r != hub).unwrap();
    assert_eq!(n.x, bx.x + h.s.buffer.x - 8);
    assert_eq!(n.width, h.s.buffer.width + 16);
    assert_eq!(h.logs, ["overlay.capture"]);
    let e = h.ev(Event::ShareEnded);
    assert_eq!(kinds(&e), ["ExcludeFromCapture", "ExcludeFromCapture"]);
    assert_eq!(h.facts, [OverlayFact::BlackRects(vec![])]);
}

#[test]
fn capture_table_cells() {
    // Missing: refused without asking.
    let mut h = H::shown();
    h.ev(Event::Capability(
        Cap::CaptureExclusion,
        Capability::Missing("x"),
    ));
    assert!(h.ev(Event::ShareStarted).is_empty());
    assert_eq!(h.s.capture, [(WindowId::Notch, CapSt::Refused)]);
    assert!(
        h.ev(Event::ShareEnded).is_empty(),
        "Refused and Missing: no ExcludeFromCapture(false)"
    );
    // Asked: asked again with a new op when shown again; a stale answer is ignored.
    let mut h = H::shown();
    h.ev(Event::ShareStarted);
    let Effect::ExcludeFromCapture(op1, ..) = h.eff[0] else {
        panic!()
    };
    h.ev(Event::WindowShowing(
        WindowId::Hub,
        Rect {
            x: 0,
            y: 0,
            width: 10,
            height: 10,
        },
    ));
    h.ev(Event::Visibility(Vis::HiddenFullscreen));
    h.ev(Event::Visibility(Vis::Shown));
    let Some(Effect::ExcludeFromCapture(op2, WindowId::Notch, true)) = h.eff.first().cloned()
    else {
        panic!("{:?}", h.eff)
    };
    assert_ne!(op1, op2);
    h.ev(Event::CaptureResult(op1, WindowId::Notch, true));
    assert_eq!(h.s.cap(WindowId::Notch), CapSt::Asked(op2));
    // Excluded: black ends.
    h.ev(Event::CaptureResult(op2, WindowId::Notch, true));
    assert_eq!(h.s.cap(WindowId::Notch), CapSt::Excluded);
    let Some(OverlayFact::BlackRects(v)) = h.facts.last() else {
        panic!()
    };
    assert_eq!(v.len(), 1, "only the hub is still asked");
    // Ending does nothing to the capture.
    h.sys(quit());
    assert!(!kinds(&h.eff).contains(&"ExcludeFromCapture"));
}

// --- Window state table ---

#[test]
fn window_table_cells() {
    // Absent: everything but Started is kept or ignored.
    let mut h = H::new();
    assert!(h.ev(Event::ScreensChanged(one())).is_empty());
    assert!(h.ev(Event::Visibility(Vis::HiddenByChoice)).is_empty());
    assert!(h.ev(Event::WindowLost(WindowId::Notch)).is_empty());
    assert!(h.sys(SystemEvent::Resumed { slept: false }).is_empty());
    // Started with the kept hidden visibility: fade 0 at once, no Show.
    h.sys(SystemEvent::Started);
    let op = h.create_op(WindowId::Notch).unwrap();
    let e = h.ev(Event::WindowCreated(op, WindowId::Notch, Ok(())));
    assert_eq!(kinds(&e), ["Place", "SetHitRect", "Frame", "Fade"]);
    assert_eq!(h.s.life, Life::HiddenByChoice);
    // HiddenByChoice: Resumed nothing; V+ Show and fade in.
    assert!(h.sys(SystemEvent::Resumed { slept: false }).is_empty());
    assert_eq!(
        h.ev(Event::Visibility(Vis::Shown)),
        [
            Effect::Show(WindowId::Notch),
            Effect::Fade { to: 1, ms: 160 }
        ]
    );
    // Shown: Resumed gives the kinds again.
    assert_eq!(
        h.sys(SystemEvent::Resumed { slept: true }),
        [Effect::ReassertKinds(WindowId::Notch)]
    );
    // Creating: WindowLost gives Destroy, Create and stays; Ending gives Absent.
    let mut h = H::new();
    h.sys(SystemEvent::Started);
    assert_eq!(
        kinds(&h.ev(Event::WindowLost(WindowId::Notch))),
        ["Destroy", "Create"]
    );
    assert_eq!(h.s.life, Life::Creating);
    h.sys(quit());
    assert_eq!(h.s.life, Life::Absent);
    // Failed: settings are kept; a screen change tries again.
    let mut h = H::shown();
    h.ev(Event::PresentFailed(WindowId::Notch));
    let op = h.create_op(WindowId::Notch).unwrap();
    h.ev(Event::WindowCreated(op, WindowId::Notch, Ok(())));
    h.ev(Event::PresentFailed(WindowId::Notch));
    assert_eq!(h.s.life, Life::Failed);
    let e = h.ev(Event::Settings(Settings {
        position: Some(0.2),
        ..Settings::default()
    }));
    assert!(!kinds(&e).contains(&"Create") && !kinds(&e).contains(&"Place"));
    assert_eq!(kinds(&h.ev(Event::ScreensChanged(one()))), ["Create"]);
    assert_eq!(h.s.life, Life::Recreating);
    // HiddenFullscreen: Vh fades to 0 at once.
    let mut h = H::shown();
    h.ev(Event::Visibility(Vis::HiddenFullscreen));
    assert_eq!(
        h.ev(Event::Visibility(Vis::HiddenByChoice)),
        [Effect::Fade { to: 0, ms: 0 }]
    );
    // HiddenByChoice: Vf disarms the fade timer and hides.
    let mut h = H::shown();
    h.ev(Event::Visibility(Vis::HiddenByChoice));
    assert_eq!(
        kinds(&h.ev(Event::Visibility(Vis::HiddenFullscreen))),
        ["Hide"]
    );
    assert!(h.timers.contains(&(TimerKey::FadeOut, None)));
}

// --- Drag state table ---

#[test]
fn drag_table_cells() {
    let press = |h: &mut H| {
        drop(h.i(Intent::Pressed {
            x: 1.0,
            y: 2.0,
            desktop_x: 960.0,
        }))
    };
    let dragging = |h: &mut H| {
        press(h);
        h.i(Intent::DragMoved { desktop_x: 1100.0 });
        assert!(matches!(h.s.drag, Drag::Dragging { .. }));
    };
    // Idle: a press below the grip or with Draggable off does not start.
    let mut h = H::shown();
    h.i(Intent::Pressed {
        x: 1.0,
        y: 9.0,
        desktop_x: 960.0,
    });
    assert_eq!(h.s.drag, Drag::Idle);
    let mut h = H::shown_with(
        Settings {
            draggable: false,
            ..Settings::default()
        },
        one(),
    );
    press(&mut h);
    assert_eq!(h.s.drag, Drag::Idle);
    // Idle: reset stores null and places again.
    let mut h = H::shown_with(
        Settings {
            position: Some(0.9),
            ..Settings::default()
        },
        one(),
    );
    let e = h.i(Intent::ResetPosition);
    assert_eq!(e[0], Effect::Set(SettingValue::Position(None)));
    assert!(kinds(&e).contains(&"Place"));
    // Pressed: escape, pointer lost, visibility and ending end it without saving.
    let cases: [Cell; 4] = [
        ("escape", |h| drop(h.ev(Event::EscapePressed))),
        ("lost", |h| drop(h.i(Intent::PointerLost))),
        ("hidden", |h| {
            drop(h.ev(Event::Visibility(Vis::HiddenFullscreen)))
        }),
        ("ending", |h| drop(h.sys(quit()))),
    ];
    for (name, f) in cases {
        let mut h = H::shown();
        press(&mut h);
        f(&mut h);
        assert_eq!(h.s.drag, Drag::Idle, "{name}");
        assert!(!kinds(&h.eff).contains(&"Set"), "{name}");
    }
    let mut h = H::shown();
    press(&mut h);
    let e = h.i(Intent::Released);
    assert!(
        !kinds(&e).contains(&"Set"),
        "a press and release stays a click"
    );
    // Dragging: released, lost and hiding save; ending does not.
    let cases: [SaveCell; 5] = [
        ("released", |h| drop(h.i(Intent::Released)), true),
        ("lost", |h| drop(h.i(Intent::PointerLost)), true),
        (
            "fullscreen",
            |h| drop(h.ev(Event::Visibility(Vis::HiddenFullscreen))),
            true,
        ),
        (
            "by choice",
            |h| drop(h.ev(Event::Visibility(Vis::HiddenByChoice))),
            true,
        ),
        ("ending", |h| drop(h.sys(quit())), false),
    ];
    for (name, f, saves) in cases {
        let mut h = H::shown();
        dragging(&mut h);
        f(&mut h);
        assert_eq!(h.s.drag, Drag::Idle, "{name}");
        assert_eq!(
            h.eff
                .iter()
                .any(|e| matches!(e, Effect::Set(SettingValue::Position(Some(_))))),
            saves,
            "{name}"
        );
        assert!(h.eff.contains(&Effect::GrabEscape(false)), "{name}");
    }
    // Dragging: the notch closing does not end it; reset nulls.
    let mut h = H::shown();
    dragging(&mut h);
    h.ev(Event::NotchClosed);
    assert!(matches!(h.s.drag, Drag::Dragging { .. }));
    let e = h.i(Intent::ResetPosition);
    assert!(
        e.contains(&Effect::GrabEscape(false))
            && e.contains(&Effect::Set(SettingValue::Position(None)))
    );
    // Dragging: a screen change rebases and keeps the fraction.
    let mut h = H::shown();
    dragging(&mut h);
    let Drag::Dragging { fraction, .. } = h.s.drag else {
        panic!()
    };
    h.ev(Event::ScreensChanged(vec![scr(
        "A", 0, 2560, 1440, 1.0, true,
    )]));
    let Drag::Dragging {
        fraction: f2,
        start_cx,
        ..
    } = h.s.drag
    else {
        panic!()
    };
    assert_eq!(fraction, f2);
    assert_eq!(start_cx, h.s.cx);
    // Worker back grabs Escape again during a drag.
    h.sys(SystemEvent::WorkerBack(WorkerId::Keyboard));
    assert!(h.eff.contains(&Effect::GrabEscape(true)));
    // Jelly lean and its end.
    let mut h = H::shown();
    press(&mut h);
    h.i(Intent::DragMoved { desktop_x: 1100.0 });
    assert!(
        h.facts
            .iter()
            .any(|f| matches!(f, OverlayFact::Lean { target_px } if *target_px == -18.0))
    );
    h.i(Intent::Released);
    assert!(h.has(&OverlayFact::Lean { target_px: 0.0 }));
}

#[test]
fn no_timers_at_rest() {
    let h = H::shown();
    assert!(h.timers.is_empty(), "Linux: none");
    let mut h = H::shown();
    h.ev(Event::Capability(Cap::Raise, Capability::Available));
    assert_eq!(h.timers.len(), 1, "Windows: only FrontWindow");
}

#[test]
fn screen_menu_waits_for_a_closed_menu() {
    let a = scr("A", 0, 1920, 1080, 1.0, true);
    let b = scr("B", 1920, 1920, 1080, 1.0, false);
    let mut h = H::shown();
    h.i(Intent::MenuOpened);
    h.ev(Event::ScreensChanged(vec![a, b.clone()]));
    assert!(
        !h.facts
            .iter()
            .any(|f| matches!(f, OverlayFact::ScreenMenu(_)))
    );
    h.i(Intent::MenuClosed);
    assert!(
        h.facts
            .iter()
            .any(|f| matches!(f, OverlayFact::ScreenMenu(m) if m.len() == 2))
    );
    let e = h.i(Intent::ChooseScreen(b.id.clone()));
    assert_eq!(e[0], Effect::Set(SettingValue::Monitor("B".into())));
    assert!(h.s.frame_box.unwrap().x >= 1920);
    assert!(
        h.i(Intent::ChooseScreen(ScreenId("gone".into())))
            .is_empty()
    );
}

// The "ignored" cells of the window state table, one by one.
#[test]
fn window_table_ignored_cells() {
    let reach = |l: Life| -> H {
        let mut h = match l {
            Life::Absent => H::new(),
            Life::Creating => {
                let mut h = H::new();
                h.sys(SystemEvent::Started);
                h
            }
            _ => H::shown(),
        };
        match l {
            Life::HiddenFullscreen => drop(h.ev(Event::Visibility(Vis::HiddenFullscreen))),
            Life::HiddenByChoice => drop(h.ev(Event::Visibility(Vis::HiddenByChoice))),
            Life::Recreating => drop(h.ev(Event::WindowLost(WindowId::Notch))),
            Life::Failed => {
                h.ev(Event::PresentFailed(WindowId::Notch));
                let op = h.create_op(WindowId::Notch).unwrap();
                h.ev(Event::WindowCreated(op, WindowId::Notch, Ok(())));
                h.ev(Event::PresentFailed(WindowId::Notch));
            }
            _ => {}
        }
        assert_eq!(h.s.life, l);
        h
    };
    type Cell = fn(&mut H) -> Vec<Effect>;
    const STALE: OpId = OpId(999_999);
    let st: Cell = |h| h.sys(SystemEvent::Started);
    let ok: Cell = |h| h.ev(Event::WindowCreated(STALE, WindowId::Notch, Ok(())));
    let fail: Cell = |h| h.ev(Event::WindowCreated(STALE, WindowId::Notch, Err("x")));
    let t: Cell = |h| h.tick(TimerKey::CreateRetry);
    let lo: Cell = |h| h.ev(Event::WindowLost(WindowId::Notch));
    let re: Cell = |h| h.sys(SystemEvent::Resumed { slept: false });
    let cells: &[(Life, &[(&str, Cell)])] = &[
        (
            Life::Absent,
            &[("Ok", ok), ("Fail", fail), ("T", t), ("Lo", lo), ("Re", re)],
        ),
        (Life::Creating, &[("St", st), ("Re", re)]),
        (
            Life::Shown,
            &[("St", st), ("Ok", ok), ("Fail", fail), ("T", t)],
        ),
        (
            Life::HiddenFullscreen,
            &[("St", st), ("Ok", ok), ("Fail", fail), ("T", t)],
        ),
        (
            Life::HiddenByChoice,
            &[("St", st), ("Ok", ok), ("Fail", fail), ("T", t)],
        ),
        (Life::Recreating, &[("St", st), ("Re", re)]),
        (
            Life::Failed,
            &[("St", st), ("Ok", ok), ("Fail", fail), ("T", t), ("Lo", lo)],
        ),
    ];
    for (l, evs) in cells {
        for (name, e) in evs.iter() {
            let mut h = reach(*l);
            let out = e(&mut h);
            assert!(out.is_empty(), "{l:?} {name}: {out:?}");
            assert_eq!(h.s.life, *l, "{l:?} {name}");
        }
    }
}

// The "ignored" cells of the shortcut state table in `Off` and `Registered`.
#[test]
fn shortcut_table_ignored_cells() {
    type Cell = fn(&mut H) -> Vec<Effect>;
    fn rec(h: &mut H, key: &str) -> Vec<Effect> {
        h.i(Intent::KeyRecorded {
            ctrl: true,
            alt: true,
            shift: false,
            win: false,
            key: Some(key.into()),
        })
    }
    let cells: [(&str, Cell); 5] = [
        ("Registered", |h| {
            h.ev(Event::HotKeyResult(OpId(999_999), true))
        }),
        ("KeyRecorded valid", |h| rec(h, "J")),
        ("KeyRecorded refused", |h| rec(h, "K")),
        ("CancelRecording", |h| h.i(Intent::CancelRecording)),
        ("HotKeyPressed", |h| h.ev(Event::HotKeyPressed)),
    ];
    let off = || {
        H::shown_with(
            Settings {
                hot_key: false,
                ..Settings::default()
            },
            one(),
        )
    };
    for (name, e) in cells {
        let mut h = off();
        assert_eq!(h.s.shortcut, Shortcut::Off);
        assert!(e(&mut h).is_empty(), "Off {name}");
        assert_eq!(h.s.shortcut, Shortcut::Off, "Off {name}");
        if name == "HotKeyPressed" {
            continue; // Registered hands it to notch-cards.md
        }
        let mut h = H::shown();
        let before = h.s.shortcut.clone();
        assert!(matches!(before, Shortcut::Registered(_)));
        assert!(e(&mut h).is_empty(), "Registered {name}");
        assert_eq!(h.s.shortcut, before, "Registered {name}");
    }
}

// The "ignored" cells of the shortcut state table in `Asking`, `Taken` and `Recording`.
#[test]
fn shortcut_table_ignored_cells_asking_taken_recording() {
    type Cell = fn(&mut H) -> Vec<Effect>;
    fn rec(h: &mut H, key: &str) -> Vec<Effect> {
        h.i(Intent::KeyRecorded {
            ctrl: true,
            alt: true,
            shift: false,
            win: false,
            key: Some(key.into()),
        })
    }
    fn asking() -> H {
        let mut h = H::new();
        h.sys(SystemEvent::Started);
        assert!(matches!(h.s.shortcut, Shortcut::Asking { .. }));
        h
    }
    fn taken() -> H {
        let mut h = asking();
        let op = h.hotkey_op().unwrap();
        h.ev(Event::HotKeyResult(op, false));
        assert!(matches!(h.s.shortcut, Shortcut::Taken(_)));
        h
    }
    let recording = || {
        let mut h = H::shown();
        h.i(Intent::StartRecording);
        assert!(matches!(h.s.shortcut, Shortcut::Recording { .. }));
        h
    };
    let key_cells: [(&str, Cell); 4] = [
        ("HotKeyPressed", |h| h.ev(Event::HotKeyPressed)),
        ("KeyRecorded valid", |h| rec(h, "J")),
        ("KeyRecorded refused", |h| rec(h, "K")),
        ("CancelRecording", |h| h.i(Intent::CancelRecording)),
    ];
    for (name, e) in key_cells {
        for (row, mk) in [("Asking", asking as fn() -> H), ("Taken", taken)] {
            let mut h = mk();
            let before = h.s.shortcut.clone();
            assert!(e(&mut h).is_empty(), "{row} {name}");
            assert_eq!(h.s.shortcut, before, "{row} {name}");
        }
    }
    let answer_cells: [(&str, Cell); 4] = [
        ("Registered", |h| {
            h.ev(Event::HotKeyResult(OpId(999_999), true))
        }),
        ("Taken", |h| h.ev(Event::HotKeyResult(OpId(999_999), false))),
        ("HotKeyLost", |h| h.ev(Event::HotKeyLost)),
        ("HotKeyPressed", |h| h.ev(Event::HotKeyPressed)),
    ];
    for (name, e) in answer_cells {
        let mut h = recording();
        let before = h.s.shortcut.clone();
        assert!(e(&mut h).is_empty(), "Recording {name}");
        assert_eq!(h.s.shortcut, before, "Recording {name}");
    }
    // Taken: a stale Registered is ignored too.
    let mut h = taken();
    assert!(h.ev(Event::HotKeyResult(OpId(999_999), true)).is_empty());
    assert!(matches!(h.s.shortcut, Shortcut::Taken(_)));
}

// The "ignored" cells of the capture table, and the "nothing" cells of the drag table's `Idle` row.
#[test]
fn capture_and_drag_ignored_cells() {
    for ok in [true, false] {
        let mut h = H::shown();
        let before = h.s.cap(WindowId::Notch);
        assert!(
            h.ev(Event::CaptureResult(OpId(999_999), WindowId::Notch, ok))
                .is_empty()
        );
        assert_eq!(h.s.cap(WindowId::Notch), before, "Open answer {ok}");
        assert!(h.facts.is_empty());
    }
    let mut h = H::shown();
    h.ev(Event::Capability(
        Cap::CaptureExclusion,
        Capability::Missing("x"),
    ));
    h.ev(Event::ShareStarted);
    assert_eq!(h.s.cap(WindowId::Notch), CapSt::Refused);
    for ok in [true, false] {
        assert!(
            h.ev(Event::CaptureResult(OpId(999_999), WindowId::Notch, ok))
                .is_empty()
        );
        assert_eq!(
            h.s.cap(WindowId::Notch),
            CapSt::Refused,
            "Refused answer {ok}"
        );
    }
    type Cell = fn(&mut H) -> Vec<Effect>;
    let idle: [(&str, Cell); 5] = [
        ("M", |h| h.i(Intent::DragMoved { desktop_x: 1100.0 })),
        ("m", |h| h.i(Intent::DragMoved { desktop_x: 961.0 })),
        ("R", |h| h.i(Intent::Released)),
        ("L", |h| h.i(Intent::PointerLost)),
        ("X", |h| h.ev(Event::NotchClosed)),
    ];
    for (name, e) in idle {
        let mut h = H::shown();
        assert!(!kinds(&e(&mut h)).contains(&"Set"), "Idle {name}");
        assert!(!kinds(&h.eff).contains(&"GrabEscape"), "Idle {name}");
        assert_eq!(h.s.drag, Drag::Idle, "Idle {name}");
    }
}

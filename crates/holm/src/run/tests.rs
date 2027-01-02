//! The program rows of `overlay-window.md` *Tests*: "OVL-003 area before the move" with a scripted platform, and the
//! present loop's counting.

use std::cell::RefCell;
use std::rc::Rc;

use super::*;
use holm_base::msg::OpId;
use holm_base::screen::Screen;
use holm_core::overlay::NotchFrame;
use holm_platform::{Done, ScreenId};

type Log = Rc<RefCell<Vec<String>>>;

struct P(Log);
impl Topics for P {
    fn want(&self, _: Topic, _: bool) -> Done {
        Ok(None)
    }
}
impl OverlayWindow for P {
    fn place(&self, w: WindowId, r: Rect) -> Done {
        self.0.borrow_mut().push(format!("place {w:?} {}", r.width));
        Ok(None)
    }
    fn set_hit_rect(&self, w: WindowId, _: Rect) -> Done {
        self.0.borrow_mut().push(format!("hit {w:?}"));
        Ok(None)
    }
    fn show(&self, w: WindowId) -> Done {
        self.0.borrow_mut().push(format!("show {w:?}"));
        Ok(None)
    }
}
impl Keyboard for P {
    fn register_hot_key(&self, _: OpId, _: holm_platform::HotKeyCombo) -> Done {
        Ok(None)
    }
}

struct W {
    log: Log,
    answers: Vec<Presented>,
}
impl Windows for W {
    fn create(&mut self, id: WindowId, _: WindowKind) -> Result<(), &'static str> {
        self.log.borrow_mut().push(format!("create {id:?}"));
        Ok(())
    }
    fn destroy(&mut self, id: WindowId) {
        self.log.borrow_mut().push(format!("destroy {id:?}"));
    }
    fn present(&mut self, id: WindowId, _: &[u8], area: Rect, _: &[Rect]) -> Presented {
        self.log
            .borrow_mut()
            .push(format!("present {id:?} {}", area.width));
        if self.answers.is_empty() {
            Presented::Done
        } else {
            self.answers.remove(0)
        }
    }
}

fn screen() -> Screen {
    Screen {
        id: ScreenId("A".into()),
        name: None,
        x: 0,
        y: 0,
        width: 1920,
        height: 1080,
        work: Rect {
            x: 0,
            y: 0,
            width: 1920,
            height: 1040,
        },
        scaling: 1.0,
        refresh_mhz: None,
        primary: true,
    }
}

/// The core as the program drives it: one batch, the window effects, then the view's present.
struct Prog {
    core: holm_core::Core,
    run: Runner,
    p: P,
    w: W,
    t: u64,
}

impl Prog {
    fn new() -> Self {
        let log: Log = Rc::default();
        Prog {
            core: holm_core::Core::new(),
            run: Runner::default(),
            p: P(log.clone()),
            w: W {
                log,
                answers: vec![],
            },
            t: 0,
        }
    }
    fn send(&mut self, e: holm_core::Event) {
        let mut queue = vec![e];
        while let Some(e) = queue.pop() {
            self.t += 1;
            let now = holm_base::msg::Now {
                mono: holm_base::msg::Mono(self.t),
                wall: holm_base::msg::Wall(0),
            };
            let out = self.core.handle(e, now, holm_base::msg::Seed([0; 32]));
            let batch: Vec<Effect> = out
                .into_iter()
                .filter_map(|e| match e {
                    holm_core::Effect::Overlay(x) => Some(x),
                    _ => None,
                })
                .collect();
            let (views, back) = self.run.carry_out(batch, &mut self.w, &self.p);
            for v in views {
                if let Effect::Frame(NotchFrame { buffer, .. }) = v {
                    let buf = vec![0u8; (buffer.width * buffer.height * 4) as usize];
                    let r = self
                        .run
                        .present(&mut self.w, WindowId::Notch, &buf, buffer, &[buffer]);
                    assert_eq!(r, After::Nothing);
                }
            }
            queue.extend(back.into_iter().map(holm_core::Event::Overlay));
        }
    }
    fn log(&self) -> Vec<String> {
        self.p.0.borrow().clone()
    }
}

#[test]
fn ovl_003_area_before_the_move() {
    let mut g = Prog::new();
    g.send(holm_core::Event::Overlay(Event::ScreensChanged(vec![
        screen(),
    ])));
    g.send(holm_core::Event::System(
        holm_core::common::SystemEvent::Started,
    ));
    let start = g.log();
    assert_eq!(
        start.first().map(String::as_str),
        Some("create Notch"),
        "{start:?}"
    );
    let hit = start.iter().position(|l| l == "hit Notch").unwrap();
    let pres = start.iter().position(|l| l.starts_with("present")).unwrap();
    let show = start.iter().position(|l| l == "show Notch").unwrap();
    assert!(hit < pres && show < pres, "{start:?}");
    g.p.0.borrow_mut().clear();
    let open = holm_view::motion::Shape {
        w: 520.0,
        h: 190.0,
        radius: 24.0,
        ear: 10.0,
        scale: 1.0,
        lean: 0.0,
    };
    let closed = holm_view::motion::Shape {
        w: 185.0,
        h: 32.0,
        radius: 10.0,
        ear: 10.0,
        scale: 1.0,
        lean: 0.0,
    };
    g.send(holm_core::Event::Overlay(Event::ShapeMoving {
        from: closed,
        to: open,
    }));
    let l = g.log();
    let place = l.iter().position(|x| x.starts_with("place Notch")).unwrap();
    let hit = l.iter().position(|x| x == "hit Notch").unwrap();
    let pres = l
        .iter()
        .position(|x| x.starts_with("present Notch"))
        .unwrap();
    assert!(
        place < pres && hit < pres,
        "SetHitRect before the first present of the move: {l:?}"
    );
}

#[test]
fn three_failures_in_a_row_give_present_failed() {
    let mut r = Runner::default();
    let answers = vec![
        Presented::Failed,
        Presented::Failed,
        Presented::Done,
        Presented::Failed,
        Presented::Failed,
        Presented::Failed,
    ];
    let mut w = W {
        log: Rc::default(),
        answers,
    };
    let a = Rect {
        x: 0,
        y: 0,
        width: 1,
        height: 1,
    };
    let mut go = || r.present(&mut w, WindowId::Notch, &[0; 4], a, &[a]);
    assert_eq!(go(), After::Retry);
    assert_eq!(go(), After::Retry);
    assert_eq!(go(), After::Nothing, "a Done sets the count to zero");
    assert_eq!(go(), After::Retry);
    assert_eq!(go(), After::Retry);
    assert_eq!(go(), After::Event(Event::PresentFailed(WindowId::Notch)));
}

#[test]
fn not_yet_is_tried_50_times_then_counts_as_failed() {
    let mut r = Runner::default();
    let mut w = W {
        log: Rc::default(),
        answers: vec![Presented::NotYet; 150],
    };
    let a = Rect {
        x: 0,
        y: 0,
        width: 1,
        height: 1,
    };
    let mut events = 0;
    for _ in 0..150 {
        if let After::Event(Event::PresentFailed(_)) =
            r.present(&mut w, WindowId::Notch, &[0; 4], a, &[a])
        {
            events += 1;
        }
    }
    assert_eq!(
        events, 1,
        "the 50th NotYet counts as one Failed; three of them give PresentFailed"
    );
}

#[test]
fn answers_without_op_get_the_op_of_their_effect() {
    let mut r = Runner::default();
    let log: Log = Rc::default();
    let mut w = W {
        log: log.clone(),
        answers: vec![],
    };
    let rect = Rect {
        x: 0,
        y: 0,
        width: 5,
        height: 5,
    };
    r.carry_out(
        vec![Effect::SetHitRect(OpId(7), WindowId::Notch, rect)],
        &mut w,
        &P(log),
    );
    assert_eq!(
        r.translate(PlatformEvent::HitAreaSet(WindowId::Notch, false)),
        Some(Event::HitAreaSet(OpId(7), false))
    );
    assert_eq!(
        r.translate(PlatformEvent::HitAreaSet(WindowId::Notch, true)),
        None,
        "no effect waits"
    );
    // A refused TakeKeyboard (the default `Unsupported`) answers at once.
    let (_, back) = r.carry_out(
        vec![Effect::TakeKeyboard(OpId(9), WindowId::Notch)],
        &mut w,
        &P(Rc::default()),
    );
    assert_eq!(back, [Event::KeyboardGranted(OpId(9), false)]);
}

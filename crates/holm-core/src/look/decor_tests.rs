//! Core tests of `winter-and-verity.md` *Tests*: fake clock, fixed `Seed`, fixed `Floor` intents.

use super::decor::*;
use super::{Effect, Raised, TimerKey};
use crate::common::{Ctx, Ops, Out, Seed};
use crate::facts::AreaId;
use crate::scheduler::{Due, Scheduler, Time};
use holm_base::msg::{Mono, Now, Wall};
use holm_tools::weather::Kind;
use holm_view::decor::{Eyes, Mouth, Sleigh, Sparkle};

struct T {
    d: Decor,
    ops: Ops,
    sched: Scheduler<TimerKey>,
    now: Now,
    out: Vec<Effect>,
}

/// Wall time of a UTC (= local, offset 0) date and time.
fn at(y: i64, mo: i64, d: i64, h: i64, mi: i64, s: i64) -> Wall {
    Wall(holm_base::time::ticks_to_wall(
        holm_base::time::ticks_of(y, mo, d, h, mi, s, 0).unwrap(),
    ))
}

impl T {
    fn new(wall: Wall, s: Settings, fed: Option<Wall>) -> Self {
        let mut t = T {
            d: Decor::default(),
            ops: Ops::default(),
            sched: Scheduler::default(),
            now: Now {
                mono: Mono(1_000_000),
                wall,
            },
            out: Vec::new(),
        };
        t.ev(In::Started {
            settings: s,
            fed,
            sleigh: None,
            offset: 0,
        });
        t
    }
    fn on(wall: Wall) -> Self {
        let mut t = T::new(
            wall,
            Settings {
                show: true,
                ..Settings::default()
            },
            Some(wall),
        );
        t.ev(In::Spot(Spot::Open));
        t.ev(In::Floor(Some(Floor {
            width: 480.0,
            controls: vec![],
        })));
        t
    }
    fn call(&mut self, f: impl FnOnce(&mut Decor, &mut Ctx<'_, Effect, TimerKey>)) {
        let mut c = Ctx::new(AreaId::Look, self.now, Seed([7; 32]), &mut self.ops);
        f(&mut self.d, &mut c);
        let (effects, timers, _) = c.into_parts();
        for (k, d) in timers {
            match d {
                Some(d) => self.sched.arm(k, d),
                None => self.sched.disarm(&k),
            }
        }
        self.out.extend(effects.into_iter().filter_map(|e| match e {
            Out::Own(e) => Some(e),
            Out::System(_) => None,
        }));
    }
    fn ev(&mut self, e: In) {
        self.call(|d, c| d.handle(c, e));
    }
    /// Advances the fake clock in 1 ms steps of wall and mono alike, firing due timers.
    fn run(&mut self, ms: u64) {
        let end = self.now.mono.0 + ms;
        while self.now.mono.0 < end {
            let next = self
                .sched
                .wake(self.now)
                .map_or(end, |m| m.0.clamp(self.now.mono.0, end));
            let step = next.max(self.now.mono.0) - self.now.mono.0;
            self.now.mono.0 += step;
            self.now.wall.0 += step as i64;
            let due = self.sched.take_due(self.now);
            if due.is_empty() && step == 0 {
                self.now.mono.0 += 1;
                self.now.wall.0 += 1;
            }
            for k in due {
                self.call(|d, c| d.timer(c, k));
            }
        }
    }
    fn view(&self) -> holm_view::decor::DecorView {
        self.d.view(self.now)
    }
    fn armed(&self, k: TimerKey) -> Option<Due> {
        self.sched.get(&k).copied()
    }
    fn saves(&self, name: &str) -> usize {
        self.out
            .iter()
            .filter(|e| matches!(e, Effect::Save(n, _) if *n == name))
            .count()
    }
}

fn settings(json: &str) -> Settings {
    Settings::of(&holm_data::settings::read(json.as_bytes()).unwrap().doc)
}

/// DSN-016: `{"Verity":true}` shows nothing; on, off, on sets `VerityFedAt` once; sync sends no `Counted`.
#[test]
fn dsn016_moves_in() {
    let noon = at(2026, 6, 1, 12, 0, 0);
    let s = settings(r#"{"Verity":true}"#);
    assert!(!s.show);
    let mut t = T::new(noon, s.clone(), None);
    t.ev(In::Spot(Spot::Open));
    assert!(!t.view().verity_room && t.view().verity.is_none());
    let on = Settings {
        show: true,
        ..s.clone()
    };
    for set in [on.clone(), s.clone(), on.clone()] {
        t.ev(In::Settings {
            settings: set,
            user: true,
        });
    }
    assert_eq!(t.saves("VerityFedAt"), 1, "arrives fed once");
    let counted = t
        .out
        .iter()
        .filter(|e| matches!(e, Effect::Raise(Raised::Counted("verity", 1))))
        .count();
    assert!(counted >= 1, "hub caps the count at 1");
    let mut t = T::new(noon, s, None);
    t.ev(In::Settings {
        settings: on,
        user: false,
    });
    assert!(t.view().verity_room);
    assert!(
        !t.out
            .iter()
            .any(|e| matches!(e, Effect::Raise(Raised::Counted(..)) | Effect::Save(..)))
    );
    assert_ne!(t.d.mood(t.now), Mood::Hungry, "never fed: not hungry");
}

/// DSN-017 mood table.
#[test]
fn dsn017_moods() {
    let h = |x: i64| x * 3_600_000;
    let now = Wall(h(12));
    assert_eq!(mood(false, true, 23, None, now), Mood::Dancing);
    assert_eq!(mood(false, false, 23, None, now), Mood::Asleep);
    assert_eq!(mood(false, false, 6, None, now), Mood::Asleep);
    assert_eq!(mood(false, false, 7, None, now), Mood::Awake);
    assert_eq!(mood(false, false, 12, Some(Wall(h(4))), now), Mood::Hungry);
    assert_eq!(mood(false, false, 12, Some(Wall(h(5))), now), Mood::Awake);
    assert_eq!(mood(true, true, 23, Some(Wall(0)), now), Mood::Happy);
    // 21:30 yawns, noon does not.
    let mut t = T::on(at(2026, 6, 1, 21, 30, 0));
    let mut yawned = false;
    for _ in 0..600 {
        t.run(100);
        yawned |= matches!(t.view().verity.unwrap().mouth, Mouth::Yawn(_));
    }
    assert!(yawned, "21:30: yawns");
    let mut t = T::on(at(2026, 6, 1, 12, 0, 0));
    for _ in 0..600 {
        t.run(100);
        assert!(
            !matches!(t.view().verity.unwrap().mouth, Mouth::Yawn(_)),
            "noon: no yawn"
        );
    }
}

/// DSN-018: asleep eyes shut, "z", no blink; a blink ends after 140 ms with Animations off; unseen: no tick.
#[test]
fn dsn018_face() {
    let mut t = T::on(at(2026, 6, 1, 23, 30, 0));
    for _ in 0..100 {
        t.run(100);
        let v = t.view().verity.unwrap();
        assert_eq!(v.eyes, Eyes::Shut);
        assert!(v.zzz);
    }
    let mut t = T::on(at(2026, 6, 1, 12, 0, 0));
    t.ev(In::Animations(false));
    let (mut run, mut blinks) = (0, 0);
    for _ in 0..8000 {
        t.run(1);
        if t.view().verity.unwrap().eyes == Eyes::Shut {
            run += 1;
        } else if run > 0 {
            assert_eq!(run, 140, "a blink lasts 140 ms");
            blinks += 1;
            run = 0;
        }
    }
    assert!(blinks >= 1, "blinks with Animations off");
    assert!(!matches!(
        t.armed(TimerKey::VerityTick),
        Some(Due::Every { .. })
    ));
    t.ev(In::Spot(Spot::Elsewhere));
    assert!(
        t.armed(TimerKey::VerityTick).is_none(),
        "not seen: nothing armed"
    );
    assert!(t.view().verity.is_none());
}

fn row(t: &mut T, controls: Vec<(f32, f32)>, width: f32) {
    t.ev(In::Floor(Some(Floor { width, controls })));
}

/// DSN-020 line 1: controls 100 to 380 in 480.
#[test]
fn dsn020_keeps_to_her_stretch() {
    for px in [None, Some(50.0), Some(240.0), Some(450.0)] {
        let mut t = T::on(at(2026, 6, 1, 12, 0, 0));
        row(&mut t, vec![(100.0, 380.0)], 480.0);
        t.ev(In::Pointer(Pointer::Moved(px.map(|x| (x, 5.0)))));
        t.run(2000);
        for _ in 0..1800 {
            t.run(33);
            let b = t.d.body;
            assert!(
                b.x <= 85.0 || b.x >= 395.0,
                "middle {} with pointer {px:?}",
                b.x
            );
            assert!(b.lift <= 16.0);
        }
    }
}

/// DSN-020 line 2: a free row and two minutes.
#[test]
fn dsn020_roams() {
    let mut t = T::on(at(2026, 6, 1, 12, 0, 0));
    let (mut lo, mut hi, mut top) = (f32::MAX, f32::MIN, 0.0f32);
    for _ in 0..3640 {
        t.run(33);
        let b = t.d.body;
        assert!((15.0..=465.0).contains(&b.x));
        lo = lo.min(b.x);
        hi = hi.max(b.x);
        top = top.max(b.lift);
    }
    assert!(hi - lo > 150.0, "covers {}", hi - lo);
    assert!(top > 10.0);
}

/// DSN-020 line 3: a 44 px seat never moves her sideways; a row shrinking to 100 keeps her inside.
#[test]
fn dsn020_seat_and_shrink() {
    let mut t = T::on(at(2026, 6, 1, 12, 0, 0));
    row(&mut t, vec![], 44.0);
    t.run(100);
    let x = t.d.body.x;
    for _ in 0..1000 {
        t.run(33);
        assert_eq!(t.d.body.x, x);
    }
    let mut t = T::on(at(2026, 6, 1, 12, 0, 0));
    t.run(5000);
    row(&mut t, vec![], 100.0);
    for _ in 0..300 {
        t.run(33);
        assert!((15.0..=85.0).contains(&t.d.body.x), "{}", t.d.body.x);
    }
}

/// DSN-020 line 4: 20 s of layout, with and without music, no overlap after 3 s.
#[test]
fn dsn020_no_overlap() {
    for music in [false, true] {
        let mut t = T::on(at(2026, 6, 1, 12, 0, 0));
        t.ev(In::Music(music));
        let controls = vec![(40.0, 70.0), (200.0, 260.0), (400.0, 440.0)];
        row(&mut t, controls.clone(), 480.0);
        t.run(3000);
        for _ in 0..520 {
            t.run(33);
            let b = t.d.body;
            for &(l, r) in &controls {
                assert!(b.x + 15.0 <= l || b.x - 15.0 >= r, "overlap at {}", b.x);
            }
        }
    }
}

/// DSN-021 line 1: hungry, fed: eats within 8 s.
#[test]
fn dsn021_feed() {
    let noon = at(2026, 6, 1, 12, 0, 0);
    let mut t = T::new(
        noon,
        Settings {
            show: true,
            ..Settings::default()
        },
        Some(Wall(noon.0 - 9 * 3_600_000)),
    );
    t.ev(In::Spot(Spot::Open));
    row(&mut t, vec![], 480.0);
    assert_eq!(t.d.mood(t.now), Mood::Hungry);
    assert_eq!(t.view().verity.unwrap().mouth, Mouth::Pout);
    t.ev(In::Feed);
    t.ev(In::Feed);
    let mut ate = None;
    for i in 0..240 {
        t.run(33);
        if ate.is_none() && t.saves("VerityFedAt") == 1 {
            ate = Some(i);
        }
    }
    assert!(ate.is_some(), "ate within 8 s");
    assert_eq!(t.saves("VerityFedAt"), 1, "a second Feed does nothing");
    assert_ne!(t.d.mood(t.now), Mood::Hungry);
    // Animations off: eats at once.
    t.ev(In::Animations(false));
    let before = t.saves("VerityFedAt");
    t.ev(In::Feed);
    assert_eq!(t.saves("VerityFedAt"), before + 1);
    assert_eq!(t.view().verity.unwrap().eyes, Eyes::Happy);
}

fn drag(t: &mut T, from: f32, to: f32, steps: u32, ms: u64) {
    t.ev(In::Pointer(Pointer::Pressed(from, 12.3)));
    for i in 1..=steps {
        t.run(ms);
        let x = from + (to - from) * i as f32 / steps as f32;
        t.ev(In::Pointer(Pointer::Moved(Some((x, 12.3)))));
    }
}

/// DSN-021 line 2: dropped on the controls, she hops off within 5 s, upright, at most 6 px a frame.
#[test]
fn dsn021_dropped_on_controls() {
    let mut t = T::on(at(2026, 6, 1, 12, 0, 0));
    let controls = vec![(100.0, 380.0)];
    row(&mut t, controls, 480.0);
    t.run(500);
    let x = t.d.body.x;
    drag(&mut t, x, 240.0, 10, 20);
    t.run(200);
    t.ev(In::Pointer(Pointer::Released));
    let mut last = t.d.body.x;
    for _ in 0..150 {
        t.run(33);
        assert!(
            (t.d.body.x - last).abs() <= 6.0,
            "jumped {}",
            t.d.body.x - last
        );
        last = t.d.body.x;
    }
    let b = t.d.body;
    assert!(b.x <= 85.0 || b.x >= 395.0);
    assert_eq!(b.angle, 0.0);
    // Animations off: put at once on the floor.
    t.ev(In::Animations(false));
    drag(&mut t, b.x, 240.0, 3, 20);
    t.ev(In::Pointer(Pointer::Released));
    assert!(t.d.body.x <= 85.0 || t.d.body.x >= 395.0);
    assert_eq!(t.d.body.lift, 0.0);
}

/// DSN-021 line 3: thrown at 900 px/s she stays in the row and ends still and upright.
#[test]
fn dsn021_thrown() {
    let mut t = T::on(at(2026, 6, 1, 12, 0, 0));
    t.run(300);
    let x = t.d.body.x;
    drag(&mut t, x, x - 200.0, 20, 10);
    t.ev(In::Pointer(Pointer::Released));
    assert_eq!(t.d.body.phase, Phase::Flying);
    assert_eq!(t.d.body.vx, -900.0);
    for _ in 0..200 {
        t.run(33);
        let b = t.d.body;
        assert!((15.0..=465.0).contains(&b.x) && (0.0..=16.0).contains(&b.lift));
    }
    let b = t.d.body;
    assert!(matches!(
        b.phase,
        Phase::Resting { .. } | Phase::Hopping { .. } | Phase::Somersault { .. }
    ));
    assert!(b.vx == 0.0 && b.vy == 0.0);
    // Resting more than 80 ms before letting go drops her.
    let x = t.d.body.x;
    drag(&mut t, x, x + 100.0, 10, 10);
    t.run(100);
    t.ev(In::Pointer(Pointer::Released));
    assert_eq!((t.d.body.vx, t.d.body.vy), (0.0, 0.0));
}

/// DSN-021 line 4: the hint, and it is in every catalogue.
#[test]
fn dsn021_hint() {
    let t = T::on(at(2026, 6, 1, 12, 0, 0));
    let hint = t.view().verity.unwrap().hint;
    for lang in ["de", "fr", "it", "es", "gsw"] {
        let c = holm_view::catalogue::Catalogue::load(lang);
        assert_ne!(hint.say(&c), hint.key, "{lang}");
    }
}

/// DSN-022: 80 to 95 % once, 95 to 100 nothing; reactions set cues.
#[test]
fn dsn022_reactions() {
    let mut t = T::on(at(2026, 6, 1, 12, 0, 0));
    let eyes = |t: &T| t.view().verity.unwrap().eyes;
    t.ev(In::Volume {
        level: 95,
        muted: false,
    });
    assert_ne!(eyes(&t), Eyes::Round, "first volume only sets the last one");
    t.ev(In::Volume {
        level: 80,
        muted: false,
    });
    t.ev(In::Volume {
        level: 95,
        muted: false,
    });
    assert_eq!(eyes(&t), Eyes::Round);
    assert!(matches!(t.d.body.phase, Phase::Somersault { .. }), "leaps");
    t.run(2000);
    t.ev(In::Volume {
        level: 100,
        muted: false,
    });
    assert_ne!(eyes(&t), Eyes::Round);
    t.ev(In::Volume {
        level: 95,
        muted: true,
    });
    t.ev(In::Volume {
        level: 95,
        muted: false,
    });
    assert_eq!(eyes(&t), Eyes::Round, "muted counts as 0");
    t.run(2000);
    t.ev(In::MessageHeard);
    assert_eq!(t.view().verity.unwrap().mouth, Mouth::Oh);
    t.run(2000);
    t.ev(In::Achievement);
    let v = t.view().verity.unwrap();
    assert_eq!((v.eyes, v.mouth), (Eyes::Happy, Mouth::OpenSmile));
    assert!(v.hearts.is_some());
    t.run(1700);
    assert_ne!(
        t.view().verity.unwrap().eyes,
        Eyes::Happy,
        "cues last 1.6 s"
    );
}

/// DSN-023: greetings and names.
#[test]
fn dsn023_greeting() {
    assert_eq!(first_name("Anna Maria").as_deref(), Some("Anna"));
    assert_eq!(first_name("X_1"), None);
    assert_eq!(first_name("  Zoë  ").as_deref(), Some("Zoë"));
    assert_eq!(first_name("Jean-Luc O'Neil").as_deref(), Some("Jean-Luc"));
    assert_eq!(first_name("  Anna").as_deref(), Some("Anna"), "trimmed");
    assert_eq!(first_name("Anna\tMaria"), None, "a tab does not separate");
    assert_eq!(first_name("O\u{2019}Neil"), None);
    assert_eq!(first_name("Rene\u{301}"), None, "combining mark");
    assert_eq!(first_name(&"a".repeat(21)), None);
    assert_eq!(first_name(&"a".repeat(20)).map(|s| s.len()), Some(20));
    assert_eq!(first_name(""), None);
    assert_eq!(greeting_key(4), "Hello, night owl");
    assert_eq!(greeting_key(5), "Good morning");
    assert_eq!(greeting_key(12), "Good afternoon");
    assert_eq!(greeting_key(18), "Good evening");
    assert_eq!(greeting_key(23), "Hello, night owl");
    let mut t = T::on(at(2026, 6, 1, 9, 0, 0));
    t.ev(In::ProfileName(Some("Anna Maria".into())));
    let c = holm_view::catalogue::Catalogue::load("en");
    assert_eq!(t.view().greeting.unwrap().say(&c), "Good morning, Anna");
    let mut t = T::on(at(2026, 6, 1, 23, 30, 0));
    t.ev(In::ProfileName(Some("Anna".into())));
    assert_eq!(t.view().greeting.unwrap().say(&c), "Hello, night owl");
}

/// DSN-025: dates, the old fixture, and each switch.
#[test]
fn dsn025_when() {
    let all = |w: Wall| -> Vec<u8> {
        let t = T::new(w, Settings::default(), None);
        (0..16).filter(|&b| t.d.on(b, w)).collect()
    };
    assert!(all(at(2026, 11, 30, 23, 59, 59)).is_empty());
    assert_eq!(
        all(at(2026, 12, 1, 0, 0, 0)),
        vec![0, 1, 2, 3, 5, 6, 7, 8, 9, 12, 13, 14, 15]
    );
    assert_eq!(all(at(2027, 1, 1, 0, 0, 5)), vec![9, 10]);
    assert_eq!(all(at(2027, 1, 1, 0, 0, 30)), vec![9]);
    assert!(all(at(2027, 1, 1, 0, 1, 0)).is_empty());
    let s = settings(r#"{"WinterMode":1,"WinterFeatures":50}"#);
    let dec = at(2026, 12, 5, 12, 0, 0);
    let t = T::new(dec, s.clone(), None);
    assert_eq!(
        (0..16).filter(|&b| t.d.on(b, dec)).collect::<Vec<_>>(),
        vec![1, 5]
    );
    assert!(t.view().logo_hat);
    assert_eq!(
        settings(r#"{"WinterFeatures":16}"#).bits & 0xFFEF,
        0,
        "16 is ignored"
    );
    // Each switch off: only its effect goes.
    for b in [0u8, 1, 2, 3, 5, 6, 7, 8, 9, 12, 13, 14, 15] {
        let bits = holm_view::decor::WINTER_DEFAULT & !(1 << b);
        let t = T::new(
            dec,
            Settings {
                bits,
                ..Settings::default()
            },
            None,
        );
        for o in [0u8, 1, 2, 3, 5, 6, 7, 8, 9, 12, 13, 14, 15] {
            assert_eq!(t.d.on(o, dec), o != b);
        }
    }
    let t = T::new(
        dec,
        Settings {
            logo_hat: false,
            ..Settings::default()
        },
        None,
    );
    assert!(!t.view().logo_hat && t.d.on(5, dec));
    assert_eq!(
        holm_view::decor::winter_reset(0).0,
        holm_view::decor::WINTER_DEFAULT
    );
    assert_eq!(
        holm_view::decor::winter_reset(16 | 1 << 20).0,
        65535 | 1 << 20
    );
}

/// DSN-026: 19 flakes when cloudy; snow off keeps edge and lights; a closed window stops its frames.
#[test]
fn dsn026_snow() {
    let dec = at(2026, 12, 5, 12, 0, 0);
    let mut t = T::new(dec, Settings::default(), None);
    t.ev(In::Weather(Some(Kind::Cloudy)));
    t.ev(In::Spot(Spot::Open));
    let s = t.view().notch.unwrap();
    assert_eq!(s.flakes.as_ref().unwrap().n, 19);
    assert!(s.edge && s.lights);
    t.ev(In::Weather(Some(Kind::Rain)));
    assert_eq!(t.view().notch.unwrap().flakes.unwrap().n, 11);
    t.ev(In::Weather(None));
    assert_eq!(t.view().notch.unwrap().flakes.unwrap().n, 44);
    assert!(matches!(
        t.armed(TimerKey::DecorFrame),
        Some(Due::Every { period: 33, .. })
    ));
    t.ev(In::Settings {
        settings: Settings {
            bits: holm_view::decor::WINTER_DEFAULT & !1,
            ..Settings::default()
        },
        user: true,
    });
    let s = t.view().notch.unwrap();
    assert!(s.flakes.is_none() && s.edge && s.lights);
    assert!(t.armed(TimerKey::DecorFrame).is_none());
    // Animations off: still.
    let mut t = T::new(dec, Settings::default(), None);
    t.ev(In::Spot(Spot::Open));
    t.ev(In::Animations(false));
    let a = t.view();
    t.run(1000);
    assert_eq!(a.notch, t.view().notch, "two equal pictures a second apart");
    assert!(t.armed(TimerKey::DecorFrame).is_none());
    // The window: seen while open, not minimised, not locked.
    let mut t = T::new(dec, Settings::default(), None);
    t.ev(In::Hub {
        open: true,
        minimized: false,
        locked: false,
    });
    assert!(t.view().window.is_some() && t.armed(TimerKey::DecorFrame).is_some());
    t.run(500);
    let t1 = t.view().window.unwrap().flakes.unwrap().t;
    assert!((t1 - 0.5).abs() < 0.01);
    t.ev(In::Hub {
        open: false,
        minimized: false,
        locked: false,
    });
    assert!(t.view().window.is_none() && t.armed(TimerKey::DecorFrame).is_none());
    t.ev(In::Hub {
        open: true,
        minimized: true,
        locked: false,
    });
    assert!(t.view().window.is_none());
    // Made once per run, from the seed: x of flake i in (i/44, (i+1)/44).
    t.ev(In::Hub {
        open: true,
        minimized: false,
        locked: false,
    });
    let f = t.view().window.unwrap().flakes.unwrap();
    for (i, k) in f.all.iter().enumerate() {
        assert!(k.x >= i as f32 / 44.0 && k.x <= (i + 1) as f32 / 44.0);
        assert!((14.0..=33.0).contains(&k.speed) && (0.7..=1.85).contains(&k.size));
    }
}

/// DSN-027: countdown texts.
#[test]
fn dsn027_countdown() {
    let c = holm_view::catalogue::Catalogue::load("en");
    let text = |w: Wall| {
        let mut t = T::new(w, Settings::default(), None);
        t.ev(In::Spot(Spot::Open));
        t.view().countdown.map(|x| x.say(&c))
    };
    assert_eq!(
        text(at(2026, 12, 31, 23, 59, 12)).as_deref(),
        Some("New Year in 00:00:48")
    );
    assert_eq!(
        text(Wall(at(2026, 12, 31, 23, 59, 12).0 + 1)).as_deref(),
        Some("New Year in 00:00:48"),
        "rounded up"
    );
    assert_eq!(
        text(at(2026, 12, 31, 0, 0, 0)).as_deref(),
        Some("New Year in 24:00:00")
    );
    assert_eq!(
        text(at(2027, 1, 1, 0, 0, 10)).as_deref(),
        Some("Happy New Year!")
    );
    assert_eq!(text(at(2027, 1, 1, 0, 1, 0)), None);
    assert_eq!(text(at(2026, 12, 30, 12, 0, 0)), None);
    // The step timer ticks every second on 31 December while open.
    let mut t = T::new(at(2026, 12, 31, 23, 59, 12), Settings::default(), None);
    t.ev(In::Spot(Spot::Open));
    assert_eq!(
        t.armed(TimerKey::DecorStep),
        Some(Due::wall(at(2026, 12, 31, 23, 59, 13), 0))
    );
    t.run(48_000);
    assert_eq!(t.view().countdown.unwrap().key, "Happy New Year!");
    t.run(60_000);
    assert!(t.view().countdown.is_none());
}

/// DSN-028: the sleigh runs once a day; sparkle at 00:00:03 and no snow.
#[test]
fn dsn028_sleigh_and_sparkle() {
    let eve = at(2026, 12, 24, 18, 0, 0);
    let mut t = T::new(eve, Settings::default(), None);
    t.ev(In::Spot(Spot::Open));
    assert!(matches!(t.view().sleigh, Some(Sleigh::At(_))));
    t.run(1000);
    t.ev(In::Spot(Spot::Elsewhere));
    t.ev(In::Spot(Spot::Open));
    assert!(
        t.view().sleigh.is_none(),
        "closing ends it; not again that day"
    );
    assert_eq!(t.saves("WinterSleighSeen"), 1);
    assert!(
        t.out
            .contains(&Effect::Save("WinterSleighSeen", "2026-12-24".into()))
    );
    let mut t = T::new(at(2027, 1, 1, 0, 0, 3), Settings::default(), None);
    t.ev(In::Spot(Spot::Open));
    let v = t.view();
    assert!(matches!(v.sparkle, Some(Sparkle::At(s)) if (s - 3.0).abs() < 0.01));
    assert!(v.notch.is_none(), "no snow");
    t.run(7000);
    assert!(t.view().sparkle.is_none());
}

/// Sleigh and sparkle end with Animations off: `DecorStep` due times.
#[test]
fn sleigh_sparkle_still() {
    let eve = at(2026, 12, 24, 18, 0, 0);
    let mut t = T::new(eve, Settings::default(), None);
    t.ev(In::Animations(false));
    t.ev(In::Spot(Spot::Open));
    assert_eq!(t.view().sleigh, Some(Sleigh::Still));
    assert_eq!(
        t.armed(TimerKey::DecorStep),
        Some(Due::wall(Wall(eve.0 + 6000), 0))
    );
    assert!(t.armed(TimerKey::DecorFrame).is_none());
    t.run(6000);
    assert!(t.view().sleigh.is_none());
    let mut t = T::new(at(2027, 1, 1, 0, 0, 3), Settings::default(), None);
    t.ev(In::Animations(false));
    t.ev(In::Spot(Spot::Open));
    assert_eq!(t.view().sparkle, Some(Sparkle::Still));
    assert_eq!(
        t.armed(TimerKey::DecorStep),
        Some(Due::wall(at(2027, 1, 1, 0, 0, 10), 0))
    );
    t.run(7000);
    assert!(t.view().sparkle.is_none());
}

/// DSN-029: ribbon in December, accent on 1 January; candle; the `WinterColours` fact.
#[test]
fn dsn029_touches() {
    let t = T::new(at(2026, 12, 5, 12, 0, 0), Settings::default(), None);
    let v = t.view();
    assert!(v.ribbon && v.candle && v.frost);
    assert!(t.out.contains(&Effect::Raise(Raised::WinterColours(true))));
    let t = T::new(at(2027, 1, 1, 0, 0, 5), Settings::default(), None);
    assert!(!t.view().ribbon && !t.view().candle);
    assert!(t.out.contains(&Effect::Raise(Raised::WinterColours(false))));
    let mut t = T::new(at(2026, 12, 31, 23, 59, 59), Settings::default(), None);
    t.run(1500);
    let n = t
        .out
        .iter()
        .filter(|e| matches!(e, Effect::Raise(Raised::WinterColours(_))))
        .count();
    assert_eq!(n, 2, "once at start, then on the change at midnight");
}

/// DSN-030: hats independent.
#[test]
fn dsn030_hats() {
    let dec = at(2026, 12, 5, 12, 0, 0);
    let mut t = T::on(dec);
    t.ev(In::Settings {
        settings: Settings {
            show: true,
            logo_hat: false,
            ..Settings::default()
        },
        user: false,
    });
    assert!(!t.view().logo_hat && t.view().verity.unwrap().hat);
    t.ev(In::Settings {
        settings: Settings {
            show: true,
            bits: holm_view::decor::WINTER_DEFAULT & !32,
            ..Settings::default()
        },
        user: false,
    });
    assert!(t.view().logo_hat && !t.view().verity.unwrap().hat);
}

/// DSN-031: one snowball on a pet; none with Animations off; prints every 8 px, at most 6.
#[test]
fn dsn031_snowball_and_prints() {
    let dec = at(2026, 12, 5, 12, 0, 0);
    let mut t = T::on(dec);
    t.run(300);
    let x = t.d.body.x;
    t.ev(In::Pointer(Pointer::Pressed(x, 10.0)));
    t.ev(In::Pointer(Pointer::Released));
    let (sx, sy) = t.view().snowball.unwrap();
    assert!((sx - x).abs() < 0.01 && (sy - 16.5).abs() < 0.01);
    assert!(t.view().verity.unwrap().hearts.is_some());
    t.run(800);
    assert!(t.view().snowball.is_none(), "one, 0.75 s");
    for _ in 0..3000 {
        t.run(33);
        assert!(t.view().prints.len() <= 6);
    }
    let mut t = T::on(dec);
    t.ev(In::Animations(false));
    let x = t.d.body.x;
    t.ev(In::Pointer(Pointer::Pressed(x, 10.0)));
    t.ev(In::Pointer(Pointer::Released));
    assert!(t.view().snowball.is_none() && t.view().verity.unwrap().hearts.is_none());
    assert_eq!(t.d.mood(t.now), Mood::Happy);
}

/// HUB-014: November nothing; the page's rows.
#[test]
fn hub014_page() {
    let mut t = T::new(
        at(2026, 11, 20, 12, 0, 0),
        Settings {
            show: true,
            ..Settings::default()
        },
        None,
    );
    t.ev(In::Spot(Spot::Open));
    t.ev(In::Hub {
        open: true,
        minimized: false,
        locked: false,
    });
    let v = t.view();
    assert!(
        v.notch.is_none()
            && v.window.is_none()
            && !v.village
            && !v.logo_hat
            && v.countdown.is_none()
    );
    assert!(t.armed(TimerKey::DecorFrame).is_none());
    use holm_view::decor::{WINTER_ROWS, WinterSwitch};
    assert_eq!(WINTER_ROWS.len(), 16);
    let bits: i32 = WINTER_ROWS
        .iter()
        .filter_map(|r| match r.2 {
            WinterSwitch::Bit(b) => Some(1 << b),
            WinterSwitch::LogoHat => None,
        })
        .sum();
    assert_eq!(bits, holm_view::decor::WINTER_DEFAULT);
}

/// Asleep with Animations off: the next `VerityTick` is at 7:00.
#[test]
fn mood_by_timer() {
    let mut t = T::on(at(2026, 6, 1, 23, 30, 0));
    t.ev(In::Animations(false));
    let Some(Due::Once {
        at: Time::Mono(m), ..
    }) = t.armed(TimerKey::VerityTick)
    else {
        panic!()
    };
    assert_eq!(m.0 - t.now.mono.0, 7 * 3_600_000 + 30 * 60_000);
    t.run(7 * 3_600_000 + 30 * 60_000 + 1);
    assert_eq!(t.d.mood(t.now), Mood::Awake);
    assert!(!t.view().verity.unwrap().zzz);
}

/// Frames at rest: nothing armed with the notch closed without her, Verity off, outside December.
#[test]
fn frames_at_rest() {
    let mut t = T::new(at(2026, 6, 1, 12, 0, 0), Settings::default(), None);
    for s in [Spot::ClosedRoom, Spot::Elsewhere, Spot::Open] {
        t.ev(In::Spot(s));
        assert!(t.armed(TimerKey::VerityTick).is_none() && t.armed(TimerKey::DecorFrame).is_none());
    }
    // Closed notch with both switches: a Once timer while still, `Every` only while hopping.
    let mut t = T::new(
        at(2026, 6, 1, 12, 0, 0),
        Settings {
            show: true,
            closed: true,
            ..Settings::default()
        },
        Some(at(2026, 6, 1, 11, 0, 0)),
    );
    t.ev(In::Spot(Spot::ClosedRoom));
    assert!(matches!(
        t.armed(TimerKey::VerityTick),
        Some(Due::Once { .. })
    ));
    let v = t.view().verity.unwrap();
    assert!(v.closed && !v.zzz && v.hearts.is_none());
    let mut hopped = false;
    for _ in 0..400 {
        t.run(33);
        hopped |= t.view().verity.unwrap().lift > 0.0;
    }
    assert!(hopped, "hops first after 3 to 9 s");
}

#[test]
fn non_finite_places_are_dropped() {
    let mut t = T::on(at(2026, 12, 10, 12, 0, 0));
    let before = t.view();
    t.ev(In::Pointer(Pointer::Pressed(f32::NAN, 0.0)));
    t.ev(In::Pointer(Pointer::Moved(Some((f32::INFINITY, 5.0)))));
    t.ev(In::Floor(Some(Floor {
        width: f32::NAN,
        controls: vec![],
    })));
    assert_eq!(t.view(), before);
}

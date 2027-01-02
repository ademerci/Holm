//! Core tests of `look.md`: DSN-002, DSN-003, DSN-004, DSN-007 (replace asks), DSN-024, S7, S8 and the state table.

use super::*;
use crate::common::{Ops, Out, Seed};
use crate::facts::AreaId;
use holm_base::msg::{Mono, Now, Wall};

struct T {
    s: State,
    ops: Ops,
}

impl T {
    fn new() -> Self {
        T {
            s: State::default(),
            ops: Ops::default(),
        }
    }
    fn input(&mut self, i: Input<'_, Event, TimerKey>) -> Vec<Out<Effect>> {
        let now = Now {
            mono: Mono(0),
            wall: Wall(0),
        };
        let mut c = Ctx::new(AreaId::Look, now, Seed([0; 32]), &mut self.ops);
        self.s.handle(&mut c, i);
        c.into_parts().0
    }
    fn ev(&mut self, e: Event) -> Vec<Effect> {
        own(self.input(Input::Own(e)))
    }
    fn started(design: &str, accent: &str) -> Self {
        let mut t = T::new();
        t.ev(Event::Started {
            settings: Some((design.into(), accent.into(), false)),
            designs: None,
        });
        t.ev(Event::FileChooser(true));
        t
    }
}

fn own(v: Vec<Out<Effect>>) -> Vec<Effect> {
    v.into_iter()
        .filter_map(|o| match o {
            Out::Own(e) => Some(e),
            Out::System(_) => None,
        })
        .collect()
}

fn op_of(e: &[Effect]) -> OpId {
    e.iter().find_map(Effect::starts).expect("an operation")
}

/// DSN-002: Neon click saves, banner, notch stays Classic; the page marks Neon when shown again.
#[test]
fn dsn002_choose_neon() {
    let mut t = T::started("", "");
    assert!(!t.s.page().restart_due);
    let e = t.ev(Event::ChooseDesign("neon".into()));
    assert!(e.contains(&Effect::Save("Design", "neon".into())));
    assert!(e.contains(&Effect::Raise(Raised::SettingsChanged("Design"))));
    assert_eq!(t.s.running().unwrap().design.id, "classic");
    t.ev(Event::PageShown);
    let p = t.s.page();
    assert_eq!((p.marked.as_deref(), p.restart_due), (Some("neon"), true));
    // Choosing the running design again: no banner.
    t.ev(Event::ChooseDesign("CLASSIC".into()));
    assert!(!t.s.page().restart_due);
}

/// DSN-002 banner cases of S6 step 6: an unknown saved id shows none until a change; a dot equal to the own accent.
#[test]
fn dsn002_banner_cases() {
    let t = T::started("gone", "");
    let p = t.s.page();
    assert!(p.load_failed && !p.restart_due);
    assert_eq!(t.s.running().unwrap().design.id, "classic");
    let mut t = T::started("classic", "");
    t.ev(Event::ChooseAccent(AccentChoice::Dot(0)));
    // Blue is Classic's own accent, but the toggle turns from green to blue (S3), so a restart changes the look.
    assert!(t.s.page().restart_due);
}

/// DSN-003: the three settings cases; settings that could not be loaded count as empty with no page message.
#[test]
fn dsn003_start() {
    let mut t = T::new();
    let e = t.ev(Event::Started {
        settings: Some((String::new(), String::new(), true)),
        designs: None,
    });
    assert_eq!(t.s.running().unwrap().design.id, "instrument");
    assert!(matches!(
        e[0],
        Effect::Raise(Raised::RunningLook {
            instrument: true,
            wash: false,
            ..
        })
    ));
    let mut t = T::new();
    t.ev(Event::Started {
        settings: Some(("neon".into(), String::new(), true)),
        designs: None,
    });
    assert_eq!(t.s.running().unwrap().design.id, "neon");
    let mut t = T::new();
    t.ev(Event::Started {
        settings: None,
        designs: None,
    });
    assert_eq!(t.s.running().unwrap().design.id, "classic");
    assert!(!t.s.page().load_failed);
    let mut t = T::new();
    let own = vec![(
        "ocean.json".into(),
        r#"{"name":"Ocean","base":"frosted"}"#.into(),
    )];
    let e = t.ev(Event::Started {
        settings: Some(("custom-ocean".into(), String::new(), false)),
        designs: Some(own),
    });
    assert_eq!(t.s.running().unwrap().design.name, "Ocean");
    assert!(matches!(
        e[0],
        Effect::Raise(Raised::RunningLook {
            backdrop: Backdrop::Acrylic,
            window_corners: None,
            ..
        })
    ));
    let mut t = T::new();
    let e = t.ev(Event::Started {
        settings: Some(("liquid".into(), String::new(), false)),
        designs: None,
    });
    assert!(matches!(
        e[0],
        Effect::Raise(Raised::RunningLook {
            backdrop: Backdrop::Blur,
            window_corners: Some(_),
            ..
        })
    ));
}

/// DSN-004 through the intents.
#[test]
fn dsn004_accent_intents() {
    let mut t = T::started("", "#FF9F0A");
    let r = t.s.running().unwrap();
    assert_eq!(
        (r.design.accent, r.design.toggle),
        (0xFFFF_9F0A, Some(0xFFFF_9F0A))
    );
    let e = t.ev(Event::ChooseAccent(AccentChoice::Hex("ff9f0a".into())));
    assert!(e.contains(&Effect::Save("AccentColor", "#FF9F0A".into())));
    assert!(
        t.ev(Event::ChooseAccent(AccentChoice::Hex("#12".into())))
            .is_empty()
    );
    assert_eq!(t.s.page().accent_text, "#FF9F0A");
    assert_eq!(t.s.page().dot, Some(4));
    t.ev(Event::ChooseAccent(AccentChoice::Own));
    assert!(t.s.page().restart_due);
    let e = t.ev(Event::AccentPicked(0xFF12_34AB));
    assert!(e.contains(&Effect::Save("AccentColor", "#1234AB".into())));
    assert_eq!(
        t.ev(Event::PickAccentFromScreen),
        [Effect::Raise(Raised::PickAccent)]
    );
}

fn import(t: &mut T, text: &str) -> Vec<Effect> {
    t.ev(Event::PageShown);
    t.ev(Event::DesignsLoaded(vec![(
        "ocean.json".into(),
        r#"{"name":"Ocean"}"#.into(),
    )]));
    let op = op_of(&t.ev(Event::ImportDesign));
    let op = op_of(&t.ev(Event::FilePicked {
        op,
        path: Some("x.json".into()),
    }));
    t.ev(Event::ImportRead {
        op,
        text: Ok(text.into()),
    })
}

/// S8 and DSN-007: a new design is written and chosen; a taken id asks; "no" changes nothing; "yes" replaces.
#[test]
fn s8_import() {
    let mut t = T::started("", "");
    let e = import(&mut t, r#"{"name":"Sea"}"#);
    let Effect::WriteDesign {
        op, file, replace, ..
    } = &e[0]
    else {
        panic!("{e:?}")
    };
    assert_eq!((file.as_str(), *replace), ("custom-sea.json", false));
    let e = t.ev(Event::DesignWritten {
        op: *op,
        result: Ok(()),
    });
    assert!(e.contains(&Effect::Save("Design", "custom-sea".into())));
    let p = t.s.page();
    assert_eq!(p.message, Some(Message::Imported("Sea".into())));
    assert!(p.restart_due && p.tiles.iter().any(|d| d.id == "custom-sea"));

    let mut t = T::started("", "");
    let e = import(&mut t, r#"{"name":"Ocean"}"#);
    assert_eq!(
        e,
        [Effect::Raise(Raised::AskReplace {
            name: "Ocean".into()
        })]
    );
    assert!(t.ev(Event::ReplaceAnswered(false)).is_empty());
    let e = import(&mut t, r#"{"name":"Ocean"}"#);
    assert_eq!(e.len(), 1);
    let e = t.ev(Event::ReplaceAnswered(true));
    let Effect::WriteDesign { file, replace, .. } = &e[0] else {
        panic!()
    };
    assert_eq!((file.as_str(), *replace), ("ocean.json", true));

    // A refused text: one line, nothing written.
    let mut t = T::started("", "");
    let e = import(&mut t, r#"{"name":"x","accent":"blue"}"#);
    assert!(e.is_empty());
    assert!(
        matches!(t.s.page().message, Some(Message::Refused(ref m)) if m.starts_with("\"accent\""))
    );
    // `Exists` from the disk asks as well.
    let mut t = T::started("", "");
    let e = import(&mut t, r#"{"name":"New"}"#);
    let op = op_of(&e);
    let e = t.ev(Event::DesignWritten {
        op,
        result: Err(WriteFail::Exists),
    });
    assert_eq!(
        e,
        [Effect::Raise(Raised::AskReplace { name: "New".into() })]
    );
}

/// S8 step 1: no import before the list, without the capability, or while one runs.
#[test]
fn s8_import_refused_when() {
    let mut t = T::started("", "");
    assert!(t.ev(Event::ImportDesign).is_empty(), "no list yet");
    t.ev(Event::DesignsLoadFailed);
    assert!(
        !t.ev(Event::ImportDesign).is_empty(),
        "a failed load counts as an empty list"
    );
    assert!(t.ev(Event::ImportDesign).is_empty(), "one runs");
    let mut t = T::started("", "");
    t.ev(Event::FileChooser(false));
    t.ev(Event::DesignsLoaded(vec![]));
    assert!(t.ev(Event::ImportDesign).is_empty());
    assert!(!t.s.page().can_import);
}

/// The state table: a dead worker in each state.
#[test]
fn state_table_worker_died() {
    let died = |t: &mut T, op| {
        t.input(Input::System(&SystemEvent::WorkerDied {
            worker: WorkerId::Disk,
            ops: vec![op],
        }));
    };
    let mut t = T::started("", "");
    t.ev(Event::DesignsLoaded(vec![]));
    let op = op_of(&t.ev(Event::ImportDesign));
    died(&mut t, op);
    assert_eq!(t.s.page().message, None);
    assert!(!t.ev(Event::ImportDesign).is_empty(), "back to Idle");

    let mut t = T::started("", "");
    t.ev(Event::DesignsLoaded(vec![]));
    let op = op_of(&t.ev(Event::ImportDesign));
    let op = op_of(&t.ev(Event::FilePicked {
        op,
        path: Some("a".into()),
    }));
    died(&mut t, op);
    assert_eq!(t.s.page().message, Some(Message::CouldNotRead));

    let mut t = T::started("", "");
    let op = op_of(&import(&mut t, r#"{"name":"W"}"#));
    died(&mut t, op);
    assert_eq!(t.s.page().message, Some(Message::CouldNotSave));
    // A late answer is dropped.
    assert!(t.ev(Event::DesignWritten { op, result: Ok(()) }).is_empty());

    let mut t = T::started("", "");
    let op = op_of(&t.ev(Event::CopyAiPrompt));
    died(&mut t, op);
    assert_eq!(t.s.page().message, Some(Message::ClipboardBusy));
}

/// S8 step 7.
#[test]
fn s8_copy_prompt() {
    let mut t = T::started("", "");
    let e = t.ev(Event::CopyAiPrompt);
    let Effect::WriteClipboard(op, text) = &e[0] else {
        panic!()
    };
    assert_eq!(text, &holm_view::design::ai_prompt());
    t.ev(Event::ClipboardWritten { op: *op, ok: true });
    assert_eq!(t.s.page().message, Some(Message::Copied));
    t.ev(Event::PageShown);
    assert_eq!(t.s.page().message, None);
}

/// S7 and OVL-043: one successor; a failed start keeps Holm running.
#[test]
fn s7_restart() {
    let mut t = T::started("", "");
    let op = op_of(&t.ev(Event::RestartRequested));
    assert!(
        t.ev(Event::RestartRequested).is_empty(),
        "second request while open"
    );
    let e = t.ev(Event::SuccessorStarted { op, ok: false });
    assert_eq!(e, [Effect::Raise(Raised::RestartFailed)]);
    let op = op_of(&t.ev(Event::RestartRequested));
    let out = t.input(Input::Own(Event::SuccessorStarted { op, ok: true }));
    assert!(out.contains(&Out::System(SystemEffect::RequestEnd(EndReason::Restart))));
    assert!(
        t.ev(Event::RestartRequested).is_empty(),
        "after a successful start"
    );
}

/// DSN-024: the kind table.
#[test]
fn dsn024_sky() {
    let night = sky(true, true, Some((Kind::Clear, false)), 22).unwrap();
    assert_eq!((night.left, night.stars), (0xFF3A_3FC8, true));
    assert_eq!(
        sky(true, true, Some((Kind::Clear, true)), 12)
            .unwrap()
            .right,
        0xFFB8_9632
    );
    assert!(
        !sky(true, true, Some((Kind::Cloudy, false)), 22)
            .unwrap()
            .stars
    );
    assert!(
        sky(true, true, Some((Kind::PartlyCloudy, false)), 22)
            .unwrap()
            .stars
    );
    assert!(
        sky(true, true, Some((Kind::Snow, false)), 22)
            .unwrap()
            .stars
    );
    assert_eq!(sky(true, true, None, 8).unwrap().left, 0xFFFF_8A5C);
    assert_eq!(sky(true, true, None, 18).unwrap().left, 0xFFFF_7A2F);
    assert_eq!(sky(true, true, None, 3).unwrap().left, 0xFF3A_3FC8);
    assert_eq!(sky(false, true, None, 12), None);
    assert_eq!(sky(true, false, None, 12), None);
    assert_eq!(next_sky_step(22 * 60), 9 * 60);
    assert_eq!(next_sky_step(7 * 60), 2 * 60);
}

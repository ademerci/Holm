//! Tests of `look.md` for the design record (DSN-001, DSN-003 to DSN-007, DSN-011, DSN-014) and the vectors of
//! `formats-neighbours.md` 4.

use crate::design::*;

fn d(id: &str) -> Design {
    builtin(id).expect(id)
}

/// DSN-001: 25 ids in order, the table's "On accent" and "Ink:panel" columns match the computation.
#[test]
fn dsn001_table() {
    let ids: Vec<_> = builtin_ids().collect();
    assert_eq!(ids.len(), 25);
    assert_eq!(ids[0], "classic");
    assert_eq!(ids[24], "commanddeck");
    assert_eq!(d("liquid").name, "Prism Glass");
    assert_eq!(d("aero").name, "Frutiger Aero");
    for x in builtins() {
        assert_eq!(builtins().iter().filter(|y| y.id == x.id).count(), 1);
        let (run, failed) = choose(&x.id, false, &[]);
        assert_eq!(run, x);
        assert!(!failed);
    }
    assert_eq!(
        d("retro98").description,
        "Plain grey, navy accent and square corners"
    );
    assert_eq!(d("album").shade, 0.55);
    assert_eq!(d("classic").shade, 1.0);
}

#[test]
fn dsn001_on_accent_and_ratio_columns() {
    for (id, on, ratio) in crate::design::tests_rows() {
        assert_eq!(on_accent(d(id).accent), on, "{id} on accent");
        let r = contrast(d(id).ink, d(id).panel);
        assert!((r - ratio).abs() < 0.051, "{id} ink:panel {r} vs {ratio}");
    }
}

#[test]
fn dsn001_derived_and_stops() {
    let c = Colours::of(&d("classic"));
    assert_eq!(c.card, 0x14FF_FFFF);
    assert_eq!(c.window_edge, 0x2EFF_FFFF);
    assert_eq!(c.toggle, 0xFF30_D158);
    assert_eq!(c.dim_notch, 0xA6FF_FFFF);
    assert_eq!(Colours::of(&d("festive")).window_edge, 0xFF36_556D);
    assert_eq!(Colours::of(&d("liquid")).dim_notch, 0xFF27_3344);
    assert_eq!(
        d("liquid").stops().iter().map(|s| s.0).collect::<Vec<_>>(),
        [0.0, 0.2, 0.7, 1.0]
    );
    assert_eq!(d("aero").stops()[1].0, 0.32);
    assert_eq!(d("aurora").stops()[2].0, 0.5);
    assert!(d("classic").dark() && !d("paper").dark());
    assert_eq!(d("instrument").edge_line(), None);
    assert_eq!(d("neon").edge_line(), Some((0xFFFF_2BD6, 1.5)));
    assert_eq!(d("instrument").window_corner(7.0), 2.0);
    assert_eq!(d("classic").window_corner(7.0), 7.0);
}

/// DSN-003.
#[test]
fn dsn003_which_design_runs() {
    assert_eq!(choose("", true, &[]).0.id, "instrument");
    assert_eq!(choose("", false, &[]).0.id, "classic");
    assert_eq!(choose("neon", true, &[]).0.id, "neon");
    assert_eq!(choose("NEON", false, &[]).0.id, "neon");
    assert_eq!(choose("gone", false, &[]), (d("classic"), true));
    let own = load_folder(&[("a.json".into(), r#"{"name":"Ocean"}"#.into())]);
    assert_eq!(choose("custom-ocean", false, &own).0.name, "Ocean");
    assert!(choose("custom-missing", false, &own).1);
}

/// DSN-004.
#[test]
fn dsn004_accent() {
    let c = Colours::of(&d("classic").with_accent("#FF9F0A"));
    assert_eq!((c.accent, c.toggle), (0xFFFF_9F0A, 0xFFFF_9F0A));
    let c = Colours::of(&d("classic").with_accent("nonsense"));
    assert_eq!((c.accent, c.toggle), (0xFF0A_84FF, 0xFF30_D158));
    assert_eq!(
        Colours::of(&d("classic").with_accent("#80FF0000")).accent,
        0xFFFF_0000
    );
    assert_eq!(commit_hex("ff9f0a").as_deref(), Some("#FF9F0A"));
    assert_eq!(commit_hex(" #ff9f0a ").as_deref(), Some("#FF9F0A"));
    assert_eq!(commit_hex("#12"), None);
    assert_eq!(commit_hex("").as_deref(), Some(""));
    assert_eq!(chosen_dot("#ff9f0a"), Some(4));
    assert_eq!(dot_text(4), "#FF9F0A");
    assert_eq!(chosen_dot(""), None);
}

/// DSN-005 (frame values) and DSN-011 (resolved colours).
#[test]
fn dsn005_dsn011_frame_and_parts() {
    let b = d("brutalist");
    assert_eq!((b.shadow, b.corners), (Some(0xFF00_0000), 0.0));
    let p = Colours::of(&d("paper"));
    assert_eq!(p.menu, 0xFFFB_F8F2);
    assert!(contrast(p.ink, p.menu) >= 4.5);
    assert!(contrast(over(p.field_border, p.panel_opaque), p.panel_opaque) > 1.0);
    assert_eq!(p.field_focus, 0x99C2_410C);
    assert_eq!(Colours::of(&d("classic")).menu, fixed::CLASSIC_MENU);
    assert_eq!(Colours::of(&d("instrument")).field_border, 0x33F2_F2F2);
    assert_eq!(
        Colours::of(&d("paper")).dialog,
        mix(0xFFFB_F8F2, 0xFF2B_2724, 0.08)
    );
}

/// DSN-006: text on the accent.
#[test]
fn dsn006_text_on_accent() {
    assert_eq!(on_accent(0xFF0A_84FF), fixed::WHITE);
    assert_eq!(on_accent(0xFFF2_F2F2), fixed::NEAR_BLACK);
    assert_eq!(on_accent(0xFFFF_D60A), fixed::NEAR_BLACK);
    assert_eq!(text_on(0xFFFF_D60A), fixed::BLACK);
    assert_eq!(text_on(0xFF00_0080), fixed::WHITE);
}

/// DSN-006: the pairs of S5, exactly.
#[test]
fn dsn006_s5_pairs() {
    let at_least = |id: &str, t: Argb, s: Argb, min: f64, what: &str| {
        let r = contrast(t, s);
        assert!(r >= min, "{id}: {what} {r:.2} < {min}");
    };
    for x in builtins() {
        let c = Colours::of(&x);
        at_least(&x.id, c.ink, c.panel, 4.5, "ink:panel");
        if alpha(c.card) == 0xFF {
            at_least(&x.id, c.ink, c.card, 4.5, "ink:card");
        }
        at_least(&x.id, c.ink, x.fill[0], 3.0, "ink:fill");
        if alpha(c.selected) == 0xFF {
            at_least(&x.id, c.ink, c.selected, 3.0, "ink:selected");
        }
    }
    let a = d("aero");
    let ac = Colours::of(&a);
    for s in a
        .fill
        .iter()
        .copied()
        .chain([ac.panel, ac.sidebar, ac.card])
    {
        assert_eq!(alpha(s), 0xFF, "aero surface see-through");
        at_least("aero", ac.ink, s, 4.5, "ink");
    }
    for id in [
        "blueprint",
        "matcha",
        "kiln",
        "nocturne",
        "signalbox",
        "marginnotes",
        "commanddeck",
        "festive",
    ] {
        let x = d(id);
        let c = Colours::of(&x);
        for s in x
            .fill
            .iter()
            .copied()
            .chain([c.sidebar, c.card, c.selected])
        {
            at_least(id, c.ink, s, 4.5, "ink");
        }
    }
    let f = Colours::of(&d("frosted"));
    for bg in [fixed::BLACK, fixed::WHITE] {
        at_least("frosted", f.ink, over(f.panel, bg), 4.5, "ink over panel");
    }
    let l = d("liquid");
    let lc = Colours::of(&l);
    for t in [lc.ink, lc.dim, lc.faint] {
        for s in l.fill.iter().copied().chain([lc.panel]) {
            for bg in [fixed::BLACK, fixed::WHITE] {
                at_least("liquid", over(t, bg), over(s, bg), 4.5, "text");
            }
        }
    }
}

/// `formats-neighbours.md` 4.3 CO1 to CO6.
#[test]
fn co_vectors() {
    assert_eq!(parse_colour("#FFF"), Some(0xFFFF_FFFF));
    assert_eq!(parse_colour("#fff"), Some(0xFFFF_FFFF));
    assert_eq!(parse_colour("#1E1E20"), Some(0xFF1E_1E20));
    assert_eq!(parse_colour("#CC1E1E20"), Some(0xCC1E_1E20));
    assert_eq!(parse_colour("# FF"), Some(0xFF00_FFFF));
    assert_eq!(parse_colour("#FF "), Some(0xFF00_FFFF));
    assert_eq!(parse_colour("#  F"), Some(0xFF00_00FF));
    assert_eq!(parse_colour("#  FFFF"), Some(0xFF00_FFFF));
    for bad in ["#+FF", "#0x1", "#GGG", "#12345", "blue", "", "#"] {
        assert_eq!(parse_colour(bad), None, "{bad}");
    }
}

fn refused(text: &str) -> Refusal {
    parse_import(text).expect_err(text)
}

/// `formats-neighbours.md` 4.6 DE1 to DE25 (DSN-007).
#[test]
fn de_vectors() {
    let x = parse_import(
        r#"{"name":"Ocean Night!","base":"instrument","corners":99,"edgeWidth":-3,"unknown":1,}"#,
    )
    .unwrap();
    assert_eq!(x.id, "custom-ocean-night");
    assert_eq!(
        (x.layout, x.corners, x.edge_width, x.accent),
        (Layout::Instrument, 30.0, Some(0.0), 0xFFF2_F2F2)
    );
    assert_eq!(
        refused(r#"{"name":"x","accent":"blue"}"#),
        Refusal::Member("accent")
    );
    assert!(
        Refusal::Member("accent")
            .message()
            .starts_with("\"accent\" isn't valid.")
    );
    assert_eq!(
        refused(r#"{"name":"x","font":"Comic Sans"}"#),
        Refusal::Member("font")
    );
    assert_eq!(refused(r#"{"name":"x","base":"nope"}"#), Refusal::Base);
    assert!(
        Refusal::Base
            .message()
            .starts_with("\"base\" must be one of: classic, festive, ")
    );
    assert!(Refusal::Base.message().ends_with("commanddeck."));
    assert_eq!(refused(r#"{"base":"paper"}"#), Refusal::NoName);
    assert_eq!(refused(r#"{"name":"  "}"#), Refusal::NoName);
    assert_eq!(refused("[1,2]"), Refusal::NotObject);
    assert_eq!(
        refused(r##"{"name":"x","ink":"#1E1E20"}"##),
        Refusal::TooAlike
    );
    assert_eq!(
        refused(r##"{"name":"x","ink":"#80FFFFFF"}"##),
        Refusal::Transparent("ink")
    );
    assert_eq!(
        refused(r##"{"name":"x","fill":["#7F000000"]}"##),
        Refusal::Transparent("fill")
    );
    assert_eq!(
        refused(r##"{"name":"x","panel":"#7F1E1E20"}"##),
        Refusal::Transparent("panel")
    );
    assert_eq!(
        parse_import(r##"{"name":"x","glass":true,"panel":"#401E1E20"}"##)
            .unwrap()
            .id,
        "custom-x"
    );
    assert_eq!(
        refused("// c\n{\"name\":\"x\",\"toggle\":null}"),
        Refusal::Member("toggle")
    );
    assert_eq!(
        parse_import(r#"{"name":"x","fill":[]}"#).unwrap().fill,
        [0xFF00_0000]
    );
    let x =
        parse_import(r##"{"name":"x","fill":"#123","fillKind":7,"caps":"yes","coverShade":0}"##)
            .unwrap();
    assert_eq!(
        (x.fill.clone(), x.kind, x.caps, x.shade),
        (vec![0xFF11_2233], FillKind::Vertical, false, 0.2)
    );
    assert_eq!(
        parse_import(r#"{"name":"日本"}"#).unwrap().id,
        "custom-design"
    );
    let long = parse_import(&format!(r#"{{"name":"{}"}}"#, "a".repeat(60))).unwrap();
    assert_eq!((long.name.len(), long.id.len()), (40, 47));
    assert!(
        parse_import(r#"{"name":"x","a":{"b":{"c":{"d":{"e":{"f":{"g":{"h":1}}}}}}}}"#).is_ok()
    );
    assert!(matches!(
        refused(r#"{"name":"x","a":{"b":{"c":{"d":{"e":{"f":{"g":{"h":{"i":1}}}}}}}}}"#),
        Refusal::Json(_)
    ));
    let x = parse_import(r#"{"name":"\u200FMy\u0007 Theme \uD83D\uDE00"}"#).unwrap();
    assert_eq!(
        (x.name.as_str(), x.name.encode_utf16().count()),
        ("My Theme \u{1F600}", 11)
    );
    assert_eq!(x.id, "custom-my-theme");
    assert_eq!(
        refused(r##"{"name":"x","fill":["#123",5]}"##),
        Refusal::Member("fill")
    );
    assert_eq!(
        refused(r#"{"name":"x","layout":"Instrument"}"#),
        Refusal::Member("layout")
    );
    assert_eq!(
        parse_import(r##"{"name":"x","accent":"#80ff0000"}"##)
            .unwrap()
            .accent,
        0xFFFF_0000
    );
    assert_eq!(
        parse_import(r#"{"name":"x","corners":1e400}"#)
            .unwrap()
            .corners,
        30.0
    );
    assert!(matches!(
        refused("\u{FEFF}{\"name\":\"x\"}"),
        Refusal::Json(_)
    ));
    assert_eq!(slug_id("Mÿ Désign 2!"), "custom-m--d-sign-2");
    assert_eq!(slug_id("\u{212A}elvin"), "custom-kelvin");
    assert!((contrast(0xFFFF_FFFF, 0xFA1E_1E20) - 16.6433).abs() < 0.0001);
    assert!((contrast(0xFF77_7777, 0xFF88_8888) - 1.2633).abs() < 0.0001);
    // Several wrong members: the first in the order of 4.4 step 7 is named.
    assert_eq!(
        refused(r#"{"name":"x","font":1,"font":"x","ink":"y","fill":2}"#),
        Refusal::Member("fill")
    );
    assert_eq!(
        refused(&format!(r#"{{"name":"x","d":"{}"}}"#, "é".repeat(40_000))),
        Refusal::TooBig
    );
}

/// DSN-007 edge cases: artwork is the built-in's alone, colours spread evenly.
#[test]
fn dsn007_base_with_artwork() {
    let x = parse_import(r#"{"name":"Glassy","base":"liquid"}"#).unwrap();
    assert_eq!(x.artwork, None);
    assert_eq!(
        x.stops().iter().map(|s| s.0).collect::<Vec<_>>(),
        [0.0, 0.5, 1.0]
    );
    let a = parse_import(r#"{"name":"Sky","base":"aero"}"#).unwrap();
    assert_eq!(a.stops()[1].0, 1.0 / 3.0);
    let e = parse_import(r##"{"name":"E","edge":"#FF0000"}"##).unwrap();
    assert_eq!(e.edge_line(), Some((0xFFFF_0000, DEFAULT_EDGE_WIDTH)));
}

/// DSN-007: 75 good files give 64, a bad file hides none, a repeated id is offered once.
#[test]
fn dsn007_folder() {
    let files: Vec<(String, String)> = (0..75)
        .map(|i| (format!("{i:03}.json"), format!(r#"{{"name":"D{i}"}}"#)))
        .collect();
    assert_eq!(load_folder(&files).len(), 64);
    let mixed = vec![
        ("a.json".into(), r#"{"name":"A"}"#.into()),
        ("b.json".into(), "{nope".into()),
        ("c.json".into(), r#"{"name":"C"}"#.into()),
        ("d.json".into(), r#"{"name":"a"}"#.into()),
    ];
    let l = load_folder(&mixed);
    assert_eq!(
        l.iter().map(|x| x.0.as_str()).collect::<Vec<_>>(),
        ["a.json", "c.json"]
    );
}

/// DSN-007: the AI prompt names every member of `formats-neighbours.md` 4.2 and every built-in id.
#[test]
fn dsn007_prompt() {
    let p = ai_prompt();
    for m in [
        "name",
        "description",
        "base",
        "layout",
        "font",
        "fillKind",
        "fill",
        "ink",
        "accent",
        "panel",
        "sidebar",
        "edge",
        "shadow",
        "toggle",
        "card",
        "cardStrong",
        "hover",
        "selected",
        "line",
        "windowEdge",
        "dim",
        "faint",
        "edgeWidth",
        "corners",
        "coverShade",
        "coverColors",
        "glow",
        "glass",
        "caps",
    ] {
        assert!(p.contains(&format!("\"{m}\"")), "{m}");
    }
    assert!(p.contains("#RGB"));
    assert!(p.contains(&builtin_ids().collect::<Vec<_>>().join(", ")));
    assert!(p.ends_with("The design I want:\n") && !p.contains('\r'));
}

/// DSN-014: the Dot Matrix mapping with `09:41` and `Ü`.
#[test]
fn dsn014_dot_matrix() {
    let cells = dot_matrix("09:41").unwrap();
    assert_eq!(cells.len(), 5);
    assert!(matches!(cells[2], DotCell::Letter(':', _)));
    assert_eq!(dot_matrix("Ü"), None);
    assert!(matches!(
        dot_matrix("a\u{2014}b\u{A0}").unwrap()[..],
        [
            DotCell::Letter('A', _),
            DotCell::Letter('-', _),
            DotCell::Letter('B', _),
            DotCell::Space
        ]
    ));
    let DotCell::Letter(_, i) = dot_matrix("I").unwrap()[0] else {
        panic!()
    };
    assert_eq!(dot_columns('I', i), 1..4);
    let DotCell::Letter(_, one) = dot_matrix("1").unwrap()[0] else {
        panic!()
    };
    assert_eq!(dot_columns('1', one), 0..5);
    let DotCell::Letter(_, colon) = dot_matrix(":").unwrap()[0] else {
        panic!()
    };
    assert_eq!(dot_columns(':', colon), 2..3);
}

#[test]
fn icons_are_the_86_in_use() {
    assert_eq!(Icon::ALL.len(), 86);
    assert_eq!(Icon::Wifi.char(), '\u{E701}');
    assert!(
        !Icon::ALL
            .iter()
            .any(|i| [0xE71B, 0xE767, 0xE785, 0xE895, 0xE9D9].contains(&(*i as u32)))
    );
}

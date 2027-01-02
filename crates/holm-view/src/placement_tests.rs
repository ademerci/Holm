//! The `Placement` rows of `overlay-window.md` *Tests*.

use holm_base::screen::{Rect, Screen, ScreenId};

use crate::motion::Shape;
use crate::placement::*;

fn screen(name: Option<&str>, x: i32, width: i32, scaling: f64, primary: bool) -> Screen {
    Screen {
        id: ScreenId(format!("{x}")),
        name: name.map(str::to_string),
        x,
        y: 0,
        width,
        height: 1080,
        work: Rect {
            x,
            y: 0,
            width,
            height: 1040,
        },
        scaling,
        refresh_mhz: Some(60000),
        primary,
    }
}

fn set() -> PlaceSettings {
    PlaceSettings {
        monitor: None,
        collapsed_scale: 1.0,
        expanded_scale: 1.0,
        expanded_width: 0.0,
    }
}

fn idle() -> Shape {
    Shape {
        w: 150.0,
        h: 30.0,
        radius: 15.0,
        ear: 10.0,
        scale: 1.0,
        lean: 0.0,
    }
}

fn wide(w: f64) -> Shape {
    Shape {
        w,
        h: 190.0,
        radius: 30.0,
        ear: 10.0,
        scale: 1.0,
        lean: 0.0,
    }
}

#[test]
fn idle_notch_centred_on_full_hd() {
    let p = place(
        &[screen(None, 0, 1920, 1.0, true)],
        &set(),
        None,
        0,
        &idle(),
    )
    .unwrap();
    assert_eq!(
        p.window,
        Rect {
            x: 680,
            y: 0,
            width: 560,
            height: 37
        }
    );
    assert_eq!((p.cx, p.notch_x, p.scale), (960.0, 280.0, 1.0));
    // (150 + 20) * 1.12 = 190.4 around 280: floor 184.8, ceil 375.2; 30 * 1.15 + 2 = 36.5 up.
    assert_eq!(
        p.hit,
        Rect {
            x: 184,
            y: 0,
            width: 192,
            height: 37
        }
    );
}

#[test]
fn top_offset_moves_down_only() {
    let p = place(
        &[screen(None, 0, 1920, 1.0, true)],
        &set(),
        None,
        300,
        &idle(),
    )
    .unwrap();
    assert_eq!((p.window.x, p.window.y), (680, 300));
}

/// OVL-003: a click 120 px left of the notch goes through, at display scaling and notch scale 1, 1.5, 2.
#[test]
fn ovl_003_click_left_of_the_notch_is_outside() {
    for k in [1.0, 1.5, 2.0] {
        for scale in [1.0, 1.5] {
            let s = screen(None, 0, 3840, k, true);
            let shape = Shape { scale, ..idle() };
            let st = PlaceSettings {
                collapsed_scale: scale,
                ..set()
            };
            let p = place(&[s], &st, None, 0, &shape).unwrap();
            let left_edge = p.notch_x - 75.0 * p.scale * k;
            let x = (left_edge - 120.0).floor() as i32;
            assert!(
                !p.hit.contains(x, 5),
                "k {k} scale {scale}: {x} in {:?}",
                p.hit
            );
            assert!(p.hit.contains(p.notch_x as i32, 5));
            // The ears are inside the hit rectangle.
            assert!(
                p.hit
                    .contains((p.notch_x - (75.0 + 10.0) * p.scale * k) as i32, 0)
            );
        }
    }
}

/// OVL-004: a display 400 px wide holds box and shape, also a wide card.
#[test]
fn ovl_004_narrow_display() {
    let s = screen(None, 100, 400, 1.0, true);
    for shape in [idle(), wide(520.0)] {
        let p = place(std::slice::from_ref(&s), &set(), None, 0, &shape).unwrap();
        assert!(
            p.window.x >= 100 && p.window.x + p.window.width <= 500,
            "{:?}",
            p.window
        );
        let (frame, _) = fit(&shape, usable_width(&s));
        let half = frame * p.scale / 2.0;
        assert!(p.notch_x - half >= 0.0 && p.notch_x + half <= p.window.width as f64);
        assert!(p.hit.x >= 0 && p.hit.x + p.hit.width <= p.window.width);
    }
    // Scaling 2 on 400 device px: A = 200.
    let s = screen(None, 0, 400, 2.0, true);
    let p = place(std::slice::from_ref(&s), &set(), None, 0, &idle()).unwrap();
    assert_eq!(p.window.width, 400);
    assert_eq!(p.scale, 1.0);
    // A = 200 is too narrow for an open card 520 wide: it is scaled to (200 - 2) / 540.
    let p = place(std::slice::from_ref(&s), &set(), None, 0, &wide(520.0)).unwrap();
    assert!((p.scale - 198.0 / 540.0).abs() < 1e-12);
}

/// OVL-004: `NotchPosition` NaN, -1 and 2 give the centre, the left and the right end.
#[test]
fn ovl_004_bad_fractions() {
    let s = [screen(None, 0, 1920, 1.0, true)];
    let cx = |f| place(&s, &set(), Some(f), 0, &idle()).unwrap().cx;
    assert_eq!(cx(f64::NAN), 960.0);
    assert_eq!(cx(f64::INFINITY), 960.0);
    assert_eq!(cx(-1.0), 280.0);
    assert_eq!(cx(0.0), 280.0);
    assert_eq!(cx(2.0), 1640.0);
    assert_eq!(cx(1.0), 1640.0);
    assert_eq!(place(&s, &set(), None, 0, &idle()).unwrap().cx, 960.0);
}

/// The notch stays at the screen edge when a shape wider than the base box opens there.
#[test]
fn notch_still_at_a_screen_edge() {
    let s = [screen(None, 0, 1920, 1.0, true)];
    let narrow = place(&s, &set(), Some(1.0), 0, &idle()).unwrap();
    let big = place(&s, &set(), Some(1.0), 0, &wide(900.0)).unwrap();
    assert!(big.window.width > narrow.window.width);
    assert_eq!(big.window.x + big.window.width, 1920);
    assert_eq!(big.window.x as f64 + big.notch_x, narrow.cx);
    let left = place(&s, &set(), Some(0.0), 0, &wide(900.0)).unwrap();
    assert_eq!(left.window.x, 0);
    assert_eq!(left.window.x as f64 + left.notch_x, 280.0);
}

/// OVL-006: a drag to the right end stores `1 - Wb / (2 * width)`, which places the box at the right end again.
#[test]
fn ovl_006_fraction_round_trip() {
    let s = screen(None, 1920, 2560, 1.0, false);
    let st = set();
    let cx = clamp_cx(&s, &st, 99_999.0);
    let f = fraction(&s, cx);
    assert!((f - (1.0 - 560.0 / (2.0 * 2560.0))).abs() < 1e-12);
    let p = place(std::slice::from_ref(&s), &st, Some(f), 0, &idle()).unwrap();
    assert_eq!(p.window.x + p.window.width, 1920 + 2560);
    assert_eq!(clamp_cx(&s, &st, -5.0), 1920.0 + 280.0);
}

/// OVL-005: unplugging the chosen display places on the primary; it returns with the display.
#[test]
fn ovl_005_unplug_and_replug() {
    let a = screen(Some("A"), 0, 1920, 1.0, true);
    let b = screen(Some("B"), 1920, 1920, 1.0, false);
    let st = PlaceSettings {
        monitor: Some("b".into()),
        ..set()
    };
    assert_eq!(
        place(&[a.clone(), b.clone()], &st, None, 0, &idle())
            .unwrap()
            .screen,
        1
    );
    assert_eq!(
        place(std::slice::from_ref(&a), &st, None, 0, &idle())
            .unwrap()
            .screen,
        0
    );
    assert_eq!(
        place(&[b.clone(), a.clone()], &st, None, 0, &idle())
            .unwrap()
            .screen,
        0
    );
    // No primary: the first.
    let c = screen(Some("C"), 0, 1920, 1.0, false);
    assert_eq!(choose(&[c.clone(), c], Some("x")), Some(0));
    assert_eq!(choose(&[], None), None);
    assert!(place(&[], &st, None, 0, &idle()).is_none());
}

/// OVL-005: two displays with one name: `X,Y` is stored, found again, and only the chosen entry is ticked.
#[test]
fn ovl_005_same_names() {
    let s = [
        screen(Some("DELL"), 0, 1920, 1.0, true),
        screen(Some("dell"), 1920, 1920, 1.0, false),
    ];
    let key = store_key(&s, 1);
    assert_eq!(key, "1920,0");
    let st = PlaceSettings {
        monitor: Some(key),
        ..set()
    };
    let p = place(&s, &st, None, 0, &idle()).unwrap();
    assert_eq!(p.screen, 1);
    let menu = screen_menu(&s, p.screen);
    assert_eq!(menu.iter().filter(|e| e.ticked).count(), 1);
    assert!(menu[1].ticked);
    // A unique name is stored as the name; a screen without a name as `X,Y`.
    let t = [
        screen(Some("A"), 0, 1920, 1.0, true),
        screen(None, -1280, 1280, 1.0, false),
    ];
    assert_eq!(store_key(&t, 0), "A");
    assert_eq!(store_key(&t, 1), "-1280,0");
    assert_eq!(screen_key(&t[1]), "-1280,0");
    assert_eq!(choose(&t, Some("-1280,0")), Some(1));
}

#[test]
fn screen_menu_labels() {
    let one = [screen(None, 0, 1920, 1.0, true)];
    assert!(screen_menu(&one, 0).is_empty());
    let two = [
        screen(None, 1920, 1920, 1.0, false),
        screen(None, 0, 1920, 1.0, true),
    ];
    let labels: Vec<_> = screen_menu(&two, 0)
        .into_iter()
        .map(|e| (e.label, e.ticked))
        .collect();
    assert_eq!(
        labels,
        [
            ("Left screen (main display)".to_string(), false),
            ("Right screen".to_string(), true)
        ]
    );
    let three = [
        screen(None, 0, 1920, 1.0, false),
        screen(None, 3840, 1920, 1.0, false),
        screen(None, 1920, 1920, 1.0, true),
    ];
    let l: Vec<_> = screen_menu(&three, 2)
        .into_iter()
        .map(|e| e.label)
        .collect();
    assert_eq!(
        l,
        [
            "Left screen",
            "Middle screen (main display)",
            "Right screen"
        ]
    );
    let four: Vec<_> = (0..4)
        .map(|i| screen(None, i * 100, 100, 1.0, false))
        .collect();
    let l: Vec<_> = screen_menu(&four, 0).into_iter().map(|e| e.label).collect();
    assert_eq!(l, ["Screen 1", "Screen 2", "Screen 3", "Screen 4"]);
}

#[test]
fn settings_scales_are_clamped_and_widen_the_box() {
    let s = [screen(None, 0, 1920, 1.0, true)];
    let st = PlaceSettings {
        collapsed_scale: 9.0,
        expanded_scale: f64::NAN,
        expanded_width: 700.0,
        monitor: None,
    };
    // ceil(max(560, 720 * 1.12) * 1.5) = ceil(1209.6) = 1210.
    assert_eq!(place(&s, &st, None, 0, &idle()).unwrap().window.width, 1210);
}

#[test]
fn lean_widens_the_frame() {
    let lean = Shape {
        lean: 18.0,
        ..idle()
    };
    assert_eq!(fit(&lean, 1920.0).0, 150.0 + 2.0 * 28.0);
}

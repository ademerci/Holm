//! Tests of `motion.md` *Tests* that need no real system.

use crate::motion::*;

fn idle() -> ShapeTarget {
    ShapeTarget {
        w: 150.0,
        h: 30.0,
        r: 15.0,
        ears: 10.0,
        scale: 1.0,
        animate: true,
        hover: false,
    }
}
fn open() -> ShapeTarget {
    ShapeTarget {
        w: 520.0,
        h: 190.0,
        r: 32.0,
        ears: 10.0,
        scale: 1.0,
        animate: true,
        hover: false,
    }
}
fn facts(state: NotchState) -> ViewFacts {
    ViewFacts {
        state,
        page: OpenPage::Home,
        main_is_player: true,
        slot_number: 0,
        rings: false,
    }
}

/// A started motion that has shown the idle notch once (first target and first view done).
fn started(s: MotionSettings) -> (Motion, Vec<Out>) {
    let mut m = Motion::new();
    let mut out = Vec::new();
    m.started(Some(s), &mut out);
    m.shape_target(idle(), &mut out);
    m.end_step(facts(NotchState::Idle), 0, &mut out);
    (m, out)
}

/// Run frames every 16 ms from `t` until the frame entry is gone; returns the end time.
fn run(m: &mut Motion, mut t: u64, out: &mut Vec<Out>, mut each: impl FnMut(&Motion, u64)) -> u64 {
    while m.frame_armed() {
        t += 16;
        m.frame(t, out);
        each(m, t);
        assert!(t < 60_000, "motion never came to rest");
    }
    t
}

fn open_notch(m: &mut Motion, t: u64, out: &mut Vec<Out>) {
    m.shape_target(open(), out);
    m.end_step(facts(NotchState::Expanded), t, out);
}

#[test]
fn ovl_002_idle_outline() {
    let (p, clip) = outline(150.0, 30.0, 15.0, 10.0, 560.0, 280.0, 1.0);
    assert_eq!(p[0], Cmd::Move(195.0, 0.0));
    assert_eq!(p[1], Cmd::Line(365.0, 0.0)); // 170 at the top
    assert_eq!(p[3], Cmd::Line(355.0, 15.0));
    assert_eq!(
        p[4],
        Cmd::Arc {
            r: 15.0,
            x: 340.0,
            y: 30.0,
            cw: true
        }
    );
    assert_eq!(
        clip,
        Clip {
            x: 205.0,
            w: 150.0,
            h: 30.0,
            r: 15.0
        }
    );
    // Width rounded up to an even number of device px at 125 %.
    let (_, c) = outline(151.0, 30.0, 15.0, 10.0, 560.0, 280.0, 1.25);
    assert_eq!((c.w * 1.25).round() as i64 % 2, 0);
    assert!(c.w >= 151.0);
    // Ears never exceed h - r; radius never exceeds h.
    let (_, c) = outline(150.0, 8.0, 15.0, 10.0, 560.0, 280.0, 1.0);
    assert_eq!(c.r, 8.0);
}

#[test]
fn ovl_017_spring_step_is_exact() {
    for d in [0.3, 1.0, 1.4] {
        let (y1, v1) = advance(100.0, 40.0, 0.36, d, 0.007);
        let (y2, v2) = advance(y1, v1, 0.36, d, 0.011);
        let (y, v) = advance(100.0, 40.0, 0.36, d, 0.018);
        assert!(
            (y - y2).abs() < 1e-9 && (v - v2).abs() < 1e-9,
            "damping {d}"
        );
    }
}

#[test]
fn ovl_017_opening_overshoots_and_settles_exactly() {
    let (mut m, mut out) = started(MotionSettings::default());
    open_notch(&mut m, 0, &mut out);
    let mut max: f64 = 0.0;
    run(&mut m, 0, &mut out, |m, _| max = max.max(m.spring(0).value));
    assert!(max > 520.0);
    assert_eq!(m.spring(0).value, 520.0);
    assert!(
        out.iter()
            .any(|o| matches!(o, Out::ShapeAtRest(s) if s.w == 520.0))
    );
}

#[test]
fn ovl_017_closing_half_way_reverses_without_a_jump() {
    let (mut m, mut out) = started(MotionSettings::default());
    open_notch(&mut m, 0, &mut out);
    for t in (16..=160).step_by(16) {
        m.frame(t, &mut out);
    }
    let before = *m.spring(0);
    m.shape_target(idle(), &mut out);
    m.end_step(facts(NotchState::Idle), 160, &mut out);
    let after = *m.spring(0);
    assert_eq!(before.value, after.value);
    assert_eq!(before.velocity, after.velocity);
}

#[test]
fn second_shape_target_during_a_move_sends_moving_again() {
    let (mut m, mut out) = started(MotionSettings::default());
    out.clear();
    open_notch(&mut m, 0, &mut out);
    m.frame(16, &mut out);
    m.shape_target(idle(), &mut out);
    m.end_step(facts(NotchState::Idle), 16, &mut out);
    assert_eq!(
        out.iter()
            .filter(|o| matches!(o, Out::ShapeMoving { .. }))
            .count(),
        2
    );
    assert_eq!(
        out.iter()
            .filter(|o| matches!(o, Out::ArmFrame { .. }))
            .count(),
        1
    );
}

#[test]
fn ovl_018_peek_and_clock_never_both_fully_opaque() {
    let (mut m, mut out) = started(MotionSettings::default());
    m.end_step(facts(NotchState::Peek), 1000, &mut out);
    for t in 1000..1600 {
        m.frame(t, &mut out);
        let d = m.drawn(t, 280.0, 560.0);
        let op = |s| {
            d.views
                .iter()
                .find(|v| v.view == ViewId::State(s))
                .map(|v| v.opacity)
        };
        let idle = op(NotchState::Idle).unwrap_or(0.0);
        let peek = op(NotchState::Peek).unwrap_or(1.0);
        assert!(!(idle >= 1.0 && peek >= 1.0), "at {t}");
    }
}

#[test]
fn ovl_018_animations_off_completes_in_one_frame() {
    let s = MotionSettings {
        animations: false,
        ..Default::default()
    };
    let (mut m, mut out) = started(s);
    out.clear();
    m.end_step(facts(NotchState::Peek), 100, &mut out);
    assert!(out.contains(&Out::View));
    assert!(!m.frame_armed());
    out.clear();
    open_notch(&mut m, 200, &mut out);
    assert!(out.iter().any(|o| matches!(o, Out::ShapeAtRest(_))));
    assert!(
        !out.iter()
            .any(|o| matches!(o, Out::ShapeMoving { .. } | Out::ArmFrame { .. }))
    );
}

#[test]
fn ovl_018_open_close_open_rests_with_every_row_in_place() {
    let (mut m, mut out) = started(MotionSettings::default());
    open_notch(&mut m, 0, &mut out);
    for t in (16..=112).step_by(16) {
        m.frame(t, &mut out);
    }
    m.shape_target(idle(), &mut out);
    m.end_step(facts(NotchState::Idle), 112, &mut out);
    for t in (128..=240).step_by(16) {
        m.frame(t, &mut out);
    }
    open_notch(&mut m, 240, &mut out);
    let end = run(&mut m, 240, &mut out, |_, _| {});
    let d = m.drawn(end, 280.0, 560.0);
    assert!(d.views.iter().all(|v| v.offset_y == 0.0));
    for i in 0..7 {
        assert!(m.tween(ViewId::Row(i), Prop::OffsetY).is_none());
    }
}

#[test]
fn rows_unfold_from_above_with_their_delays() {
    let (mut m, mut out) = started(MotionSettings::default());
    open_notch(&mut m, 0, &mut out);
    let r6 = m.tween(ViewId::Row(6), Prop::OffsetY).unwrap();
    assert_eq!((r6.from, r6.delay_ms, r6.ms), (-34.0, 84, 480));
    assert_eq!(m.tween(ViewId::Row(0), Prop::OffsetY).unwrap().from, -8.0);
}

#[test]
fn ovl_019_bounce_off_never_overshoots() {
    let s = MotionSettings {
        bounce: false,
        ..Default::default()
    };
    let (mut m, mut out) = started(s);
    open_notch(&mut m, 0, &mut out);
    run(&mut m, 0, &mut out, |m, _| {
        assert!(m.spring(0).value <= 520.0 + 1e-9);
        assert!(m.spring(1).value <= 190.0 + 1e-9);
    });
}

#[test]
fn ovl_019_reduced_motion_until_the_user_flips_the_switch() {
    let (mut m, mut out) = started(MotionSettings::default());
    m.reduced_motion(true, 0, &mut out);
    assert!(out.contains(&Out::AnimationsInForce(false)));
    out.clear();
    open_notch(&mut m, 10, &mut out);
    assert!(!m.frame_armed());
    assert!(out.iter().any(|o| matches!(o, Out::ShapeAtRest(_))));
    out.clear();
    m.settings_changed(MotionSettings::default(), true, 20, &mut out);
    assert_eq!(out.iter().filter(|o| **o == Out::SaveChosen).count(), 1);
    assert!(m.animations_in_force());
    m.shape_target(idle(), &mut out);
    m.end_step(facts(NotchState::Idle), 30, &mut out);
    assert!(m.frame_armed());
    // A second Apply saves nothing again.
    out.clear();
    m.settings_changed(MotionSettings::default(), true, 40, &mut out);
    assert!(!out.contains(&Out::SaveChosen));
}

#[test]
fn ovl_020_jelly_overshoots_past_150_and_rests_within_10_s() {
    let tune = Tune::of(&MotionSettings {
        jelly: true,
        ..Default::default()
    });
    let mut s = Spring::new(0.0, TOLERANCES[0]);
    s.retarget(100.0, 0.36, 0.64, &tune);
    let (mut max, mut t) = (0.0f64, 0);
    while !s.rest {
        s.step(0.016);
        max = max.max(s.value);
        t += 16;
        assert!(t <= 10_000);
    }
    assert!(max > 150.0);
    assert_eq!(s.value, 100.0);
}

#[test]
fn ovl_020_jelly_click_wobbles_and_ends_at_the_same_size() {
    let s = MotionSettings {
        jelly: true,
        ..Default::default()
    };
    let (mut m, mut out) = started(s);
    open_notch(&mut m, 0, &mut out);
    let t = run(&mut m, 0, &mut out, |_, _| {});
    m.clicked_empty(t, &mut out);
    assert!(m.frame_armed());
    let mut moved = false;
    run(&mut m, t, &mut out, |m, _| {
        moved |= m.spring(0).value != 520.0
    });
    assert!(moved);
    assert_eq!(
        (m.spring(0).value, m.spring(1).value, m.spring(4).value),
        (520.0, 190.0, 1.0)
    );
    // The click that ends a drag does not jiggle.
    m.drag_started();
    m.clicked_empty(t + 5000, &mut out);
    assert!(!m.frame_armed());
}

#[test]
fn ovl_021_replacing_peek_with_same_content_pulses_once() {
    let (mut m, mut out) = started(MotionSettings::default());
    m.end_step(facts(NotchState::Peek), 0, &mut out);
    let t = run(&mut m, 0, &mut out, |_, _| {});
    out.clear();
    m.end_step(
        ViewFacts {
            slot_number: 1,
            ..facts(NotchState::Peek)
        },
        t,
        &mut out,
    );
    assert!(m.spring(0).velocity >= 28.0 && !m.spring(0).rest);
    assert!(
        m.tween(ViewId::State(NotchState::Peek), Prop::Opacity)
            .is_none(),
        "no new pop"
    );
    // The same view again does not pulse.
    let t = run(&mut m, t, &mut out, |_, _| {});
    m.end_step(
        ViewFacts {
            slot_number: 1,
            ..facts(NotchState::Peek)
        },
        t,
        &mut out,
    );
    assert!(!m.frame_armed());
}

#[test]
fn volume_change_pulses_while_the_volume_view_shows() {
    let (mut m, mut out) = started(MotionSettings::default());
    m.volume_changed();
    m.end_step(facts(NotchState::Volume), 0, &mut out);
    assert!(
        m.spring(0).rest,
        "the first volume change only shows the view"
    );
    let t = run(&mut m, 0, &mut out, |_, _| {});
    m.volume_changed();
    m.end_step(facts(NotchState::Volume), t, &mut out);
    assert_eq!(m.spring(0).velocity, 16.0);
}

#[test]
fn ovl_030_resting_notch_has_no_frame_entry() {
    let (mut m, mut out) = started(MotionSettings::default());
    open_notch(&mut m, 0, &mut out);
    m.shape_target(idle(), &mut out);
    m.end_step(facts(NotchState::Idle), 300, &mut out);
    run(&mut m, 300, &mut out, |_, _| {});
    assert_eq!(out.last(), Some(&Out::DisarmFrame));
    // Ten seconds untouched: a late frame changes nothing and arms nothing.
    out.clear();
    m.frame(10_000, &mut out);
    assert!(out.is_empty());
}

#[test]
fn ovl_030_ai_ring_stops_with_the_session() {
    let (mut m, mut out) = started(MotionSettings::default());
    m.end_step(
        ViewFacts {
            rings: true,
            ..facts(NotchState::Idle)
        },
        0,
        &mut out,
    );
    out.clear();
    m.ai_working(true, 10, &mut out);
    assert_eq!(out, vec![Out::ArmRing]);
    assert!((m.drawn(710, 280.0, 560.0).ring_turn - 180.0).abs() < 1e-9);
    out.clear();
    m.ai_working(false, 20, &mut out);
    assert_eq!(out, vec![Out::DisarmRing]);
    assert!(!m.frame_armed());
}

#[test]
fn state_left_within_the_show_delay_never_appears() {
    let (mut m, mut out) = started(MotionSettings::default());
    m.end_step(facts(NotchState::Peek), 0, &mut out);
    m.frame(16, &mut out);
    m.end_step(facts(NotchState::Media), 50, &mut out);
    let mut t = 50;
    while m.frame_armed() {
        t += 1;
        m.frame(t, &mut out);
        let d = m.drawn(t, 280.0, 560.0);
        assert!(
            d.views
                .iter()
                .all(|v| v.view != ViewId::State(NotchState::Peek) || v.opacity == 0.0)
        );
    }
    assert!(
        m.drawn(t, 280.0, 560.0)
            .views
            .iter()
            .all(|v| v.view != ViewId::State(NotchState::Peek))
    );
}

#[test]
fn held_drag_with_jelly_sends_no_rest_until_the_lean_is_back() {
    let s = MotionSettings {
        jelly: true,
        ..Default::default()
    };
    let (mut m, mut out) = started(s);
    out.clear();
    m.drag_started();
    m.lean(12.0, 0, &mut out);
    let t = run(&mut m, 0, &mut out, |_, _| {});
    assert!(!out.iter().any(|o| matches!(o, Out::ShapeAtRest(_))));
    assert!(m.drawn(t, 280.0, 560.0).shape.lean > 0.0);
    m.lean(0.0, t, &mut out);
    run(&mut m, t, &mut out, |_, _| {});
    assert_eq!(
        out.iter()
            .filter(|o| matches!(o, Out::ShapeAtRest(_)))
            .count(),
        1
    );
}

#[test]
fn hidden_shape_change_arms_no_frame() {
    let (mut m, mut out) = started(MotionSettings::default());
    m.visibility(false, 0, &mut out);
    m.end_step(facts(NotchState::Idle), 0, &mut out);
    out.clear();
    open_notch(&mut m, 100, &mut out);
    assert!(!m.frame_armed());
    assert!(out.iter().any(|o| matches!(o, Out::ShapeAtRest(_))));
}

#[test]
fn rest_arrives_while_the_dot_breathes_and_the_frame_stays() {
    let (mut m, mut out) = started(MotionSettings::default());
    m.shape_target(ShapeTarget { w: 200.0, ..idle() }, &mut out);
    m.end_step(facts(NotchState::Dictation), 0, &mut out);
    out.clear();
    let mut t = 0;
    while !out.iter().any(|o| matches!(o, Out::ShapeAtRest(_))) {
        t += 16;
        m.frame(t, &mut out);
        assert!(t < 5000);
    }
    assert!(m.frame_armed());
    assert!(!out.contains(&Out::DisarmFrame));
    assert!((dot_opacity(550) - 0.35).abs() < 1e-9 && dot_opacity(0) == 1.0);
    m.end_step(facts(NotchState::Idle), t + 16, &mut out);
    let t = run(&mut m, t + 16, &mut out, |_, _| {});
    assert!(
        m.drawn(t, 280.0, 560.0)
            .views
            .iter()
            .all(|v| v.view != ViewId::Dot)
    );
}

#[test]
fn bad_values_are_ignored_and_logged_once() {
    let (mut m, mut out) = started(MotionSettings::default());
    out.clear();
    m.shape_target(
        ShapeTarget {
            w: f64::NAN,
            ..open()
        },
        &mut out,
    );
    m.lean(f64::INFINITY, 0, &mut out);
    m.end_step(facts(NotchState::Idle), 0, &mut out);
    assert_eq!(
        out.iter().filter(|o| matches!(o, Out::BadValue(_))).count(),
        1
    );
    assert_eq!(m.spring(0).target, 150.0);
}

#[test]
fn first_shape_target_snaps_and_rests() {
    let mut m = Motion::new();
    let mut out = Vec::new();
    m.started(None, &mut out);
    m.shape_target(idle(), &mut out);
    m.end_step(facts(NotchState::Idle), 0, &mut out);
    assert!(
        out.iter()
            .any(|o| matches!(o, Out::ShapeAtRest(s) if s.w == 150.0))
    );
    assert!(!m.frame_armed());
}

#[test]
fn curves_start_at_zero_and_end_at_one() {
    let tune = Tune::of(&MotionSettings::default());
    for c in [
        Curve::Linear,
        Curve::EaseIn,
        Curve::EaseOut,
        Curve::timed(BOUNCY, &tune),
        Curve::timed(SMOOTH, &tune),
    ] {
        assert_eq!((c.at(0.0), c.at(1.0)), (0.0, 1.0));
        assert!((c.at(0.999) - 1.0).abs() < 0.01);
    }
    let jelly = Tune::of(&MotionSettings {
        jelly: true,
        ..Default::default()
    });
    assert_eq!(Curve::timed(SNAPPY, &jelly), Curve::Spring(0.25));
    assert_eq!(Curve::timed(SMOOTH, &jelly), Curve::Spring(1.0));
}

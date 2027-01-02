//! Core tests of the stream tables (`streams-and-calls.md` *Tests*: CAL-001, CAL-002, CAL-003, CAL-007, P.4, R.3,
//! G.3, G.5, G.6, H.4, H.13, X25) with scripted links and a fake clock.

use super::*;
use crate::calls::stream::{Asking, WSt};

fn friend(n: u8) -> Friend {
    Friend {
        key: vec![10 + n; 91],
        name: format!("F{n}"),
    }
}

fn starts(out: &[Effect]) -> Vec<(OpId, Link, u32, u64)> {
    out.iter()
        .filter_map(|e| match e {
            Effect::Start {
                op,
                link,
                attempt,
                wait_ms,
                ..
            } => Some((*op, *link, *attempt, *wait_ms)),
            _ => None,
        })
        .collect()
}

fn badge(out: &[Effect]) -> Option<Option<(String, String)>> {
    out.iter().rev().find_map(|e| match e {
        Effect::StreamView(v) => Some(v.badge.clone()),
        _ => None,
    })
}

fn window_text(out: &[Effect], window: u32) -> Option<(String, u8)> {
    out.iter().rev().find_map(|e| match e {
        Effect::StreamView(v) => v
            .windows
            .iter()
            .find(|w| w.window == window)
            .map(|w| (w.text.clone(), w.opacity)),
        _ => None,
    })
}

impl H {
    fn streaming() -> Self {
        let mut h = H::new();
        h.ev(Event::NotchScreen(2));
        h
    }
    /// `StreamTo` up to the viewer link; returns the link op and the card id.
    fn ask(&mut self, f: Friend) -> (OpId, u32) {
        let out = self.ev(Event::StreamTo(f));
        let post = out
            .iter()
            .find_map(|e| match e {
                Effect::SendNote {
                    post, stream: true, ..
                } => Some(*post),
                _ => None,
            })
            .expect("a stream note");
        let id = card_id(&out, CardKind::CallWait);
        let out = self.ev(Event::PostAnswer {
            post,
            answer: PostAnswer::Posted,
        });
        (H::start_op(&out), id)
    }
    /// A friend watches (paced); returns the viewer link op.
    fn viewer(&mut self, f: Friend) -> OpId {
        let (op, _) = self.ask(f);
        self.ev(Event::LinkPhase {
            op,
            phase: Phase::Watching { paced: true },
        });
        op
    }
    /// A stream note from `f` whose card shows; returns the watch link op and the card id.
    fn invitation(&mut self, f: Friend, secret: u8) -> (OpId, u32) {
        let out = self.ev(Event::StreamNote {
            from: f,
            age_s: 1,
            secret: vec![secret; 16],
            ticket: 4,
        });
        let id = card_id(&out, CardKind::StreamOffer);
        let out = self.ev(Event::CardShown {
            kind: CardKind::StreamOffer,
            id,
            sound: false,
        });
        (H::start_op(&out), id)
    }
    /// *Watch* on a shown invitation; returns the window and the link op.
    fn watch(&mut self, f: Friend) -> (u32, OpId) {
        let secret = f.key[0];
        let (op, id) = self.invitation(f, secret);
        self.ev(Event::LinkPhase {
            op,
            phase: Phase::Met,
        });
        let out = self.ev(Event::CardAnswered {
            kind: CardKind::StreamOffer,
            id,
            button: 1,
        });
        let window = out
            .iter()
            .find_map(|e| match e {
                Effect::CreateWindow(w, WindowKind::Viewer) => Some(*w),
                _ => None,
            })
            .expect("a viewer window");
        assert_eq!(sends(&out, op), vec![Send::Watch]);
        (window, op)
    }
}

#[test]
fn cal_001_watch_phases_texts_nothing_captured_before_watching() {
    let mut h = H::streaming();
    let out = h.ev(Event::StreamTo(ana()));
    assert_eq!(titles(&out), vec!["Asking Ana to watch…"]);
    assert_eq!(facts(&out, &CallFact::CallsBusy(true)), 1);
    assert_eq!(facts(&out, &CallFact::CallsRunning(true)), 1);
    let post = out
        .iter()
        .find_map(|e| match e {
            Effect::SendNote {
                post, stream: true, ..
            } => Some(*post),
            _ => None,
        })
        .unwrap();
    let out = h.ev(Event::PostAnswer {
        post,
        answer: PostAnswer::Posted,
    });
    assert_eq!(titles(&out), vec!["Waiting for Ana…"]);
    let (op, link, attempt, wait) = starts(&out)[0];
    assert_eq!((link, attempt, wait), (Link::Viewer, 0, 60_000));
    let out = h.ev(Event::LinkPhase {
        op,
        phase: Phase::Met,
    });
    assert_eq!(titles(&out), vec!["Ana's notch is open"]);
    assert!(
        !h.out.iter().any(|e| matches!(
            e,
            Effect::CaptureStart { .. } | Effect::Fact(CallFact::ShareStarted)
        )),
        "nothing captured before Watching"
    );
    let out = h.ev(Event::LinkPhase {
        op,
        phase: Phase::Watching { paced: true },
    });
    assert_eq!(titles(&out), vec!["You're live"]);
    assert_eq!(facts(&out, &CallFact::ShareStarted), 1);
    assert_eq!(facts(&out, &CallFact::WentLive), 1);
    assert!(
        out.contains(&Effect::CaptureStart {
            op: out
                .iter()
                .find_map(|e| match e {
                    Effect::CaptureStart { op, .. } => Some(*op),
                    _ => None,
                })
                .unwrap(),
            screen: 2
        })
    );
    assert!(
        out.iter()
            .any(|e| matches!(e, Effect::CreateWindow(_, WindowKind::Badge)))
    );
    assert_eq!(
        badge(&out),
        Some(Some(("Ana is watching".into(), "Ana".into())))
    );
    assert_eq!(
        facts(
            &out,
            &CallFact::Activity(Activity::Streaming { viewers: 1 })
        ),
        1
    );
    assert_eq!(facts(&out, &CallFact::CallsBusy(false)), 1);
    // H.5: the first mask goes out with the `BlackRects` that answers `ShareStarted`.
    let out = h.ev(Event::BlackRects(vec![]));
    assert_eq!(out, vec![Effect::CaptureMask(vec![])]);
}

#[test]
fn cal_001_not_now_and_cancel() {
    let mut h = H::streaming();
    let (op, _) = h.ask(ana());
    let out = h.ev(Event::LinkPhase {
        op,
        phase: Phase::NotNow,
    });
    assert_eq!(titles(&out), vec!["Ana can't watch now"]);
    assert_eq!(facts(&out, &CallFact::SaveHolm3), 1, "P.3: pacing::no");
    assert!(
        !out.iter().any(|e| matches!(e, Effect::Popout { .. })),
        "no Stream ended"
    );
    assert_eq!(facts(&out, &CallFact::CallsRunning(false)), 1);

    // *Cancel* within 600 ms of an accept click does nothing, then cancels without a message.
    let (op, id) = h.ask(friend(1));
    h.st.guard_until = Mono(h.t + 600);
    let out = h.ev(Event::CardAnswered {
        kind: CardKind::CallWait,
        id,
        button: 1,
    });
    assert!(out.is_empty() || titles(&out).is_empty());
    h.wait(600);
    let out = h.ev(Event::CardAnswered {
        kind: CardKind::CallWait,
        id,
        button: 1,
    });
    assert_eq!(titles(&out), vec!["Cancelled"]);
    assert!(h.cancelled.contains(&op));
    assert!(sends(&out, op).is_empty());
    assert_eq!(facts(&out, &CallFact::SaveHolm3), 0);
}

#[test]
fn cal_001_ask_ends_70_s_and_relay() {
    let mut h = H::streaming();
    h.ask(ana());
    let out = h.wait(70_000);
    assert_eq!(titles(&out), vec!["Ana didn't answer"]);
    let (op, _) = h.ask(friend(1));
    let out = h.ended(
        op,
        LinkEnd::NobodyCame {
            reached_relay: false,
        },
    );
    assert_eq!(titles(&out), vec!["Couldn't stream to F1"]);
    assert_eq!(facts(&out, &CallFact::SendFailed(friend(1).key)), 1);
}

#[test]
fn cal_002_invitation_45_s_refused_beam_off_busy_cancel() {
    // 45 s: the card goes, Not now through a place, OfferDeclined.
    let mut h = H::new();
    let (op, id) = h.invitation(ana(), 1);
    let (_, l, _, w) = starts(&h.out)[0];
    assert_eq!((l, w), (Link::Watch, 25_000));
    assert_eq!(facts(&h.out, &CallFact::CallsBusy(true)), 1);
    let out = h.wait(45_000);
    assert!(out.contains(&Effect::CardDone(CardKind::StreamOffer, id)));
    assert_eq!(facts(&out, &CallFact::OfferDeclined(ana().key)), 1);
    assert_eq!(facts(&out, &CallFact::TakeDecline), 1);
    let out = h.ev(Event::DeclineGranted(true));
    assert_eq!(sends(&out, op), vec![Send::NotNow]);
    let out = h.ended(op, LinkEnd::Clean);
    assert_eq!(facts(&out, &CallFact::ReturnDecline), 1);

    // Refused (full screen): automatic Not now, no watch link.
    let out = h.ev(Event::StreamNote {
        from: friend(1),
        age_s: 1,
        secret: vec![2; 16],
        ticket: 5,
    });
    let id = card_id(&out, CardKind::StreamOffer);
    let out = h.ev(Event::CardRefused {
        kind: CardKind::StreamOffer,
        id,
    });
    assert_eq!(facts(&out, &CallFact::OfferDeclined(friend(1).key)), 0);
    let out = h.ev(Event::DeclineGranted(true));
    assert_eq!(starts(&out)[0].1, Link::AutoNotNow);

    // Beam off while met: the card goes and Not now is sent.
    let (op, id) = h.invitation(friend(2), 3);
    h.ev(Event::LinkPhase {
        op,
        phase: Phase::Met,
    });
    let out = h.ev(Event::Beam(false));
    assert!(out.contains(&Effect::CardDone(CardKind::StreamOffer, id)));
    let out = h.ev(Event::DeclineGranted(true));
    assert_eq!(sends(&out, op), vec![Send::NotNow]);

    // Beam off: an invitation gets the automatic Not now, no card.
    let out = h.ev(Event::StreamNote {
        from: friend(3),
        age_s: 1,
        secret: vec![4; 16],
        ticket: 6,
    });
    assert!(!out.iter().any(|e| matches!(e, Effect::Card(_))));
    assert_eq!(facts(&out, &CallFact::TakeDecline), 1);
    h.ev(Event::Beam(true));

    // The streamer cancels: its close after Met takes the card, no Not now.
    let (op, id) = h.invitation(friend(4), 5);
    h.ev(Event::LinkPhase {
        op,
        phase: Phase::Met,
    });
    let out = h.ended(op, LinkEnd::Closed);
    assert!(out.contains(&Effect::CardDone(CardKind::StreamOffer, id)));
    assert_eq!(facts(&out, &CallFact::TakeDecline), 0);

    // `NobodyCame` leaves the card; *Watch* then reconnects (R.2).
    let (op, id) = h.invitation(friend(5), 6);
    let out = h.ended(
        op,
        LinkEnd::NobodyCame {
            reached_relay: true,
        },
    );
    assert!(!out.contains(&Effect::CardDone(CardKind::StreamOffer, id)));
    let out = h.ev(Event::CardAnswered {
        kind: CardKind::StreamOffer,
        id,
        button: 1,
    });
    assert!(
        out.iter()
            .any(|e| matches!(e, Effect::CreateWindow(_, WindowKind::Viewer)))
    );
    let out = h.wait(1000);
    assert_eq!(starts(&out)[0].1, Link::Watch);
}

#[test]
fn cal_002_newer_invitation_replaces_and_busy_answers() {
    let mut h = H::new();
    let (op, id) = h.invitation(ana(), 1);
    let out = h.ev(Event::StreamNote {
        from: friend(1),
        age_s: 1,
        secret: vec![2; 16],
        ticket: 5,
    });
    assert!(out.contains(&Effect::CardDone(CardKind::StreamOffer, id)));
    let new = card_id(&out, CardKind::StreamOffer);
    assert_ne!(new, id);
    let out = h.ev(Event::DeclineGranted(true));
    assert_eq!(sends(&out, op), vec![Send::NotNow]);
    // A waiting stream invitation makes a call note busy (C.6).
    let out = h.ev(Event::CallNote {
        from: friend(2),
        age_s: 1,
        secret: vec![9; 16],
        ticket: 7,
    });
    assert!(
        !out.iter()
            .any(|e| matches!(e, Effect::Card(c) if c.kind == CardKind::Call))
    );
    let out = h.ev(Event::DeclineGranted(true));
    assert_eq!(starts(&out)[0].1, Link::AutoNo(0x01));
}

#[test]
fn cal_003_two_viewers_badge_end_by_itself_and_the_17th() {
    let mut h = H::streaming();
    let a = h.viewer(ana());
    let b = h.viewer(friend(1));
    assert_eq!(
        badge(&h.out),
        Some(Some(("2 watching".into(), "Ana, F1".into())))
    );
    let out = h.ended(a, LinkEnd::Clean);
    assert_eq!(
        badge(&out),
        Some(Some(("F1 is watching".into(), "F1".into())))
    );
    let out = h.ended(b, LinkEnd::Clean);
    assert_eq!(titles(&out), vec!["Stream ended"]);
    assert!(out.iter().any(|e| matches!(e, Effect::CaptureStop(_))));
    assert_eq!(facts(&out, &CallFact::ShareEnded), 1);
    assert_eq!(facts(&out, &CallFact::Activity(Activity::None)), 1);

    let mut h = H::streaming();
    for n in 0..16 {
        h.viewer(friend(n));
    }
    let out = h.ev(Event::StreamTo(friend(20)));
    assert_eq!(
        titles(&out),
        vec!["The stream is full · 16 friends watch already"]
    );
    assert!(!out.iter().any(|e| matches!(e, Effect::SendNote { .. })));
}

#[test]
fn x25_a_17th_watch_is_closed() {
    let mut h = H::streaming();
    for n in 0..16 {
        h.viewer(friend(n));
    }
    let op = h.ops.next(AreaId::Calls);
    h.st.s.asking = Some(Asking {
        friend: friend(20),
        secret: [1; 16],
        op: Some(op),
        post: None,
        clicked: Mono(h.t),
        card: 999,
    });
    h.ev(Event::LinkPhase {
        op,
        phase: Phase::Watching { paced: false },
    });
    assert!(h.cancelled.contains(&op));
    assert_eq!(h.st.s.host.as_ref().unwrap().viewers.len(), 16);
}

#[test]
fn r3_streamer_reconnects_five_times_then_removes() {
    let mut h = H::streaming();
    let op = h.viewer(ana());
    let out = h.ended(op, LinkEnd::Lost);
    let (mut op, link, attempt, wait) = starts(&out)[0];
    assert_eq!((link, attempt, wait), (Link::Viewer, 1, 12_000), "at once");
    assert_eq!(
        badge(&out),
        Some(Some(("Reconnecting…".into(), String::new())))
    );
    for n in 2..=5 {
        assert!(
            starts(&h.ended(op, LinkEnd::Dropped)).is_empty(),
            "1 s pause"
        );
        let out = h.wait(1000);
        let s = starts(&out)[0];
        assert_eq!(s.2, n);
        op = s.0;
    }
    h.ended(op, LinkEnd::Lost);
    let out = h.wait(1000);
    assert_eq!(titles(&out), vec!["Stream ended"]);
}

#[test]
fn g_quality_steps_too_large_and_no_screen() {
    let mut h = H::streaming();
    let op = h.viewer(ana());
    let out = h.ev(Event::Ack { op, rtt_ms: 800 });
    assert_eq!(out, vec![Effect::CaptureQuality(50)]);
    let out = h.ev(Event::Ack { op, rtt_ms: 300 });
    assert_eq!(
        out,
        vec![Effect::CaptureQuality(46)],
        "smoothed 600 > 400: -4"
    );
    let capture = h
        .out
        .iter()
        .find_map(|e| match e {
            Effect::CaptureStart { op, .. } => Some(*op),
            _ => None,
        })
        .unwrap();
    let out = h.ev(Event::CaptureFailed {
        op: capture,
        kind: CaptureFail::TooLarge,
    });
    assert_eq!(out, vec![Effect::CaptureQuality(30)]);
    let live = h
        .out
        .iter()
        .find_map(|e| match e {
            Effect::Card(c) if c.title == "You're live" => Some(c.id),
            _ => None,
        })
        .unwrap();
    let out = h.ev(Event::CaptureFailed {
        op: capture,
        kind: CaptureFail::NoScreen,
    });
    assert!(out.iter().any(
        |e| matches!(e, Effect::Card(c) if c.id == live && c.title == "Couldn't read the screen")
    ));
    assert_eq!(sends(&out, op), vec![Send::End]);
    assert!(!titles(&out).contains(&"Stream ended".to_string()));
}

#[test]
fn g3_no_notch_screen_when_going_live() {
    let mut h = H::new();
    let (op, _) = h.ask(ana());
    let out = h.ev(Event::LinkPhase {
        op,
        phase: Phase::Watching { paced: false },
    });
    assert!(titles(&out).contains(&"Couldn't read the screen".to_string()));
    assert!(!out.iter().any(|e| matches!(e, Effect::CaptureStart { .. })));
    assert_eq!(sends(&out, op), vec![Send::End]);
}

#[test]
fn h4_wayland_warning_then_share() {
    let mut h = H::streaming();
    h.ev(Event::ScreenShare(Share::Wayland));
    let out = h.ev(Event::StreamTo(ana()));
    let id = card_id(&out, CardKind::CallWait);
    assert!(!out.iter().any(|e| matches!(e, Effect::SendNote { .. })));
    let out = h.ev(Event::CardAnswered {
        kind: CardKind::CallWait,
        id,
        button: 1,
    });
    assert!(
        out.iter()
            .any(|e| matches!(e, Effect::SendNote { stream: true, .. }))
    );
    h.ev(Event::ScreenShare(Share::Missing));
    let out = h.ev(Event::StreamTo(friend(1)));
    assert_eq!(titles(&out), vec!["Couldn't read the screen"]);
}

#[test]
fn h7_badge_placed_after_measure() {
    let mut h = H::streaming();
    h.ev(Event::NotchAnchor {
        cx: 1000,
        top: 0,
        scale_pct: 150,
    });
    h.viewer(ana());
    let badge = h
        .out
        .iter()
        .find_map(|e| match e {
            Effect::CreateWindow(w, WindowKind::Badge) => Some(*w),
            _ => None,
        })
        .unwrap();
    let out = h.ev(Event::BadgeMeasured {
        window: badge,
        width: 200,
        height: 30,
    });
    assert_eq!(
        out,
        vec![
            Effect::Place(badge, [850, 60, 300, 45]),
            Effect::Show(badge)
        ]
    );
}

#[test]
fn h11_stop_minutes_and_ending() {
    let mut h = H::streaming();
    let a = h.viewer(ana());
    h.wait(61_000);
    let out = h.ev(Event::StopStreaming);
    assert_eq!(sends(&out, a), vec![Send::End]);
    assert_eq!(facts(&out, &CallFact::StreamedMinutes(1)), 1);
    assert_eq!(titles(&out), vec!["Stream ended"]);
    assert!(out.iter().any(|e| matches!(e, Effect::DestroyWindow(_))));
}

#[test]
fn cal_007_window_reconnects_and_stops() {
    let mut h = H::new();
    let (window, op) = h.watch(ana());
    assert_eq!(
        window_text(&h.out, window),
        Some(("Connecting to Ana…".into(), 100))
    );
    let out = h.ev(Event::Picture {
        op,
        width: 1280,
        height: 720,
    });
    assert_eq!(facts(&out, &CallFact::FirstPictureWatched), 1);
    assert_eq!(h.st.s.watching[0].state, WSt::Showing);
    // `NobodyCame` after *Watch* reconnects (R.2): 1 s, attempt 1, 12 s, Watch first.
    let out = h.ended(
        op,
        LinkEnd::NobodyCame {
            reached_relay: true,
        },
    );
    assert_eq!(
        window_text(&out, window),
        Some(("Connection lost · Reconnecting to Ana (1/5)…".into(), 45))
    );
    let out = h.wait(1000);
    let (op, link, attempt, wait) = starts(&out)[0];
    assert_eq!((link, attempt, wait), (Link::Watch, 1, 12_000));
    assert_eq!(sends(&out, op), vec![Send::Watch]);
    let out = h.ev(Event::Picture {
        op,
        width: 1280,
        height: 720,
    });
    assert_eq!(
        facts(&out, &CallFact::FirstPictureWatched),
        0,
        "once per window"
    );
    // Beam off and an update change nothing here.
    let out = h.ev(Event::Beam(false));
    assert!(sends(&out, op).is_empty());
    let out = h.ev(Event::StopWatching(window));
    assert_eq!(sends(&out, op), vec![Send::End]);
    assert!(out.contains(&Effect::DestroyWindow(window)));
}

#[test]
fn cal_007_stopped_streaming_refused_and_attempts_used_up() {
    let mut h = H::new();
    let (w, op) = h.watch(ana());
    let out = h.ended(op, LinkEnd::Clean);
    assert_eq!(
        window_text(&out, w),
        Some(("Ana stopped streaming".into(), 25))
    );
    let (w, op) = h.watch(friend(1));
    let out = h.ended(op, LinkEnd::Refused);
    assert_eq!(
        window_text(&out, w),
        Some(("Stopped watching F1's stream".into(), 25))
    );
    assert!(
        starts(&h.wait(2000)).is_empty(),
        "no reconnect after a refusal"
    );
    let (w, mut op) = h.watch(friend(2));
    for _ in 0..5 {
        h.ended(op, LinkEnd::Lost);
        op = starts(&h.wait(1000))[0].0;
    }
    let out = h.ended(op, LinkEnd::Closed);
    assert_eq!(
        window_text(&out, w),
        Some((
            "Lost connection to F2's stream · Error HM-R03 · the connection was closed".into(),
            25
        ))
    );
}

#[test]
fn p4_friend_removed_ends_stream_watch_invitation() {
    let mut h = H::streaming();
    let v = h.viewer(ana());
    h.viewer(friend(1));
    let (_, wop) = h.watch(ana());
    let out = h.ev(Event::FriendRemoved(ana().key));
    assert_eq!(sends(&out, v), vec![Send::End]);
    assert_eq!(sends(&out, wop), vec![Send::End]);
    assert!(out.iter().any(|e| matches!(e, Effect::DestroyWindow(_))));
    assert_eq!(
        badge(&out),
        Some(Some(("F1 is watching".into(), "F1".into())))
    );
    // An invitation and an asking of that key end without Not now.
    let (iop, id) = h.invitation(friend(2), 7);
    let (aop, _) = h.ask(friend(2));
    let out = h.ev(Event::FriendBlocked(friend(2).key));
    assert!(out.contains(&Effect::CardDone(CardKind::StreamOffer, id)));
    assert!(h.cancelled.contains(&iop) && h.cancelled.contains(&aop));
    assert_eq!(facts(&out, &CallFact::TakeDecline), 0);
    assert_eq!(facts(&out, &CallFact::OfferDeclined(friend(2).key)), 0);
    // `IdentityChanged` ends the rest.
    let out = h.ev(Event::IdentityChanged);
    assert_eq!(titles(&out), vec!["Stream ended"]);
}

#[test]
fn p2_stream_note_without_whole_secret_is_kept() {
    let mut h = H::new();
    let out = h.ev(Event::StreamNote {
        from: ana(),
        age_s: 1,
        secret: vec![1; 5],
        ticket: 3,
    });
    let id = card_id(&out, CardKind::StreamOffer);
    let out = h.ev(Event::CardShown {
        kind: CardKind::StreamOffer,
        id,
        sound: false,
    });
    assert!(starts(&out).is_empty(), "its channel cannot open");
    let out = h.ev(Event::StreamNote {
        from: ana(),
        age_s: 61,
        secret: vec![2; 16],
        ticket: 4,
    });
    assert_eq!(out.len(), 2, "Done and CallHeard only: too old");
}

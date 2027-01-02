//! `transfer.md` *Tests*: the sender's side (S, C.1, state table *Outgoing transfer*) as event lists on fake time.

use holm_social::beam::send::{Event as E, Kind, NO_ANSWER, Out, Outgoing, Phase};

fn friend(send_later: bool, queued: bool) -> Kind {
    Kind::Friend {
        key: "K1".into(),
        name: "Lena".into(),
        send_later,
        queued,
    }
}

fn titles(out: &[Out]) -> Vec<String> {
    out.iter()
        .filter_map(|o| match o {
            Out::Card { title, .. } => Some(title.clone()),
            _ => None,
        })
        .collect()
}

fn lines(out: &[Out]) -> Vec<String> {
    out.iter()
        .filter_map(|o| match o {
            Out::Card { line, .. } => Some(line.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn friend_send_all_the_way() {
    let (mut o, out) = Outgoing::start(friend(true, false), 2, 3 * 1_048_576 + 5);
    assert_eq!(titles(&out), ["Asking Lena…"]);
    assert!(out.contains(&Out::Ask));
    assert_eq!(o.on(0, E::Go), [Out::Post { again: false }]);
    let out = o.on(0, E::Posted);
    assert!(out.contains(&Out::Start { wait: Some(40_000) }));
    assert_eq!(titles(&out), ["Checking if Lena is available…"]);
    let out = o.on(1_000, E::Met);
    assert_eq!(titles(&out), ["Lena's notch is open"]);
    assert!(out.contains(&Out::ArmNoAnswer));
    assert_eq!(
        titles(&o.on(2_000, E::Answer { yes: true })),
        ["Sending to Lena · 0%"]
    );
    assert_eq!(
        titles(&o.on(
            2_100,
            E::Progress {
                sent: 50,
                total: 100
            }
        )),
        ["Sending to Lena · 50%"]
    );
    assert!(
        o.on(
            2_100,
            E::Progress {
                sent: 50,
                total: 100
            }
        )
        .is_empty()
    );
    assert_eq!(
        titles(&o.on(2_200, E::AllWritten)),
        ["Sending to Lena · 100%"]
    );
    let out = o.on(9_000, E::Received);
    assert_eq!(titles(&out), ["Sent to Lena"]);
    assert!(out.contains(&Out::SentForAchievements { items: 2, mib: 3 }));
    assert_eq!(o.phase, Phase::Ended);
    assert!(o.on(9_100, E::Received).is_empty());
}

#[test]
fn spacing_waits_then_asks_again_and_cancel_sends_nothing() {
    let (mut o, _) = Outgoing::start(friend(true, false), 1, 1);
    let out = o.on(0, E::Wait { at: 30_000 });
    assert!(out.contains(&Out::ArmPace(30_000)));
    assert_eq!(o.phase, Phase::Spacing);
    assert_eq!(o.on(30_000, E::Pace), [Out::Ask]);
    o.on(30_000, E::Wait { at: 60_000 });
    let out = o.on(31_000, E::Cancel);
    assert!(out.contains(&Out::Stop { cancel: false }));
    assert_eq!(titles(&out), ["Cancelled"]);
}

#[test]
fn post_failed_is_not_queued() {
    let (mut o, _) = Outgoing::start(friend(true, false), 1, 1);
    o.on(0, E::Go);
    let out = o.on(
        0,
        E::PostFailed {
            number: Some("4".into()),
        },
    );
    assert_eq!(lines(&out), ["Error HM-I01 · 4"]);
    assert!(!out.contains(&Out::Queue));
}

#[test]
fn nobody_came_queues_a_friend_and_says_blocked_without_relay() {
    let (mut o, _) = Outgoing::start(friend(true, false), 1, 1);
    o.on(0, E::Go);
    o.on(0, E::Posted);
    let out = o.on(
        40_000,
        E::NobodyCame {
            reached_relay: true,
        },
    );
    assert!(out.contains(&Out::Queue) && out.contains(&Out::SendFailed("K1".into())));
    assert_eq!(titles(&out), ["Couldn't reach Lena right now"]);

    let (mut o, _) = Outgoing::start(friend(true, false), 1, 1);
    o.on(0, E::Go);
    o.on(0, E::Posted);
    let out = o.on(
        40_000,
        E::NobodyCame {
            reached_relay: false,
        },
    );
    assert!(out.contains(&Out::Queue));
    assert!(lines(&out)[0].contains("HM-R01"));

    let (mut o, _) = Outgoing::start(friend(false, false), 1, 1);
    o.on(0, E::Go);
    o.on(0, E::Posted);
    let out = o.on(
        40_000,
        E::NobodyCame {
            reached_relay: true,
        },
    );
    assert!(!out.contains(&Out::Queue));
    assert_eq!(titles(&out), ["Lena isn't available"]);
}

#[test]
fn own_computer_posts_again_after_ten_seconds() {
    let (mut o, out) = Outgoing::start(
        Kind::Own {
            device: "D1".into(),
            name: "Laptop".into(),
        },
        1,
        1,
    );
    assert!(out.contains(&Out::Post { again: false }));
    let out = o.on(0, E::Posted);
    assert!(out.contains(&Out::ArmOwnRepeat));
    assert_eq!(o.on(10_000, E::OwnRepeat), [Out::Post { again: true }]);
    assert!(o.on(10_000, E::PostFailed { number: None }).is_empty());
    let out = o.on(
        40_000,
        E::NobodyCame {
            reached_relay: true,
        },
    );
    assert!(out.contains(&Out::DeviceSendFailed("D1".into())) && out.contains(&Out::DevicesWanted));
    assert!(lines(&out)[0].contains("HM-R02"));
}

#[test]
fn code_send() {
    let (mut o, out) = Outgoing::start(Kind::Code, 1, 1);
    assert_eq!(out, [Out::MakeCode]);
    let out = o.on(
        0,
        E::Code {
            code: "7-apple-river".into(),
            copied: false,
        },
    );
    assert_eq!(titles(&out), ["Send this code to your friend"]);
    assert!(out.contains(&Out::Start {
        wait: Some(15 * 60_000)
    }));
    let out = o.on(
        900_000,
        E::NobodyCame {
            reached_relay: true,
        },
    );
    assert_eq!(titles(&out), ["The code expired"]);

    let (mut o, _) = Outgoing::start(Kind::Code, 1, 1);
    o.on(
        0,
        E::Code {
            code: "c".into(),
            copied: true,
        },
    );
    assert_eq!(titles(&o.on(1, E::Met)), ["Your friend is connected"]);
    assert_eq!(
        titles(&o.on(2, E::Answer { yes: false })),
        ["Your friend declined"]
    );
}

#[test]
fn declined_friend_is_told_and_queue_row_marked() {
    let (mut o, _) = Outgoing::start(friend(true, true), 1, 1);
    o.on(0, E::Go);
    o.on(0, E::Posted);
    o.on(0, E::Met);
    let out = o.on(1, E::Answer { yes: false });
    assert_eq!(titles(&out), ["Lena declined"]);
    assert!(out.contains(&Out::FriendNo("K1".into())) && out.contains(&Out::QueueDeclined));
}

#[test]
fn early_relay_close_and_no_answer_count_as_nobody_came() {
    let closed = E::Closed {
        line: "Error HM-R03".into(),
        shrunk: None,
    };
    let (mut o, _) = Outgoing::start(friend(true, false), 1, 1);
    o.on(0, E::Go);
    o.on(0, E::Posted);
    o.on(1_000, E::Met);
    assert!(o.on(10_999, closed.clone()).contains(&Out::Queue));

    let (mut o, _) = Outgoing::start(friend(true, false), 1, 1);
    o.on(0, E::Go);
    o.on(0, E::Posted);
    o.on(1_000, E::Met);
    let out = o.on(11_000, closed.clone());
    assert!(!out.contains(&Out::Queue));
    assert_eq!(lines(&out), ["Error HM-R03"]);

    let (mut o, _) = Outgoing::start(friend(true, false), 1, 1);
    o.on(0, E::Go);
    o.on(0, E::Posted);
    o.on(1_000, E::Met);
    assert!(o.on(1_000 + NO_ANSWER - 1, E::NoAnswer).is_empty());
    assert!(o.on(1_000 + NO_ANSWER, E::NoAnswer).contains(&Out::Queue));

    let (mut o, _) = Outgoing::start(Kind::Code, 1, 1);
    o.on(
        0,
        E::Code {
            code: "c".into(),
            copied: true,
        },
    );
    o.on(0, E::Met);
    assert_eq!(lines(&o.on(NO_ANSWER, E::NoAnswer)), ["Error HM-R03"]);
}

#[test]
fn cancel_after_offer_sends_06_and_shrunk_file_is_named() {
    let (mut o, _) = Outgoing::start(friend(true, false), 1, 1);
    o.on(0, E::Go);
    o.on(0, E::Posted);
    assert!(o.on(0, E::Cancel).contains(&Out::Stop { cancel: false }));

    let (mut o, _) = Outgoing::start(friend(true, false), 1, 1);
    o.on(0, E::Go);
    o.on(0, E::Posted);
    o.on(0, E::Met);
    o.on(0, E::Answer { yes: true });
    assert!(o.on(0, E::BeamOff).contains(&Out::Stop { cancel: true }));

    let (mut o, _) = Outgoing::start(friend(true, false), 1, 1);
    o.on(0, E::Go);
    o.on(0, E::Posted);
    o.on(0, E::Met);
    o.on(0, E::Answer { yes: true });
    let out = o.on(
        0,
        E::Closed {
            line: "x".into(),
            shrunk: Some("a.jpg".into()),
        },
    );
    assert_eq!(lines(&out), ["a.jpg changed while it was sent"]);
}

#[test]
fn wrong_order_messages_are_hm_p01() {
    let (mut o, _) = Outgoing::start(friend(true, false), 1, 1);
    o.on(0, E::Go);
    o.on(0, E::Posted);
    o.on(0, E::Met);
    assert_eq!(lines(&o.on(0, E::Received)), ["Error HM-P01"]);
}

fn nearby(name: &str, friends: &[&str]) -> Kind {
    Kind::Nearby {
        name: name.into(),
        friends: friends
            .iter()
            .enumerate()
            .map(|(i, f)| (format!("K{i}"), f.to_string()))
            .collect(),
        send_later: true,
    }
}

#[test]
fn lan_send_and_its_fallback() {
    let (mut o, out) = Outgoing::start(nearby("Mo", &[]), 1, 0);
    assert!(out.contains(&Out::Start { wait: None }));
    o.on(
        0,
        E::LanKey {
            check_code: "123456".into(),
        },
    );
    assert_eq!(
        lines(&o.on(0, E::Met)),
        ["Check code 123456 · waiting for them to accept…"]
    );
    o.on(0, E::Answer { yes: true });
    // A batch of total 0 shows 100 %.
    assert_eq!(
        titles(&o.on(0, E::Progress { sent: 0, total: 0 })),
        ["Sending to Mo · 100%"]
    );

    let (mut o, _) = Outgoing::start(nearby(" mo ", &["Mo", "Zoe"]), 1, 0);
    let out = o.on(
        0,
        E::LanFailed {
            wrong_key: false,
            after_key: false,
        },
    );
    assert!(out.contains(&Out::Fallback {
        key: "K0".into(),
        name: "Mo".into()
    }));
    assert!(out.contains(&Out::Ask));

    let (mut o, _) = Outgoing::start(nearby("Mo", &["mo", "MO"]), 1, 0);
    assert!(
        lines(&o.on(
            0,
            E::LanFailed {
                wrong_key: false,
                after_key: false
            }
        ))[0]
            .contains("HM-R02")
    );
    let (mut o, _) = Outgoing::start(nearby("", &[""]), 1, 0);
    assert!(
        lines(&o.on(
            0,
            E::LanFailed {
                wrong_key: false,
                after_key: false
            }
        ))[0]
            .contains("HM-R02")
    );
    let (mut o, _) = Outgoing::start(nearby("Mo", &["Mo"]), 1, 0);
    assert_eq!(
        lines(&o.on(
            0,
            E::LanFailed {
                wrong_key: true,
                after_key: false
            }
        )),
        ["Error HM-P01"]
    );
    let (mut o, _) = Outgoing::start(nearby("Mo", &["Mo"]), 1, 0);
    assert_eq!(
        lines(&o.on(
            0,
            E::LanFailed {
                wrong_key: false,
                after_key: true
            }
        )),
        ["Error HM-R03"]
    );
}

//! `transfer.md` *Tests*: the Desk's receiving side as event lists on fake time (R, A, K, M.6, M.7).

use holm_social::beam::desk::{
    Card, Desk, End, Event as E, From, Kind, Meeter, Out, WAIT_CODE, WAIT_FRIEND,
};
use holm_wire::transfer::{Offer, OfferFile, new_beam_code};

fn offer(files: &[(&str, i64)]) -> Offer {
    Offer {
        sender: Some("Mo".into()),
        files: files
            .iter()
            .map(|(n, s)| OfferFile {
                name: Some(n.to_string()),
                size: *s,
            })
            .collect(),
        text: false,
    }
}

fn lena() -> From {
    From::Friend {
        key: "K1".into(),
        name: "Lena".into(),
    }
}

fn own() -> From {
    From::Own {
        device: "D1".into(),
        name: "Laptop".into(),
    }
}

fn note(from: From, secret: u8) -> E {
    E::FilesNote {
        from,
        secret: [secret; 16],
        sent_at: 1_000,
        now_wall: 2_000,
        ticket: 7,
    }
}

fn cards(out: &[Out]) -> Vec<&Card> {
    out.iter()
        .filter_map(|o| if let Out::Card(c) = o { Some(c) } else { None })
        .collect()
}

fn card(out: &[Out]) -> &Card {
    cards(out).pop().expect("a card")
}

fn start(out: &[Out]) -> (u64, Meeter, bool) {
    out.iter()
        .find_map(|o| {
            if let Out::Start {
                op,
                meeter,
                auto_no,
                ..
            } = o
            {
                Some((*op, meeter.clone(), *auto_no))
            } else {
                None
            }
        })
        .expect("a Start")
}

/// A friend's note, its card shown; returns the Session's op.
fn met_friend(d: &mut Desk, from: From) -> (u64, u64) {
    let out = d.on(0, note(from, 1));
    assert_eq!(out[0], Out::RelayDone(7));
    let c = card(&out).clone();
    let out = d.on(
        0,
        E::CardShown {
            id: c.id,
            sound: true,
        },
    );
    let (op, meeter, auto) = start(&out);
    assert!(!auto);
    assert_eq!(
        meeter,
        Meeter::Transit {
            secret: [1; 16],
            wait: WAIT_FRIEND
        }
    );
    (op, c.id)
}

#[test]
fn m7_met_without_offer_shows_nothing_and_ends_as_gone() {
    let mut d = Desk::default();
    let out = d.on(0, note(lena(), 1));
    let c = card(&out);
    assert_eq!(
        (c.kind, c.title.as_str(), c.line.as_str()),
        (
            Kind::FileOffer,
            "Lena is sending you something",
            "Connecting…"
        )
    );
    assert!(out.contains(&Out::Busy(true)));
    // No Session before the card is shown (R.2 step 4).
    assert!(!out.iter().any(|o| matches!(o, Out::Start { .. })));
    let id = c.id;
    let (op, ..) = start(&d.on(0, E::CardShown { id, sound: true }));
    // A try met (maybe our own lost connection, F12), then the Session retried and met again: nothing shows.
    assert_eq!(d.on(1_000, E::Met { op }), vec![]);
    assert_eq!(d.on(11_000, E::Met { op }), vec![]);
    let out = d.on(
        26_000,
        E::Ended {
            op,
            end: End::NobodyCame {
                reached_relay: true,
            },
        },
    );
    assert!(out.contains(&Out::CardDone(id)));
    let c = card(&out);
    assert_eq!(
        (c.title.as_str(), c.line.as_str()),
        ("Lena is gone", "They cancelled or went offline")
    );
    assert!(out.contains(&Out::Busy(false)));
    assert!(d.slot.is_free());
    assert!(
        !out.iter()
            .any(|o| matches!(o, Out::Chime | Out::OfferDeclined(_)))
    );
}

#[test]
fn m7_offer_after_a_retry_asks_once_with_chime() {
    let mut d = Desk::default();
    let (op, id) = met_friend(&mut d, lena());
    d.on(1_000, E::Met { op });
    d.on(11_000, E::Met { op });
    let out = d.on(
        12_000,
        E::Asked {
            op,
            offer: offer(&[("photo.jpg", 2048)]),
        },
    );
    let c = card(&out);
    assert_eq!(
        (c.id, c.title.as_str(), c.line.as_str()),
        (id, "Lena wants to send you", "photo.jpg · 2 KB")
    );
    assert_eq!(c.buttons, vec!["Accept", "Decline"]);
    assert!(out.contains(&Out::Chime));
    assert!(out.contains(&Out::ArmQuestion(72_000)));
    // An Offer before `Met` is late, not a question.
    let mut d = Desk::default();
    let (op, _) = met_friend(&mut d, lena());
    assert_eq!(
        d.on(
            0,
            E::Asked {
                op,
                offer: offer(&[("a", 1)])
            }
        ),
        vec![]
    );
    assert_eq!(d.slot.late, 1);
}

#[test]
fn m6_code_receiver_nobody_and_blocked() {
    let (code, secret) = new_beam_code().unwrap();
    for (reached, title, line) in [
        (
            true,
            "No sender found",
            "The code expired or was already used",
        ),
        (false, "Couldn't receive", "(HM-R01)"),
    ] {
        let mut d = Desk::default();
        assert_eq!(d.on(0, E::ReceiveWithCode), vec![Out::ReadClipboard]);
        let out = d.on(
            0,
            E::ClipboardText(Some(format!(
                "hey, holm beam code: {}",
                code.to_lowercase()
            ))),
        );
        let c = card(&out);
        assert_eq!(
            (c.kind, c.title.as_str(), c.line.as_str()),
            (Kind::Transfer, "Connecting…", "Waiting for the sender")
        );
        let id = c.id;
        let (op, meeter, _) = start(&d.on(0, E::CardShown { id, sound: true }));
        assert_eq!(
            meeter,
            Meeter::Transit {
                secret: *secret.expose(),
                wait: WAIT_CODE
            }
        );
        d.on(1, E::Met { op });
        let out = d.on(
            WAIT_CODE,
            E::Ended {
                op,
                end: End::NobodyCame {
                    reached_relay: reached,
                },
            },
        );
        let c = card(&out);
        assert_eq!(c.title, title);
        assert!(c.line.ends_with(line), "{}", c.line);
    }
}

#[test]
fn k3_code_by_hand_refusals() {
    let (code, _) = new_beam_code().unwrap();
    let mut d = Desk::default();
    d.on(0, E::ReceiveWithCode);
    assert_eq!(
        d.on(0, E::ClipboardText(Some("ordinary text".into()))),
        vec![Out::Line("Copy your friend's Holm code first".into())]
    );
    d.on(0, E::OwnCode(code.clone()));
    d.on(0, E::ReceiveWithCode);
    assert_eq!(
        d.on(0, E::ClipboardText(Some(code.clone()))),
        vec![Out::Line(
            "That's your own code – send it to a friend".into()
        )]
    );
    let (other, _) = new_beam_code().unwrap();
    met_friend(&mut d, lena());
    d.on(0, E::ReceiveWithCode);
    assert_eq!(
        d.on(0, E::ClipboardText(Some(other))),
        vec![Out::Line("Wait until the current task finishes".into())]
    );
    // A clipboard answer nobody asked for starts nothing.
    let mut d = Desk::default();
    assert_eq!(d.on(0, E::ClipboardText(Some(code))), vec![]);
}

#[test]
fn k2_code_offered_once_not_own_not_while_busy() {
    let (code, _) = new_beam_code().unwrap();
    let mut d = Desk::default();
    let text = format!("hey, holm beam code: {}", code.to_lowercase());
    let out = d.on(0, E::ClipboardCode(text.clone()));
    let c = card(&out).clone();
    assert_eq!(
        (c.kind, c.title.as_str()),
        (Kind::CodeOffer, "Holm code copied")
    );
    assert_eq!(c.buttons, vec!["Receive", "Not now"]);
    d.on(0, E::CardAnswered { id: c.id, n: 1 });
    assert_eq!(
        d.on(0, E::ClipboardCode(text.clone())),
        vec![],
        "offered once"
    );
    assert_eq!(
        d.on(0, E::ClipboardCode(format!("X{code}"))),
        vec![],
        "XWN- is no code"
    );
    let (mine, _) = new_beam_code().unwrap();
    d.on(0, E::OwnCode(mine.clone()));
    assert_eq!(d.on(0, E::ClipboardCode(mine)), vec![]);
    // *Receive* starts the code receive.
    let mut d = Desk::default();
    let c = card(&d.on(0, E::ClipboardCode(text.clone()))).clone();
    let out = d.on(0, E::CardAnswered { id: c.id, n: 0 });
    assert_eq!(card(&out).title, "Connecting…");
    // Not while the slot is taken.
    let mut d = Desk::default();
    met_friend(&mut d, lena());
    assert_eq!(d.on(0, E::ClipboardCode(text)), vec![]);
}

#[test]
fn a_automatic_noes_two_at_once_and_missed_lines() {
    let mut d = Desk::default();
    met_friend(&mut d, lena());
    d.on(0, E::NotchCanShow(false));
    let out = d.on(
        0,
        note(
            From::Friend {
                key: "K2".into(),
                name: "Noah".into(),
            },
            2,
        ),
    );
    let (a1, _, auto) = start(&out);
    assert!(auto);
    assert_eq!(d.declines, 1);
    assert!(
        !out.iter()
            .any(|o| matches!(o, Out::Line(_) | Out::Chime | Out::OfferDeclined(_)))
    );
    let out = d.on(
        0,
        note(
            From::Friend {
                key: "K3".into(),
                name: "Ada".into(),
            },
            3,
        ),
    );
    start(&out);
    assert_eq!(d.on(0, E::TakeDecline), vec![Out::DeclineGranted(false)]);
    // Third: nothing answered; a LAN one is closed; every sender is still missed.
    let out = d.on(
        0,
        E::LanOffer {
            conn: 9,
            address: "192.168.1.5".into(),
            check_code: "123456".into(),
            offer: offer(&[("a", 1)]),
        },
    );
    assert_eq!(out, vec![Out::NearbyDrop(9)]);
    let out = d.on(0, E::NotchCanShow(true));
    assert_eq!(
        out,
        vec![
            Out::Line("Noah wanted to send you something".into()),
            Out::Line("Ada wanted to send you something".into()),
            Out::Line("Mo (LAN) wanted to send you something".into()),
        ]
    );
    assert_eq!(d.on(0, E::NotchCanShow(true)), vec![], "cleared");
    d.on(
        5_000,
        E::Ended {
            op: a1,
            end: End::Cancelled,
        },
    );
    assert_eq!(d.declines, 1);
    assert_eq!(d.on(0, E::TakeDecline), vec![Out::DeclineGranted(true)]);
    d.on(0, E::ReturnDecline);
    assert_eq!(d.declines, 1);
}

#[test]
fn calls_busy_and_refused_card_give_an_automatic_no() {
    let mut d = Desk::default();
    d.on(0, E::CallsBusy(true));
    let out = d.on(0, note(lena(), 1));
    assert!(start(&out).2);
    assert!(out.contains(&Out::Line("Lena wanted to send you something".into())));
    let mut d = Desk::default();
    let c = card(&d.on(0, note(lena(), 1))).clone();
    let out = d.on(0, E::CardRefused { id: c.id });
    assert!(start(&out).2);
    assert!(d.slot.is_free());
}

#[test]
fn r1_r2_old_ahead_off_and_own_repeats() {
    let mut d = Desk::default();
    let old = E::FilesNote {
        from: lena(),
        secret: [1; 16],
        sent_at: 0,
        now_wall: 45_000,
        ticket: 3,
    };
    assert_eq!(d.on(0, old), vec![Out::RelayDone(3)]);
    let ahead = E::FilesNote {
        from: lena(),
        secret: [1; 16],
        sent_at: 300_001,
        now_wall: 0,
        ticket: 4,
    };
    assert_eq!(d.on(0, ahead), vec![Out::RelayDone(4)]);
    d.on(0, E::Permit(false));
    assert_eq!(d.on(0, note(lena(), 1)), vec![Out::RelayDone(7)]);
    d.on(0, E::Permit(true));
    d.on(0, E::BeamOn(false));
    assert_eq!(d.on(0, note(lena(), 1)), vec![Out::RelayDone(7)]);
    // Own repeat within 45 s: ignored, the first transfer goes on (F24).
    let mut d = Desk::default();
    let (op, _) = met_friend(&mut d, own());
    assert_eq!(d.on(10_000, note(own(), 1)), vec![Out::RelayDone(7)]);
    d.on(
        20_000,
        E::Ended {
            op,
            end: End::Cancelled,
        },
    );
    assert_eq!(d.on(44_999, note(own(), 1)), vec![Out::RelayDone(7)]);
    assert!(
        cards(&d.on(45_000, note(own(), 1))).len() == 1,
        "remembered only 45 s"
    );
}

#[test]
fn own_computer_accepts_photo_asks_setup() {
    let mut d = Desk::default();
    let (op, _) = met_friend(&mut d, own());
    d.on(0, E::Met { op });
    let out = d.on(
        0,
        E::Asked {
            op,
            offer: offer(&[("photo.jpg", 10)]),
        },
    );
    assert!(out.contains(&Out::Downloads(op)));
    assert!(
        !out.iter()
            .any(|o| matches!(o, Out::Chime | Out::AcceptClicked | Out::Card(_)))
    );
    let mut d = Desk::default();
    let (op, _) = met_friend(&mut d, own());
    d.on(0, E::Met { op });
    let out = d.on(
        0,
        E::Asked {
            op,
            offer: offer(&[("photo.jpg", 10), ("setup.exe", 10)]),
        },
    );
    let c = card(&out);
    assert_eq!(
        c.line,
        "Includes a program: setup.exe · photo.jpg +1 more · 20 B"
    );
    assert!(out.contains(&Out::Chime));
}

#[test]
fn question_60s_decline_and_guarded_cancel() {
    let mut d = Desk::default();
    let (op, id) = met_friend(&mut d, lena());
    d.on(0, E::Met { op });
    d.on(
        0,
        E::Asked {
            op,
            offer: offer(&[("a.txt", 1)]),
        },
    );
    let out = d.on(60_000, E::QuestionEnd);
    assert!(out.contains(&Out::Answer {
        op,
        yes: false,
        folder: None
    }));
    assert!(out.contains(&Out::OfferDeclined("K1".into())));
    assert!(out.contains(&Out::CardDone(id)));
    let c = card(&out);
    assert_eq!(
        (c.title.as_str(), c.line.as_str()),
        ("Declined", "Nothing was saved from Lena")
    );
    // Accept, then *Cancel* within 600 ms does nothing; after it, it stops.
    let mut d = Desk::default();
    let (op, id) = met_friend(&mut d, lena());
    d.on(0, E::Met { op });
    d.on(
        0,
        E::Asked {
            op,
            offer: offer(&[("a.txt", 1)]),
        },
    );
    let out = d.on(1_000, E::CardAnswered { id, n: 0 });
    assert!(out.contains(&Out::AcceptClicked) && out.contains(&Out::Downloads(op)));
    assert_eq!(d.on(1_599, E::CardAnswered { id, n: 0 }), vec![]);
    let out = d.on(1_600, E::CardAnswered { id, n: 0 });
    assert!(out.contains(&Out::Stop(op)));
}

#[test]
fn r5_yes_after_space_and_partial_then_saved_card() {
    for checked_first in [false, true] {
        let mut d = Desk::default();
        let (op, id) = met_friend(&mut d, lena());
        d.on(0, E::Met { op });
        d.on(
            0,
            E::Asked {
                op,
                offer: offer(&[("a.txt", 10), ("b.txt", 10)]),
            },
        );
        d.on(0, E::CardAnswered { id, n: 0 });
        let out = d.on(
            0,
            E::DownloadsFolder {
                op,
                path: Some("D".into()),
            },
        );
        assert_eq!(
            out,
            vec![Out::FreeSpace {
                op,
                folder: "D".into()
            }]
        );
        let out = d.on(0, E::FreeSpace { op, bytes: None });
        assert_eq!(
            out,
            vec![Out::AddPartial {
                op,
                folder: "D".into()
            }]
        );
        let out = d.on(0, E::PartialSaved { op });
        assert!(out.contains(&Out::Answer {
            op,
            yes: true,
            folder: Some("D".into())
        }));
        assert_eq!(card(&out).title, "Receiving from Lena");
        assert_eq!(
            card(&d.on(
                0,
                E::Progress {
                    op,
                    bytes: 10,
                    total: 20
                }
            ))
            .percent,
            Some(50)
        );
        let out = d.on(
            0,
            E::Received {
                op,
                saved: vec!["D/a.txt".into(), "D/b.txt".into()],
            },
        );
        assert!(out.contains(&Out::Check {
            op,
            paths: vec!["D/a.txt".into(), "D/b.txt".into()]
        }));
        let (a, b) = (
            E::Checked {
                op,
                dangerous: true,
            },
            E::Ended {
                op,
                end: End::Received,
            },
        );
        let (a, b) = if checked_first { (a, b) } else { (b, a) };
        assert!(cards(&d.on(0, a)).is_empty());
        let out = d.on(0, b);
        let c = card(&out);
        assert_eq!(
            (c.title.as_str(), c.line.as_str()),
            ("Saved a.txt +1 more", "From Lena · in Downloads")
        );
        assert_eq!(
            c.buttons,
            vec!["Show", "OK"],
            "no Open for a dangerous file"
        );
        assert!(d.slot.is_free());
    }
    // Too little space: its own card, no pause.
    let mut d = Desk::default();
    let (op, id) = met_friend(&mut d, lena());
    d.on(0, E::Met { op });
    d.on(
        0,
        E::Asked {
            op,
            offer: offer(&[("a.txt", 10)]),
        },
    );
    d.on(0, E::CardAnswered { id, n: 0 });
    d.on(
        0,
        E::DownloadsFolder {
            op,
            path: Some("D".into()),
        },
    );
    let out = d.on(
        0,
        E::FreeSpace {
            op,
            bytes: Some(50 * 1024 * 1024 + 10),
        },
    );
    assert!(out.contains(&Out::Answer {
        op,
        yes: false,
        folder: None
    }));
    assert_eq!(card(&out).title, "Not enough space");
    assert!(!out.iter().any(|o| matches!(o, Out::OfferDeclined(_))));
}

#[test]
fn lan_question_first_with_warnings_and_decline_pause() {
    let mut d = Desk::default();
    let o = offer(&[("setup.exe", 5), ("photo.jpg", 5)]);
    let out = d.on(
        0,
        E::LanOffer {
            conn: 4,
            address: "192.168.1.5".into(),
            check_code: "123456".into(),
            offer: o,
        },
    );
    let c = card(&out).clone();
    assert_eq!(c.title, "Mo (LAN) wants to send you");
    assert_eq!(
        c.line,
        "Includes a program: setup.exe · Nearby, not verified · Code 123456 · setup.exe +1 more · 10 B"
    );
    let out = d.on(
        0,
        E::CardShown {
            id: c.id,
            sound: true,
        },
    );
    assert_eq!(start(&out).1, Meeter::LanAccepted { conn: 4 });
    assert!(out.contains(&Out::Chime) && out.contains(&Out::ArmQuestion(60_000)));
    // A second LAN connection while the slot is a LAN receive is closed.
    let out = d.on(
        0,
        E::LanOffer {
            conn: 5,
            address: "192.168.1.6".into(),
            check_code: "1".into(),
            offer: offer(&[("a", 1)]),
        },
    );
    assert!(out.contains(&Out::NearbyDrop(5)) || start(&out).2);
    let out = d.on(0, E::CardAnswered { id: c.id, n: 1 });
    assert!(out.contains(&Out::NearbyDeclined("192.168.1.5".into())));
}

#[test]
fn sender_cancelled_and_bad_offer() {
    let mut d = Desk::default();
    let (op, _) = met_friend(&mut d, lena());
    d.on(0, E::Met { op });
    d.on(
        0,
        E::Asked {
            op,
            offer: offer(&[("a", 1)]),
        },
    );
    let c = card(&d.on(
        0,
        E::Ended {
            op,
            end: End::SenderCancelled,
        },
    ))
    .clone();
    assert_eq!(
        (c.title.as_str(), c.line.as_str()),
        ("Sender cancelled", "They cancelled before you responded")
    );
    let mut d = Desk::default();
    let (op, id) = met_friend(&mut d, lena());
    let out = d.on(
        0,
        E::Ended {
            op,
            end: End::BadOffer,
        },
    );
    assert!(out.contains(&Out::CardDone(id)) && cards(&out).is_empty());
    assert!(d.slot.is_free());
}

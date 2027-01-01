//! `transfer.md` *Tests*: "Share view: chip order, hint lines, highlight kept when a friend comes online, 250 ms
//! close, Beam off" (BEA-002) and "Click mode … closed after 900 ms" (BEA-003), as event lists.

use holm_social::beam::share::{
    Chip, Friend, Gate, Mode, Own, Peer, People, ShareView, ViewEvent as V, ViewOut as O, hint, on,
    title,
};

fn friend(key: &str, online: bool) -> Friend {
    Friend {
        key: key.into(),
        name: key.into(),
        colour: "#123456".into(),
        picture: String::new(),
        online,
    }
}

fn peer(id: &str, name: &str) -> Peer {
    Peer {
        id: id.into(),
        name: name.into(),
        address: "192.168.1.9".into(),
    }
}

fn people() -> People {
    People {
        friends: vec![friend("lena", false), friend("noah", false)],
        own: vec![
            Own {
                id: "d2".into(),
                name: "laptop".into(),
            },
            Own {
                id: "d1".into(),
                name: "Desk".into(),
            },
        ],
        peers: vec![peer("p1", "Kim")],
    }
}

fn enter(mode: Mode) -> V {
    V::Enter {
        items: vec!["C:/x/photo.jpg".into()],
        mode,
        gate: Gate::default(),
    }
}

fn open(p: &People, mode: Mode, beam: bool) -> Option<ShareView> {
    let mut v = None;
    assert_eq!(on(&mut v, p, beam, enter(mode)), [O::Opened]);
    v
}

#[test]
fn chip_order() {
    let v = open(&people(), Mode::Drag, true).unwrap();
    assert_eq!(
        v.chips,
        [
            Chip::Friend("lena".into()),
            Chip::Friend("noah".into()),
            Chip::OwnComputer("d1".into()),
            Chip::OwnComputer("d2".into()),
            Chip::Lan("p1".into()),
            Chip::Phone,
            Chip::Shelf,
            Chip::Code
        ]
    );
}

#[test]
fn peers_hidden_and_capped() {
    let mut p = people();
    p.peers = (0..9)
        .map(|i| peer(&format!("p{i}"), &format!("n{i}")))
        .collect();
    p.peers.push(peer("x", " L aptop "));
    p.peers.push(peer("y", "lena"));
    let v = open(&p, Mode::Drag, true).unwrap();
    let lan: Vec<_> = v
        .chips
        .iter()
        .filter(|c| matches!(c, Chip::Lan(_)))
        .cloned()
        .collect();
    // Named like an own computer: hidden; named like a friend: stays. Then 6 by name.
    assert_eq!(lan.len(), 6);
    assert!(!lan.contains(&Chip::Lan("x".into())));
    assert!(lan.contains(&Chip::Lan("y".into())));
}

#[test]
fn hint_lines() {
    let mut p = people();
    assert_eq!(hint(&p, Mode::Click, true), "Click where it should go.");
    assert_eq!(hint(&p, Mode::Click, false), "Click Shelf to keep it here.");
    assert_eq!(
        hint(&p, Mode::Drag, false),
        "Drop it on Shelf to keep it here and drag it out later."
    );
    assert_eq!(
        hint(&p, Mode::Drag, true),
        "Drop it on a friend, on someone nearby, or on Code."
    );
    p.friends[0].online = true;
    assert!(hint(&p, Mode::Drag, true).ends_with("One friend is online."));
    p.friends[1].online = true;
    p.friends.push(friend("sam", false));
    assert!(hint(&p, Mode::Drag, true).ends_with("2 friends are online."));
    p.friends.clear();
    assert_eq!(
        hint(&p, Mode::Drag, true),
        "Drop it on a person, or on Code to send it anywhere."
    );
    p.peers.clear();
    assert_eq!(
        hint(&p, Mode::Drag, true),
        "No one with Holm on this network – drop it on Code to send it anywhere."
    );
    assert_eq!(title(&["C:/x/photo.jpg".into()], true), "Send “photo.jpg”");
    assert_eq!(title(&["a".into(), "b".into()], true), "Send 2 files");
    assert_eq!(title(&["/h/a.txt".into()], false), "“a.txt”");
}

#[test]
fn highlight_kept_when_a_friend_comes_online() {
    let p = people();
    let mut v = open(&p, Mode::Drag, true);
    on(&mut v, &p, true, V::Over(Chip::Friend("noah".into())));
    let before = v.as_ref().unwrap().chips.clone();
    let mut p2 = p.clone();
    p2.friends[0].online = true;
    on(&mut v, &p2, true, V::People(p2.clone()));
    assert_eq!(v.as_ref().unwrap().chips, before);
    assert_eq!(
        v.as_ref().unwrap().highlighted,
        Some(Chip::Friend("noah".into()))
    );
    assert_eq!(
        on(&mut v, &p2, true, V::DropOn(Chip::Friend("noah".into()))),
        [
            O::Send(Chip::Friend("noah".into()), vec!["C:/x/photo.jpg".into()]),
            O::Closed
        ]
    );
    assert!(v.is_none());
}

#[test]
fn different_people_replace_chips() {
    let p = people();
    let mut v = open(&p, Mode::Drag, true);
    on(&mut v, &p, true, V::Over(Chip::Lan("p1".into())));
    let mut p2 = p.clone();
    p2.peers.clear();
    on(&mut v, &p2, true, V::People(p2.clone()));
    assert!(!v.as_ref().unwrap().chips.contains(&Chip::Lan("p1".into())));
    assert_eq!(v.as_ref().unwrap().highlighted, None);
}

#[test]
fn closed_row() {
    let p = people();
    let mut v = None;
    for e in [
        V::Over(Chip::Code),
        V::DropOn(Chip::Code),
        V::DropBeside,
        V::PointerLeft,
        V::NoSign,
        V::Ended,
        V::People(p.clone()),
        V::BeamOff,
        V::QuestionTakesSlot,
    ] {
        assert_eq!(on(&mut v, &p, true, e), []);
        assert!(v.is_none());
    }
    for gate in [
        Gate {
            from_holm: true,
            ..Gate::default()
        },
        Gate {
            slot_taken: true,
            ..Gate::default()
        },
        Gate {
            calls_busy: true,
            ..Gate::default()
        },
        Gate {
            phone_link: true,
            ..Gate::default()
        },
    ] {
        assert_eq!(
            on(
                &mut v,
                &p,
                true,
                V::Enter {
                    items: vec!["a".into()],
                    mode: Mode::Drag,
                    gate
                }
            ),
            []
        );
    }
    assert_eq!(
        on(
            &mut v,
            &p,
            true,
            V::Enter {
                items: vec![],
                mode: Mode::Drag,
                gate: Gate::default()
            }
        ),
        []
    );
    assert!(v.is_none());
}

#[test]
fn open_row() {
    let p = people();
    // drag enters again: items replaced.
    let mut v = open(&p, Mode::Drag, true);
    assert_eq!(
        on(
            &mut v,
            &p,
            true,
            V::Enter {
                items: vec!["b".into(), "c".into()],
                mode: Mode::Drag,
                gate: Gate::default()
            }
        ),
        []
    );
    assert_eq!(v.as_ref().unwrap().items.len(), 2);
    // drop beside.
    assert_eq!(
        on(&mut v, &p, true, V::DropBeside),
        [O::Say("Drop it on a person or on “Code”".into()), O::Closed]
    );
    // pointer leaves: 250 ms (drag), then `ShareViewEnded` closes with nothing sent.
    let mut v = open(&p, Mode::Drag, true);
    assert_eq!(on(&mut v, &p, true, V::PointerLeft), [O::ArmClose(250)]);
    assert_eq!(on(&mut v, &p, true, V::Ended), [O::Closed]);
    // 3 s without a sign.
    let mut v = open(&p, Mode::Drag, true);
    assert_eq!(on(&mut v, &p, true, V::NoSign), [O::Closed]);
    // question takes the slot.
    let mut v = open(&p, Mode::Drag, true);
    assert_eq!(on(&mut v, &p, true, V::QuestionTakesSlot), [O::Closed]);
    // Beam off: only Shelf.
    let mut v = open(&p, Mode::Drag, true);
    on(&mut v, &p, true, V::BeamOff);
    assert_eq!(v.as_ref().unwrap().chips, [Chip::Shelf]);
    assert_eq!(
        on(&mut v, &p, false, V::DropBeside),
        [
            O::Say("Drop it on “Shelf” to keep it here".into()),
            O::Closed
        ]
    );
}

#[test]
fn beam_off_only_shelf() {
    let p = people();
    let mut v = open(&p, Mode::Drag, false);
    assert_eq!(v.as_ref().unwrap().chips, [Chip::Shelf]);
    assert_eq!(
        on(&mut v, &p, false, V::DropOn(Chip::Shelf)),
        [
            O::Send(Chip::Shelf, vec!["C:/x/photo.jpg".into()]),
            O::Closed
        ]
    );
}

#[test]
fn click_mode() {
    let p = people();
    let mut v = open(&p, Mode::Click, true);
    // a click beside the chips does nothing; leaving arms 900 ms; the close sends TargetPicking(None).
    assert_eq!(on(&mut v, &p, true, V::DropBeside), []);
    assert_eq!(on(&mut v, &p, true, V::PointerLeft), [O::ArmClose(900)]);
    assert_eq!(on(&mut v, &p, true, V::Ended), [O::PickingEnded, O::Closed]);
    // two files to a friend.
    let mut v = None;
    on(
        &mut v,
        &p,
        true,
        V::Enter {
            items: vec!["a".into(), "b".into()],
            mode: Mode::Click,
            gate: Gate::default(),
        },
    );
    assert_eq!(
        on(&mut v, &p, true, V::DropOn(Chip::Friend("lena".into()))),
        [
            O::Send(Chip::Friend("lena".into()), vec!["a".into(), "b".into()]),
            O::PickingEnded,
            O::Closed
        ]
    );
}

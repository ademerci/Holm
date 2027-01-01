//! Tests of `friends.md` that the core handler owns: FRD-005, FRD-006, FRD-012 (D5), FRD-013, FRD-017,
//! FRD-019, FRD-022, FRD-023, FRD-025, FRD-029 (N2), T1, T2, T4, T5 and the load state. Fake clock.

use super::*;
use crate::common::{Now, Ops, Out};
use crate::facts::AreaId;
use holm_base::msg::{Seed, Wall};
use holm_social::inbox::GroupAnswer;
use holm_wire::KeyText;
use holm_wire::code::FriendCard;
use holm_wire::note::Profile;

/// Keys of the points 1G to 4G of P-256 (public test values, no secret).
const K: [&str; 4] = [
    "MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAEaxfR8uEsQkf4vOblY6RA8ncDfYEt6zOg9KE5RdiYwpZP40Li_hp_m47n60p8D54WK84zV2sxXs7LtkBoN79R9Q",
    "MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAEfPJ7GI0DT36KUjgDBLUaw8CJaeJ38hs1pgtI_EdmmXgHd1UQ247QQCk9msafdDDbun2t5jzpgimeBLedInhz0Q",
    "MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAEXsvk0aYzCkTI9--VHUvxZebGtyHvramF-0FmG8bn_WyHNGQMSZj_fjdLBs4aZKLs2CqwNjhPuD2aebEnon1QMg",
    "MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAE4lNKNTLQj7ugLd5lnuYr0AMf4tt4VZbvUJMCRGsDCFLg8VdaTGM8xxnf7l_ahi12TvyWw_MO4AVcQsI_GE7Yxg",
];
const OWN: usize = 0;
const FRIEND: usize = 1;
const STRANGER: usize = 2;
const DEV: &str = "0123456789abcdef0123456789abcdef";

struct H {
    s: State,
    ops: Ops,
    now: Now,
    ticket: u64,
}

impl H {
    fn new() -> H {
        H {
            s: State::default(),
            ops: Ops::default(),
            now: Now {
                mono: Mono(10_000_000),
                wall: Wall(1_800_000_000_000),
            },
            ticket: 0,
        }
    }
    fn loaded() -> H {
        let mut h = H::new();
        h.ev(Event::Loaded(Box::new(book())));
        h
    }
    fn secs(&self) -> i64 {
        self.now.wall.0 / 1000
    }
    fn at(&mut self, s: i64) -> &mut H {
        self.now.mono = Mono(self.now.mono.0 + s as u64 * 1000);
        self.now.wall = Wall(self.now.wall.0 + s * 1000);
        self
    }
    fn run(&mut self, i: Input<'_, Event, TimerKey>) -> Vec<Effect> {
        let mut ctx = Ctx::new(AreaId::Friends, self.now, Seed([0; 32]), &mut self.ops);
        self.s.handle(&mut ctx, i);
        let (e, _, _) = ctx.into_parts();
        e.into_iter()
            .filter_map(|x| match x {
                Out::Own(x) => Some(x),
                Out::System(_) => None,
            })
            .collect()
    }
    fn ev(&mut self, e: Event) -> Vec<Effect> {
        self.run(Input::Own(e))
    }
    fn ui(&mut self, i: Intent) -> Vec<Effect> {
        self.ev(Event::Ui(i))
    }
    fn timer(&mut self, k: TimerKey) -> Vec<Effect> {
        self.run(Input::Timer(k))
    }
    /// A fresh note from key `k` of `kind` with `body`; returns its ticket and effects.
    fn note(&mut self, k: usize, kind: Kind, body: Body) -> (u64, Vec<Effect>) {
        self.note_with(k, kind, body, |_| {})
    }
    fn note_with(
        &mut self,
        k: usize,
        kind: Kind,
        mut body: Body,
        f: impl FnOnce(&mut NoteIn),
    ) -> (u64, Vec<Effect>) {
        self.ticket += 1;
        body.kind = kind;
        let mut n = NoteIn {
            sender: K[k].into(),
            device: None,
            kind,
            t: self.secs(),
            relay_age: 0,
            waited: false,
            seen: false,
            ticket: self.ticket,
            request_id: body.request.clone(),
            proof: Proof::None,
            group: GroupAnswer::NotYet,
            list_part: false,
        };
        f(&mut n);
        let t = self.ticket;
        (
            t,
            self.ev(Event::NoteToDoor {
                note: Box::new(n),
                body: Box::new(body),
            }),
        )
    }
    fn posts(e: &[Effect]) -> Vec<(OpId, Kind)> {
        e.iter()
            .filter_map(|x| match x {
                Effect::SendNote { post, kind, .. } => Some((*post, *kind)),
                _ => None,
            })
            .collect()
    }
    fn friends(&self) -> Vec<String> {
        self.s
            .snapshot()
            .unwrap()
            .0
            .friends
            .iter()
            .map(|f| f.key.clone())
            .collect()
    }
    fn incoming(&self) -> usize {
        self.s.snapshot().unwrap().1.len()
    }
}

fn card(k: usize, name: &str, server: Option<&str>) -> FriendCard {
    FriendCard {
        name: name.into(),
        inbox: "wnf-aaaaaaaaaaaaaaaaaaaaaaaaaa".into(),
        key: KeyText::parse(K[k]).unwrap(),
        server: server.map(str::to_string),
    }
}

fn request(k: usize, id: &str, name: &str) -> Body {
    Body {
        card: Some(card(k, name, Some(RELAY))),
        request: Some(id.into()),
        ..Body::default()
    }
}

fn book() -> Book {
    Book {
        own_key: K[OWN].into(),
        device_id: Some("ffffffffffffffffffffffffffffffff".into()),
        friends: vec![Friend {
            key: K[FRIEND].into(),
            name: "Lena".into(),
            ..Friend::default()
        }],
        waves: true,
        ..Book::default()
    }
}

fn lines(e: &[Effect]) -> Vec<String> {
    e.iter()
        .filter_map(|x| match x {
            Effect::Line { text, .. } => Some(text.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn notes_before_load_are_held_then_run_through_the_door() {
    let mut h = H::new();
    let (t, e) = h.note(STRANGER, Kind::Request, request(STRANGER, "r1", "Max"));
    assert_eq!(e, vec![Effect::NoteHeld(t)]);
    assert!(
        h.ui(Intent::Accept("r1".into())).is_empty(),
        "the Book refuses changes while not loaded"
    );
    let e = h.ev(Event::Loaded(Box::new(book())));
    assert!(
        e.iter()
            .any(|x| matches!(x, Effect::Card { id, .. } if id == "r1"))
    );
    assert_eq!(h.incoming(), 1);
    // D5: done only once the write is through.
    assert!(!e.contains(&Effect::NoteDone(t)));
    assert_eq!(h.ev(Event::Written), vec![Effect::NoteDone(t)]);
}

#[test]
fn stranger_flood_lists_three_and_writes_nothing_for_the_rest() {
    // FRD-025, FRD-012: 25 strangers' requests from one key; the dropped ones schedule no write.
    let mut h = H::loaded();
    let mut listed = 0;
    let mut saves = 0;
    for i in 0..25 {
        let (t, e) = h.note(
            STRANGER,
            Kind::Request,
            request(STRANGER, &format!("r{i}"), "Max"),
        );
        saves += e.iter().filter(|x| **x == Effect::SaveSettings).count();
        if e.contains(&Effect::NoteDropped(t)) {
            assert!(!e.contains(&Effect::SaveSettings));
        } else {
            listed += 1;
        }
    }
    assert_eq!((listed, saves, h.incoming()), (3, 3, 3));
    // Silenced: even a later note in the window is dropped.
    h.at(100);
    let (t, e) = h.note(STRANGER, Kind::Request, request(STRANGER, "late", "Max"));
    assert!(e.contains(&Effect::NoteDropped(t)));
}

#[test]
fn accept_makes_the_friend_only_when_posted() {
    let mut h = H::loaded();
    h.note(STRANGER, Kind::Request, request(STRANGER, "r1", "Max"));
    let e = h.ui(Intent::Accept("r1".into()));
    let [(post, Kind::Response)] = H::posts(&e)[..] else {
        panic!("{e:?}")
    };
    assert!(
        H::posts(&h.ui(Intent::Accept("r1".into()))).is_empty(),
        "T2 Answering ignores a second"
    );
    assert!(!h.friends().contains(&K[STRANGER].to_string()));
    let e = h.ev(Event::PostAnswer {
        post,
        answer: Posted::Later,
    });
    assert!(e.is_empty());
    let e = h.ev(Event::PostAnswer {
        post,
        answer: Posted::Posted,
    });
    assert!(h.friends().contains(&K[STRANGER].to_string()));
    assert!(e.contains(&Effect::CardDone("r1".into())));
    assert_eq!(lines(&e), vec!["You and Max are now friends"]);
    assert_eq!(h.incoming(), 0);
}

#[test]
fn failed_answer_keeps_the_request_and_late_answer_after_withdrawal_does_nothing() {
    let mut h = H::loaded();
    h.note(STRANGER, Kind::Request, request(STRANGER, "r1", "Max"));
    let (post, _) = H::posts(&h.ui(Intent::Decline("r1".into())))[0];
    let e = h.ev(Event::PostAnswer {
        post,
        answer: Posted::Failed,
    });
    assert_eq!(lines(&e), vec!["Couldn't answer friend request"]);
    assert_eq!(h.incoming(), 1);
    // T2: sender withdraws while answering; the later answer does nothing (R5).
    let (post, _) = H::posts(&h.ui(Intent::Accept("r1".into())))[0];
    let cancel = Body {
        request: Some("r1".into()),
        ..Body::default()
    };
    let (_, e) = h.note(STRANGER, Kind::CancelRequest, cancel);
    assert!(
        e.contains(&Effect::CardDone("r1".into())),
        "N2: a withdrawn request closes its card"
    );
    assert_eq!(lines(&e), vec!["Max cancelled the friend request"]);
    let e = h.ev(Event::PostAnswer {
        post,
        answer: Posted::Posted,
    });
    assert!(e.is_empty());
    assert!(!h.friends().contains(&K[STRANGER].to_string()));
}

#[test]
fn response_yes_needs_a_matching_own_entry_and_key() {
    let mut h = H::loaded();
    let now = h.secs();
    h.s.loaded.as_mut().unwrap().outgoing.push(OutRequest {
        id: "o1".into(),
        key: K[STRANGER].into(),
        sent: now - 3 * 86_400,
        by_invite: false,
        state: OutState::Sent,
    });
    let yes = |id: &str| Body {
        card: Some(card(STRANGER, "Max", Some(RELAY))),
        request: Some(id.into()),
        accepted: Some(true),
        ..Body::default()
    };
    // Unmatched id: dropped, nothing written.
    let (t, e) = h.note(STRANGER, Kind::Response, yes("other"));
    assert_eq!(e, vec![Effect::NoteDropped(t)]);
    // From another key: dropped.
    let (t, e) = h.note(3, Kind::Response, yes("o1"));
    assert!(e.contains(&Effect::NoteDropped(t)));
    // A late "yes" after 3 days counts (R7).
    let (_, e) = h.note(STRANGER, Kind::Response, yes("o1"));
    assert_eq!(lines(&e), vec!["You and Max are now friends"]);
    let (b, _) = h.s.snapshot().unwrap();
    assert_eq!(b.friends.last().unwrap().added_by.as_deref(), Some("o1"));
    assert!(b.outgoing.is_empty());
}

#[test]
fn withdraw_after_a_yes_removes_the_friend_without_friend_removed() {
    let mut h = H::loaded();
    let now = h.secs();
    h.s.loaded.as_mut().unwrap().outgoing.push(OutRequest {
        id: "o1".into(),
        key: K[STRANGER].into(),
        sent: now,
        by_invite: false,
        state: OutState::Sent,
    });
    let (post, k) = H::posts(&h.ui(Intent::Withdraw("o1".into())))[0];
    assert_eq!(k, Kind::CancelRequest);
    // The "yes" comes while the withdrawal is on its way (T1 Withdrawing).
    h.s.loaded.as_mut().unwrap().outgoing[0].state = OutState::Withdrawing;
    let body = Body {
        card: Some(card(STRANGER, "Max", Some(RELAY))),
        request: Some("o1".into()),
        accepted: Some(true),
        ..Body::default()
    };
    h.note(STRANGER, Kind::Response, body);
    assert!(h.friends().contains(&K[STRANGER].to_string()));
    let e = h.ev(Event::PostAnswer {
        post,
        answer: Posted::Posted,
    });
    assert!(!e.iter().any(|x| matches!(x, Effect::FriendRemoved { .. })));
    assert!(
        !h.friends().contains(&K[STRANGER].to_string()),
        "R6: undone on this side too"
    );
}

#[test]
fn request_from_a_friend_repairs_without_asking() {
    let mut h = H::loaded();
    let (_, e) = h.note(FRIEND, Kind::Request, request(FRIEND, "r9", "Lena"));
    let p = H::posts(&e);
    assert_eq!(p.len(), 1);
    assert!(e.iter().any(|x| matches!(
        x,
        Effect::SendNote {
            kind: Kind::Response,
            accepted: Some(true),
            ..
        }
    )));
    assert_eq!(h.incoming(), 0);
    assert!(!e.iter().any(|x| matches!(x, Effect::Card { .. })));
}

#[test]
fn same_name_as_a_friend_warns_and_untrusted_server_is_ignored() {
    let mut h = H::loaded();
    let (_, e) = h.note(STRANGER, Kind::Request, request(STRANGER, "r1", "lena"));
    assert!(
        e.iter()
            .any(|x| matches!(x, Effect::Card { warning: true, .. }))
    );
    let body = Body {
        card: Some(card(3, "Eve", Some("https://evil.example"))),
        request: Some("r2".into()),
        ..Body::default()
    };
    let (t, e) = h.note(3, Kind::Request, body);
    assert_eq!(
        e,
        vec![Effect::NoteDropped(t)],
        "FRD-006: an untrusted server leaves no card"
    );
}

#[test]
fn added_you_offer_and_add_back() {
    let mut h = H::loaded();
    h.ev(Event::NotchCanShow(true));
    let body = Body {
        card: Some(card(STRANGER, "Max", Some(RELAY))),
        ..Body::default()
    };
    let (t, e) = h.note(STRANGER, Kind::Added, body);
    assert!(
        e.iter()
            .any(|x| matches!(x, Effect::Card { text, .. } if text == "Max added you as a friend"))
    );
    assert!(!e.contains(&Effect::NoteDone(t)));
    assert_eq!(
        h.ev(Event::Written),
        vec![Effect::NoteDone(t)],
        "handled once holm3.json holds the offer"
    );
    assert_eq!(h.s.snapshot().unwrap().0.offers.len(), 1);
    let e = h.ui(Intent::AddBack(K[STRANGER].into()));
    assert!(H::posts(&e).is_empty(), "Add back sends no note");
    assert_eq!(lines(&e), vec!["Max is now a friend"]);
    assert!(h.friends().contains(&K[STRANGER].to_string()));
}

#[test]
fn block_drops_everything_and_unblock_makes_a_stranger() {
    let mut h = H::loaded();
    h.note(STRANGER, Kind::Request, request(STRANGER, "r1", "Max"));
    let e = h.ui(Intent::Block(K[STRANGER].into()));
    let [Effect::Question { id, ref title, .. }] = e[..] else {
        panic!("{e:?}")
    };
    assert_eq!(title, "Block Max?");
    assert!(
        h.ui(Intent::Block(K[OWN].into())).is_empty(),
        "the own key can't be blocked"
    );
    let e = h.ui(Intent::Answer {
        question: id,
        yes: true,
    });
    assert!(e.contains(&Effect::FriendBlocked(K[STRANGER].into())));
    assert!(e.contains(&Effect::CardDone("r1".into())));
    assert!(H::posts(&e).is_empty(), "nothing is sent");
    assert_eq!(h.incoming(), 0);
    assert_eq!(
        h.s.snapshot().unwrap().0.blocked,
        vec![(K[STRANGER].to_string(), "Max".to_string())]
    );
    let (t, e) = h.note(STRANGER, Kind::Request, request(STRANGER, "r2", "Max"));
    assert_eq!(
        e,
        vec![Effect::Log { code: "door" }, Effect::NoteDropped(t)]
    );
    h.ui(Intent::Unblock(K[STRANGER].into()));
    let (_, e) = h.note(STRANGER, Kind::Request, request(STRANGER, "r3", "Max"));
    assert!(e.iter().any(|x| matches!(x, Effect::Card { .. })));
}

#[test]
fn remove_asks_then_posts_removed_and_a_failure_shows_the_dialog() {
    let mut h = H::loaded();
    let e = h.ui(Intent::Remove(K[FRIEND].into()));
    let [Effect::Question { id, .. }] = e[..] else {
        panic!("{e:?}")
    };
    assert!(
        h.ui(Intent::Answer {
            question: id,
            yes: false
        })
        .is_empty()
    );
    assert!(
        h.friends().contains(&K[FRIEND].to_string()),
        "No keeps the friend"
    );
    let e = h.ui(Intent::Remove(K[FRIEND].into()));
    let [Effect::Question { id, .. }] = e[..] else {
        panic!()
    };
    let e = h.ui(Intent::Answer {
        question: id,
        yes: true,
    });
    assert!(e.contains(&Effect::FriendRemoved {
        key: K[FRIEND].into(),
        by_me: true,
        name: "Lena".into()
    }));
    let [(post, Kind::Removed)] = H::posts(&e)[..] else {
        panic!()
    };
    assert!(h.friends().is_empty());
    let e = h.ev(Event::PostAnswer {
        post,
        answer: Posted::Failed,
    });
    assert!(matches!(&e[..], [Effect::Question { title, .. }] if title == "Couldn't notify Lena."));
}

#[test]
fn removed_from_a_friend_and_ignored_from_a_stranger() {
    let mut h = H::loaded();
    let (t, e) = h.note(STRANGER, Kind::Removed, Body::default());
    assert!(e.contains(&Effect::NoteDropped(t)));
    let (_, e) = h.note(FRIEND, Kind::Removed, Body::default());
    assert!(e.contains(&Effect::FriendRemoved {
        key: K[FRIEND].into(),
        by_me: false,
        name: "Lena".into()
    }));
    assert_eq!(lines(&e), vec!["Lena removed you"]);
}

#[test]
fn ping_answers_and_presence_runs_out_after_two_minutes() {
    // FRD-013, T4: online on a sign of life, `here` at most every 10 s, offline 2 min later; strangers nothing.
    let mut h = H::loaded();
    let (t, e) = h.note(FRIEND, Kind::Ping, Body::default());
    assert!(e.contains(&Effect::FriendOnline(K[FRIEND].into())));
    assert!(e.contains(&Effect::NoteDone(t)));
    assert_eq!(H::posts(&e).len(), 1);
    h.at(5);
    assert!(H::posts(&h.note(FRIEND, Kind::Ping, Body::default()).1).is_empty());
    let (t, e) = h.note(STRANGER, Kind::Ping, Body::default());
    assert_eq!(
        e,
        vec![Effect::Log { code: "door" }, Effect::NoteDropped(t)]
    );
    h.at(100);
    assert!(h.timer(TimerKey::PresenceEnd).is_empty());
    h.at(20);
    assert_eq!(
        h.timer(TimerKey::PresenceEnd),
        vec![Effect::FriendOffline(K[FRIEND].into())]
    );
    // A `waited` ping is no sign of life; an old one is not answered.
    let (_, e) = h.note_with(FRIEND, Kind::Ping, Body::default(), |n| {
        n.t -= 60;
        n.relay_age = 60;
    });
    assert!(H::posts(&e).is_empty() && !e.iter().any(|x| matches!(x, Effect::FriendOnline(_))));
}

#[test]
fn failed_send_marks_offline_at_once() {
    let mut h = H::loaded();
    h.ev(Event::ChatHeard(K[FRIEND].into()));
    assert_eq!(
        h.ev(Event::SendFailed(K[FRIEND].into())),
        vec![Effect::FriendOffline(K[FRIEND].into())]
    );
}

#[test]
fn waves_in_and_out() {
    // FRD-017: a second wave within 30 s waits; a failed wave gives the count back.
    let mut h = H::loaded();
    let e = h.ui(Intent::Wave(K[FRIEND].into()));
    let [(post, Kind::Wave)] = H::posts(&e)[..] else {
        panic!()
    };
    h.at(10);
    let e = h.ui(Intent::Wave(K[FRIEND].into()));
    assert_eq!(lines(&e), vec!["You just waved at Lena / again in 20 s"]);
    let e = h.ev(Event::PostAnswer {
        post,
        answer: Posted::Failed,
    });
    assert_eq!(lines(&e), vec!["Couldn't deliver the wave to Lena"]);
    assert_eq!(H::posts(&h.ui(Intent::Wave(K[FRIEND].into()))).len(), 1);
    // W2: shown as a line while the notch can't show a card; a second within 30 s is ignored.
    let (_, e) = h.note(FRIEND, Kind::Wave, Body::default());
    assert_eq!(lines(&e), vec!["Lena waves at you"]);
    let (_, e) = h.note(FRIEND, Kind::Wave, Body::default());
    assert!(lines(&e).is_empty());
    h.ev(Event::WavesSwitch(false));
    h.at(60);
    assert!(lines(&h.note(FRIEND, Kind::Wave, Body::default()).1).is_empty());
}

#[test]
fn own_devices_answer_and_expire() {
    // FRD-019, T5.
    let mut h = H::loaded();
    let hello = Body {
        name: "Laptop".into(),
        question: true,
        ..Body::default()
    };
    let (t, e) = h.note_with(OWN, Kind::Device, hello.clone(), |n| {
        n.device = Some(DEV.into())
    });
    assert!(e.contains(&Effect::NoteDone(t)));
    assert!(
        e.iter()
            .any(|x| matches!(x, Effect::SendNote { kind: Kind::Device, to, .. } if to == K[OWN]))
    );
    h.at(5);
    let (_, e) = h.note_with(OWN, Kind::Device, hello, |n| n.device = Some(DEV.into()));
    assert!(H::posts(&e).is_empty(), "answer at most every 10 s");
    // A note with this computer's own device id is dropped (D3).
    let (t, e) = h.note_with(OWN, Kind::Device, Body::default(), |n| {
        n.device = Some("f".repeat(32))
    });
    assert!(e.contains(&Effect::NoteDropped(t)));
    h.at(1800);
    assert_eq!(
        h.timer(TimerKey::DeviceEnd),
        vec![Effect::DeviceGone(DEV.into())]
    );
}

#[test]
fn other_kinds_go_to_their_area() {
    let mut h = H::loaded();
    let (t, e) = h.note(FRIEND, Kind::Chat, Body::default());
    assert_eq!(
        e,
        vec![Effect::NoteForArea {
            area: Area::Chat,
            ticket: t
        }]
    );
    let (t, e) = h.note(FRIEND, Kind::Files, Body::default());
    assert_eq!(
        e,
        vec![Effect::NoteForArea {
            area: Area::Beam,
            ticket: t
        }]
    );
    h.at(16); // two offers need 15 s between them (G3)
    let (t, e) = h.note(FRIEND, Kind::VideoCall, Body::default());
    assert_eq!(
        e,
        vec![Effect::NoteForArea {
            area: Area::Calls,
            ticket: t
        }]
    );
}

#[test]
fn profile_replaces_and_empty_name_keeps() {
    // F4.
    let mut h = H::loaded();
    let body = Body {
        profile: Some(Profile {
            name: Some(String::new()),
            status: Some("Away".into()),
            colour: None,
            picture: None,
        }),
        ..Body::default()
    };
    let (t, e) = h.note(FRIEND, Kind::Profile, body);
    assert!(e.contains(&Effect::SaveSettings));
    let f = &h.s.snapshot().unwrap().0.friends[0];
    assert_eq!(
        (f.name.as_str(), f.status.as_deref()),
        ("Lena", Some("Away"))
    );
    assert_eq!(h.ev(Event::Written), vec![Effect::NoteDone(t)]);
}

#[test]
fn lists_expire_after_two_and_eleven_days() {
    // R8, T1, T2.
    let mut h = H::loaded();
    h.note(STRANGER, Kind::Request, request(STRANGER, "r1", "Max"));
    let now = h.secs();
    h.s.loaded.as_mut().unwrap().outgoing.push(OutRequest {
        id: "o1".into(),
        key: K[3].into(),
        sent: now,
        by_invite: false,
        state: OutState::Sent,
    });
    h.at(2 * 86_400 + 1);
    let e = h.timer(TimerKey::ExpireLists);
    assert!(e.contains(&Effect::CardDone("r1".into())));
    assert_eq!(h.incoming(), 0);
    assert_eq!(h.s.snapshot().unwrap().0.outgoing.len(), 1);
    h.at(9 * 86_400);
    h.timer(TimerKey::ExpireLists);
    assert!(h.s.snapshot().unwrap().0.outgoing.is_empty());
}

// ---- C5, C10, R1: codes typed into Add a friend (FRD-004, FRD-005)

fn long_code(k: usize, name: &str) -> String {
    let key = KeyText::parse(K[k]).unwrap();
    holm_wire::code::write(name, "", "wnf-w5ldl65a5wszbikvrhuwqfsoly", &key, RELAY)
}

fn typed_lines(e: &[Effect]) -> Vec<(String, bool)> {
    e.iter()
        .filter_map(|x| match x {
            Effect::Typed { text, taken } => Some((text.clone(), *taken)),
            _ => None,
        })
        .collect()
}

#[test]
fn typed_codes_end_at_once_for_own_friend_and_no_code() {
    let mut h = H::loaded();
    let e = h.ui(Intent::AddCode("not a code at all".into()));
    assert_eq!(
        typed_lines(&e)[0].0,
        "That isn't a Holm code. Codes look like HOLM-7KQ2-9XF4-M3NP-8VWZ."
    );
    let e = h.ui(Intent::AddCode(long_code(OWN, "Me")));
    assert_eq!(typed_lines(&e)[0].0, "That's your own friend code.");
    let e = h.ui(Intent::AddCode(long_code(FRIEND, "Lena")));
    assert_eq!(typed_lines(&e)[0].0, "Lena is already your friend.");
    assert!(H::posts(&e).is_empty());
}

#[test]
fn long_code_sends_a_request_and_waits_25_s() {
    let mut h = H::loaded();
    let e = h.ui(Intent::AddCode(format!(
        "here {} ",
        long_code(STRANGER, "Max")
    )));
    let p = H::posts(&e);
    assert_eq!(p.len(), 1);
    assert_eq!(p[0].1, Kind::Request);
    assert!(e.contains(&Effect::SaveSettings));
    let out = h.s.snapshot().unwrap().0.outgoing.clone();
    assert_eq!(
        (out.len(), out[0].state, out[0].key.as_str()),
        (1, OutState::Posting, K[STRANGER])
    );
    // A second add while one runs does nothing.
    assert!(h.ui(Intent::AddCode(long_code(STRANGER, "Max"))).is_empty());
    h.ev(Event::PostAnswer {
        post: p[0].0,
        answer: Posted::Posted,
    });
    assert_eq!(h.s.snapshot().unwrap().0.outgoing[0].state, OutState::Sent);
    let e = h.at(25).timer(TimerKey::RequestTimeout);
    assert_eq!(
        typed_lines(&e),
        vec![(
            "Request sent to Max. You'll be friends once they accept it in their notch.".into(),
            true
        )]
    );
    // Asked again: the same id is sent again.
    let id = out[0].id.clone();
    let e = h.ui(Intent::AddCode(long_code(STRANGER, "Max")));
    assert!(
        e.iter()
            .any(|x| matches!(x, Effect::SendNote { request: Some(r), .. } if *r == id))
    );
    assert_eq!(h.s.snapshot().unwrap().0.outgoing.len(), 1);
}

#[test]
fn long_code_yes_within_25_s_and_failed_post() {
    let mut h = H::loaded();
    let e = h.ui(Intent::AddCode(long_code(STRANGER, "Max")));
    let post = H::posts(&e)[0].0;
    let id = h.s.snapshot().unwrap().0.outgoing[0].id.clone();
    h.ev(Event::PostAnswer {
        post,
        answer: Posted::Posted,
    });
    let (_, e) = h.at(5).note(
        STRANGER,
        Kind::Response,
        Body {
            card: Some(card(STRANGER, "Max", Some(RELAY))),
            request: Some(id),
            accepted: Some(true),
            ..Body::default()
        },
    );
    assert_eq!(
        typed_lines(&e),
        vec![("You and Max are now friends.".into(), true)]
    );
    assert!(lines(&e).is_empty());
    assert!(h.friends().contains(&K[STRANGER].to_string()));
    // A failed post removes the entry this try made.
    let mut h = H::loaded();
    let e = h.ui(Intent::AddCode(long_code(STRANGER, "Max")));
    let post = H::posts(&e)[0].0;
    let e = h.ev(Event::PostAnswer {
        post,
        answer: Posted::Failed,
    });
    assert!(!typed_lines(&e)[0].1);
    assert!(h.s.snapshot().unwrap().0.outgoing.is_empty());
}

#[test]
fn blocked_long_code_asks_before_sending() {
    let mut h = H::loaded();
    let e = h.ui(Intent::Block(K[STRANGER].into()));
    let [Effect::Question { id, .. }] = e[..] else {
        panic!("{e:?}")
    };
    h.ui(Intent::Answer {
        question: id,
        yes: true,
    });
    // B4: a question, nothing sent.
    let e = h.ui(Intent::AddCode(long_code(STRANGER, "Max")));
    let [Effect::Question { id, ref title, .. }] = e[..] else {
        panic!("{e:?}")
    };
    assert_eq!(title, "Max is blocked. Unblock and send a request?");
    // *Cancel*: still blocked, nothing sent.
    assert!(
        H::posts(&h.ui(Intent::Answer {
            question: id,
            yes: false
        }))
        .is_empty()
    );
    assert_eq!(h.s.snapshot().unwrap().0.blocked.len(), 1);
    let e = h.ui(Intent::AddCode(long_code(STRANGER, "Max")));
    let [Effect::Question { id, .. }] = e[..] else {
        panic!("{e:?}")
    };
    let e = h.ui(Intent::Answer {
        question: id,
        yes: true,
    });
    assert!(h.s.snapshot().unwrap().0.blocked.is_empty());
    assert_eq!(H::posts(&e).len(), 1);
}

#[test]
fn copies_wanted_after_sign_in_or_an_own_computer_v5() {
    let mut h = H::loaded();
    assert!(!h.s.copies_wanted(false));
    assert!(h.s.copies_wanted(true));
    h.note_with(OWN, Kind::Device, Body::default(), |n| {
        n.device = Some(DEV.into())
    });
    assert!(h.s.copies_wanted(false));
}

//! Tests of `chat.md` for the parts built in `holm-social`, `holm-wire::chat` and `holm-data::chats`. Fake clock.

use holm_data::chats::{self, Message, State};
use holm_social::chat::book::{Book, Placed, unread_text};
use holm_social::chat::groups::{self, FriendCard, Outcome, Sender};
use holm_social::chat::inbox::{may_edit, shown_time, sign_of_life};
use holm_social::chat::outbox::{
    Answer, Done, EState, Kind, OWN, Outbox, Own, group_state, new_id,
};
use holm_social::chat::pace::{Class, Pace, Wait};
use holm_social::chat::reactions;
use holm_social::pacing::{Arrival, Class as GateClass, From, Gate, Proof, Verdict};
use holm_wire::chat::{clean, gif_link, parts, split, typed_gif};
use holm_wire::group::{GroupList, Member as WMember};
use holm_wire::note::Kind as NoteKind;

const NOW: i64 = 1_800_000_000;

fn msg(id: &str, mine: bool, sent: i64) -> Message {
    Message {
        id: id.into(),
        mine,
        text: "hi".into(),
        sent,
        state: if mine { State::Sent } else { State::Received },
        my_reaction: None,
        their_reaction: None,
        gif: None,
        sender_key: None,
        sender_name: None,
        group_reactions: None,
        edited: false,
    }
}

// ---------------------------------------------------------------- CHT-001 to CHT-003: cleaning and splitting

#[test]
fn cht_001_spaces_send_nothing() {
    assert_eq!(clean("   \n\t "), None);
    assert_eq!(parts("   "), 0);
    assert_eq!(split(&clean("hello").unwrap()), ["hello"]);
}

#[test]
fn cht_002_cleaning() {
    assert_eq!(clean("a\u{202E}b").as_deref(), Some("ab"));
    let family = "👨‍👩‍👧‍👦\n👨‍👩‍👧‍👦";
    assert_eq!(clean(family).as_deref(), Some(family));
    let many = "x\n".repeat(41) + "x";
    let p = split(&clean(&many).unwrap());
    assert_eq!(p.len(), 2);
    assert!(p.iter().all(|s| s.matches('\n').count() <= 40));
}

#[test]
fn cht_003_splitting() {
    let letters = "a".repeat(3200);
    let p = split(&letters);
    assert_eq!(
        p.iter().map(String::len).collect::<Vec<_>>(),
        [1500, 1500, 200]
    );

    let family = "👨‍👩‍👧‍👦".repeat(200);
    let p = split(&family);
    assert!(p.len() >= 4);
    assert!(
        p.iter()
            .all(|s| s.len() <= 1500 && s.len() % "👨‍👩‍👧‍👦".len() == 0)
    );
    assert_eq!(p.concat(), family);

    let accents = format!("a{}", "\u{301}".repeat(2000));
    let p = split(&accents);
    assert!(p.iter().all(|s| s.len() <= 1500));
    assert_eq!(
        p[0].encode_utf16().count(),
        500,
        "cut after at most 500 units"
    );
    assert_eq!(p.concat(), accents);

    // The cut goes after the last blank when it ends past half of the piece.
    let words = "word ".repeat(400);
    let p = split(words.trim());
    assert!(
        p.iter()
            .all(|s| !s.starts_with(' ') && !s.ends_with(' ') && s.len() <= 1500)
    );
    assert!(p[0].ends_with("word"));
    assert_eq!(p.join(" "), words.trim());
    assert_eq!(parts(&words), p.len());
}

// ---------------------------------------------------------------- CHT-020: GIF links

#[test]
fn cht_020_gif_links() {
    assert_eq!(
        typed_gif("https://giphy.com/gifs/funny-cat-abc123XYZ").as_deref(),
        Some("https://media.giphy.com/media/abc123XYZ/giphy.gif")
    );
    assert_eq!(typed_gif("https://giphy.com/gifs/a-b"), None);
    let good = "https://media.giphy.com/media/abc/giphy.gif";
    assert_eq!(gif_link(good).as_deref(), Some(good));
    assert!(gif_link("https://MEDIA.tenor.com/x.gif").is_some());
    // The four bad received links: another server, http, a port, a user name; and an address made of numbers.
    for bad in [
        "https://example.com/x.gif",
        "http://media.giphy.com/x.gif",
        "https://media.giphy.com:8443/x.gif",
        "https://u@media.giphy.com/x.gif",
        "https://1.2.3.4/x.gif",
        "https://media.giphy.com/a b.gif",
    ] {
        assert_eq!(gif_link(bad), None, "{bad}");
    }
    assert_eq!(
        gif_link(&format!("https://media.giphy.com/{}", "a".repeat(600))),
        None
    );
}

// ---------------------------------------------------------------- CHT-009, CHT-041: chats.json

#[test]
fn cht_009_reading_the_file() {
    let r =
        chats::read(br#"{"Chats":null,"Unread":null,"Groups":null,"LeftGroups":null}"#).unwrap();
    assert_eq!(r.chats, chats::Chats::default());

    let text = br#"{"Chats":{"k":[
        {"Id":"a","Mine":true,"Text":"x","Sent":1,"State":1},
        {"Id":"b","Mine":false,"Text":"y","Sent":2,"State":"received"},
        {"Id":"c","Mine":true,"Text":"z","Sent":3,"State":7},
        {"Id":"d","Mine":true,"Text":"z","Sent":"4","State":"Sent"},
        {"Id":"e","Text":"w"},
        null]},
        "Unread":{"k":2},"Groups":[],"LeftGroups":["g"],"Extra":1}"#;
    let r = chats::read(text).unwrap();
    let list = &r.chats.chats[0].1;
    assert_eq!(
        list.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(),
        ["a", "b", "e"]
    );
    assert_eq!(list[0].state, State::Sent);
    assert_eq!(list[1].state, State::Received);
    assert_eq!(list[2].state, State::Sending, "a missing state is Sending");
    assert_eq!(r.not_understood, 2);

    // A wrong type outside a single message refuses the whole file; so do damaged files.
    assert!(chats::read(br#"{"Groups":5}"#).is_err());
    assert!(chats::read(br#"{"Unread":{"k":"x"}}"#).is_err());
    assert!(chats::read(b"").is_err());
    assert!(chats::read(b"null").is_err());
    assert!(chats::read(b"{\"Chats\":{}").is_err());
}

#[test]
fn cht_041_written_file_reads_back_with_four_names() {
    let mut c = chats::Chats::default();
    let mut m = msg("a", true, 5);
    m.state = State::Failed;
    m.group_reactions = Some(vec![("k1".into(), "🔥".into())]);
    m.my_reaction = Some("🔥".into());
    c.chats
        .push(("group:g".into(), vec![m, msg("b", false, 6)]));
    c.unread.push(("group:g".into(), 1));
    c.groups.push(chats::Group {
        id: "g".into(),
        name: "Trip".into(),
        color: None,
        version: 1,
        members: vec![chats::Member {
            key: "k1".into(),
            name: "Ann".into(),
            topic: "t".into(),
            server: None,
        }],
        gone: vec![],
        created: 7,
    });
    c.left = (0..600).map(|i| i.to_string()).collect();
    let out = chats::render(&c);
    assert!(out.contains(r#""State":"Failed""#));
    assert!(out.contains(r#""Gif":null"#), "nulls are written");
    assert!(!out.contains("Sending"));
    let back = chats::read(out.as_bytes()).unwrap();
    assert_eq!(back.chats.chats, c.chats);
    assert_eq!(back.chats.groups, c.groups);
    assert_eq!(back.chats.left.len(), 500);
    assert_eq!(back.chats.left[0], "100");
    assert_eq!(back.not_understood, 0);
}

// ---------------------------------------------------------------- CHT-004, CHT-008, CHT-029: the Book

#[test]
fn cht_004_same_note_twice_and_clock() {
    let mut b = Book::default();
    let no = |_: &str| false;
    assert_eq!(
        b.place("k", msg("A", false, 10), false, &no),
        Placed::Added { dropped: None }
    );
    assert_eq!(
        b.place("k", msg("A", false, 10), false, &no),
        Placed::Repeat
    );
    // Ids are compared letter for letter (X23).
    assert!(matches!(
        b.place("k", msg("a", false, 10), false, &no),
        Placed::Added { .. }
    ));
    assert_eq!(b.unread("k"), 2);
    // A day slow and 50 s ahead.
    assert_eq!(shown_time(NOW - 86_400, NOW, false), NOW - 600);
    assert_eq!(shown_time(NOW + 50, NOW, false), NOW);
    assert_eq!(shown_time(NOW + 50, NOW, true), NOW);
    assert_eq!(shown_time(NOW - 86_400, NOW, true), NOW - 86_400);
    assert!(sign_of_life(NoteKind::Chat, 30, true));
    assert!(sign_of_life(NoteKind::Chat, -5, true));
    assert!(!sign_of_life(NoteKind::Chat, 31, true));
    assert!(!sign_of_life(NoteKind::Ping, 0, true));
}

#[test]
fn cht_008_limit_and_order() {
    let mut b = Book::default();
    let busy = |id: &str| id == "0";
    b.place("k", msg("0", true, 0), true, &busy);
    for i in 1..300 {
        b.place("k", msg(&i.to_string(), false, i), true, &busy);
    }
    assert_eq!(b.conversation("k").unwrap().len(), 300);
    // The oldest is held, so the next oldest goes.
    let p = b.place("k", msg("new", false, 1000), true, &busy);
    assert_eq!(
        p,
        Placed::Added {
            dropped: Some("1".into())
        }
    );
    assert_eq!(b.conversation("k").unwrap().len(), 300);
    assert_eq!(b.unread("k"), 0, "open, in front, not locked");

    // 40 of one second keep the order of arrival, also against an earlier one placed later.
    let mut b = Book::default();
    for i in 0..40 {
        b.place("k", msg(&format!("s{i}"), false, 50), false, &|_| false);
    }
    b.place("k", msg("early", false, 49), false, &|_| false);
    let ids: Vec<_> = b
        .conversation("k")
        .unwrap()
        .iter()
        .map(|m| m.id.clone())
        .collect();
    assert_eq!(ids[0], "early");
    assert_eq!(
        ids[1..],
        (0..40).map(|i| format!("s{i}")).collect::<Vec<_>>()
    );
    assert_eq!(b.unread("k"), 41);
    assert_eq!(unread_text(b.unread("k")).as_deref(), Some("41"));
    assert_eq!(unread_text(120).as_deref(), Some("99+"));
    assert_eq!(unread_text(0), None);
}

#[test]
fn cht_010_edit_claimed_by_another_member() {
    assert!(may_edit(false, Some("ann"), "ann", false));
    assert!(!may_edit(false, Some("ann"), "ben", false));
    assert!(!may_edit(true, None, "ann", false));
    assert!(may_edit(true, None, "me", true));
}

// ---------------------------------------------------------------- CHT-007: the sender gate

#[test]
fn cht_007_thirteen_notes_in_one_second() {
    let mut g = Gate::default();
    let arr = |t: u64, catch_up: bool| Arrival {
        from: From::Friend,
        class: GateClass::Msg,
        proof: Proof::None,
        catch_up,
        ticket: t,
    };
    let v: Vec<_> = (0..13).map(|t| g.pass("ann", arr(t, false), NOW)).collect();
    assert_eq!(v.iter().filter(|x| **x == Verdict::Pass).count(), 10);
    assert_eq!(v[10..], [Verdict::Wait; 3]);
    assert_eq!(g.release_at("ann", NOW), Some(NOW + 3));
    assert_eq!(g.release("ann", NOW + 3), [10]);
    assert_eq!(g.release("ann", NOW + 9), [11, 12]);
    // Catching up takes no token (CHT-005): 30 after a start all pass.
    let mut g = Gate::default();
    assert!((0..30).all(|t| g.pass("ann", arr(t, true), NOW) == Verdict::Pass));
    // A reaction waits in its own class and does not hold messages back.
    assert_eq!(
        holm_social::inbox::chat_class(NoteKind::React),
        GateClass::Small
    );
    assert_eq!(
        holm_social::inbox::chat_class(NoteKind::GroupInvite),
        GateClass::Free
    );
}

// ---------------------------------------------------------------- CHT-037: recipient pace

#[test]
fn cht_037_offline_friend_gets_ten() {
    let mut p = Pace::default();
    let mut sent = 0;
    let mut t = NOW;
    for _ in 0..15 {
        loop {
            match p.check("ann", Class::Msg, t) {
                Ok(()) => {
                    p.posted("ann", Class::Msg, t);
                    sent += 1;
                    break;
                }
                Err(Wait::Token(at)) => t = at,
                Err(Wait::Cap) => break,
            }
        }
    }
    assert_eq!(sent, 10);
    assert!(p.capped("ann", t));
    assert_eq!(p.check("ann", Class::Msg, t + 3600), Err(Wait::Cap));
    // Heard: the waiting ones go one by one at the refill time.
    p.heard("ann", t + 3600);
    assert_eq!(
        p.check("ann", Class::Msg, t + 3600),
        Err(Wait::Token(t + 3605))
    );
    assert_eq!(p.check("ann", Class::Msg, t + 3605), Ok(()));
    // Other classes were not held.
    assert_eq!(p.check("ann", Class::Small, t), Ok(()));
}

#[test]
fn cht_037_restart_keeps_the_cap() {
    let mut p = Pace::default();
    for i in 0..10 {
        p.posted("ann", Class::Msg, NOW + i * 5);
    }
    let stored = p.stored("ann", Class::Msg, NOW + 100);
    assert_eq!(stored.unheard, 10);
    let mut q = Pace::default();
    q.restore("ann", Class::Msg, &stored, NOW + 200);
    assert_eq!(q.check("ann", Class::Msg, NOW + 200), Err(Wait::Cap));
    // After 7 days the relay holds nothing: unheard counts 0.
    assert_eq!(q.check("ann", Class::Msg, NOW + 45 + 604_801), Ok(()));
    // An online friend who answers: after a burst of 10 and `heard`, 10 more may go a minute later.
    let mut r = Pace::default();
    for _ in 0..10 {
        r.posted("ben", Class::Msg, NOW);
    }
    r.heard("ben", NOW + 12);
    let mut n = 0;
    while r.check("ben", Class::Msg, NOW + 60) == Ok(()) {
        r.posted("ben", Class::Msg, NOW + 60);
        n += 1;
    }
    assert_eq!(n, 10, "none of 10 new messages waits");
}

#[test]
fn own_copy_counts_after_heard() {
    let mut p = Pace::default();
    p.heard("ann", NOW);
    p.copy_seen("ann", Class::Msg, NOW - 5, NOW + 1);
    assert_eq!(p.unheard("ann", Class::Msg, NOW + 1), 0);
    p.copy_seen("ann", Class::Msg, NOW + 1, NOW + 2);
    assert_eq!(p.unheard("ann", Class::Msg, NOW + 2), 1);
}

// ---------------------------------------------------------------- CHT-001, CHT-006, CHT-010, CHT-040: the Outbox

fn due(o: &Outbox, p: &mut Pace, now: i64) -> Vec<u64> {
    o.due(p, now, &|_| true, &|_, _| false).0
}

#[test]
fn cht_001_hello_is_sent() {
    let (mut o, mut p) = (Outbox::default(), Pace::default());
    let id = o.add(Kind::Message, "ann", "ann", "m1", NOW);
    assert_eq!(due(&o, &mut p, NOW), [id]);
    o.start(id, 1, &mut p, NOW);
    assert_eq!(o.get(id).unwrap().state, EState::Posting);
    assert!(matches!(
        o.answer(1, Answer::Posted, &mut p, NOW + 1),
        Done::Delivered(_)
    ));
    assert_eq!(o.get(id).unwrap().state, EState::Gone);
}

#[test]
fn cht_006_failure_click_and_late_posted() {
    let (mut o, mut p) = (Outbox::default(), Pace::default());
    let id = o.add(Kind::Message, "ann", "ann", "m1", NOW);
    o.start(id, 1, &mut p, NOW);
    assert!(matches!(
        o.answer(1, Answer::Failed, &mut p, NOW + 30),
        Done::MessageFailed(_)
    ));
    // Never again by itself.
    assert!(due(&o, &mut p, NOW + 3600).is_empty());
    // A `Posted` after the 30 s timer: `Sent`.
    assert!(matches!(
        o.answer(1, Answer::Posted, &mut p, NOW + 40),
        Done::Delivered(_)
    ));

    let id = o.add(Kind::Message, "ann", "ann", "m2", NOW);
    o.start(id, 2, &mut p, NOW + 50);
    o.answer(2, Answer::Failed, &mut p, NOW + 80);
    assert_eq!(o.retry("m2", NOW + 90), 1);
    assert_eq!(due(&o, &mut p, NOW + 90), [id]);

    // Killed while posting: `Failed` after the restart.
    o.start(id, 3, &mut p, NOW + 90);
    o.restart(NOW + 100);
    assert_eq!(o.get(id).unwrap().state, EState::Failed);
}

#[test]
fn cht_010_edit_two_tries() {
    let (mut o, mut p) = (Outbox::default(), Pace::default());
    let id = o.add(Kind::Edit, "ann", "ann", "m1", NOW);
    o.start(id, 1, &mut p, NOW);
    assert!(matches!(
        o.answer(1, Answer::Failed, &mut p, NOW),
        Done::Again(_)
    ));
    assert_eq!(due(&o, &mut p, NOW + 1), [id]);
    o.start(id, 2, &mut p, NOW + 1);
    assert!(matches!(
        o.answer(2, Answer::Failed, &mut p, NOW + 2),
        Done::GaveUp(_)
    ));
    // A newer edit replaces the failed one.
    let id2 = o.add(Kind::Edit, "ann", "ann", "m1", NOW + 3);
    assert!(o.get(id).is_none());
    assert_eq!(due(&o, &mut p, NOW + 3), [id2]);
}

#[test]
fn later_gives_the_token_back_and_waits() {
    let (mut o, mut p) = (Outbox::default(), Pace::default());
    let id = o.add(Kind::Message, "ann", "ann", "m1", NOW);
    o.start(id, 1, &mut p, NOW);
    assert_eq!(p.unheard("ann", Class::Msg, NOW), 1);
    o.answer(1, Answer::Later(NOW + 60), &mut p, NOW + 1);
    assert_eq!(p.unheard("ann", Class::Msg, NOW + 1), 0);
    assert!(due(&o, &mut p, NOW + 30).is_empty());
    assert_eq!(
        o.due(&mut p, NOW + 30, &|_| true, &|_, _| false).1,
        Some(NOW + 60)
    );
    assert_eq!(due(&o, &mut p, NOW + 60), [id]);
}

#[test]
fn order_one_post_per_receiver_and_edit_behind_message() {
    let (mut o, mut p) = (Outbox::default(), Pace::default());
    let a = o.add(Kind::Message, "ann", "ann", "m1", NOW);
    let b = o.add(Kind::Message, "ann", "ann", "m2", NOW);
    let r = o.add(Kind::Reaction, "ann", "ann", "m2", NOW);
    let c = o.add(Kind::Message, "ben", "ben", "m3", NOW);
    assert_eq!(due(&o, &mut p, NOW), [a, c]);
    o.start(a, 1, &mut p, NOW);
    o.start(c, 2, &mut p, NOW);
    assert!(due(&o, &mut p, NOW).is_empty());
    o.answer(1, Answer::Posted, &mut p, NOW);
    assert_eq!(due(&o, &mut p, NOW), [b]);
    o.start(b, 3, &mut p, NOW);
    o.answer(3, Answer::Posted, &mut p, NOW);
    assert_eq!(due(&o, &mut p, NOW), [r]);
}

#[test]
fn cut_off_and_own_copies() {
    let (mut o, mut p) = (Outbox::default(), Pace::default());
    let m = o.add(Kind::Message, "ann", "ann", "m1", NOW);
    let e = o.add(Kind::GroupList, "ben", "group:g", "g", NOW);
    o.start(m, 1, &mut p, NOW);
    o.start(e, 2, &mut p, NOW);
    o.cut_off = true;
    assert!(due(&o, &mut p, NOW).is_empty());
    assert!(matches!(
        o.answer(1, Answer::Posted, &mut p, NOW),
        Done::MessageFailed(_)
    ));
    assert!(matches!(
        o.answer(2, Answer::Posted, &mut p, NOW),
        Done::Again(_)
    ));
    assert_eq!(o.get(e).unwrap().state, EState::Waiting);
    o.cut_off = false;

    // An own copy goes only once its message is taken and has no age before that (O7).
    let c = o.add(Kind::OwnCopy, OWN, "ann", "m9", NOW);
    assert!(
        o.due(&mut p, NOW, &|_| false, &|_, _| false)
            .0
            .iter()
            .all(|x| *x != c)
    );
    o.expire(NOW + 30 * 86_400);
    assert_eq!(o.get(c).unwrap().state, EState::Waiting);
    o.taken("m9", NOW + 30 * 86_400);
    o.expire(NOW + 38 * 86_400);
    assert_eq!(o.get(c).unwrap().state, EState::Gone);

    // A list that fails retries by itself after a minute.
    let l = o.add(Kind::GroupList, "cat", "group:g", "g", NOW);
    o.start(l, 5, &mut p, NOW);
    o.answer(5, Answer::Failed, &mut p, NOW);
    assert_eq!(o.get(l).unwrap().state, EState::Retrying);
    o.wake(NOW + 60, None);
    assert_eq!(o.get(l).unwrap().state, EState::Waiting);
}

#[test]
fn cht_015_group_message_state() {
    use EState::*;
    assert_eq!(group_state(&[Gone, Waiting], true), Own::Held);
    assert_eq!(group_state(&[Gone, Posting], true), Own::Posting);
    assert_eq!(group_state(&[Gone, Failed], true), Own::Partly);
    assert_eq!(group_state(&[Failed, Failed], false), Own::Failed);
    assert_eq!(group_state(&[Gone, Gone], true), Own::Sent);
    assert_eq!(group_state(&[], false), Own::Failed);
    assert_eq!(
        holm_social::chat::outbox::file_state(Own::Held),
        State::Failed
    );
    assert_eq!(
        holm_social::chat::outbox::file_state(Own::Partly),
        State::Sent
    );

    // Cancel: held items become failed; a click sends to exactly those members.
    let (mut o, mut p) = (Outbox::default(), Pace::default());
    let a = o.add(Kind::GroupMessage, "ann", "group:g", "m", NOW);
    let b = o.add(Kind::GroupMessage, "ben", "group:g", "m", NOW);
    o.start(a, 1, &mut p, NOW);
    o.answer(1, Answer::Posted, &mut p, NOW);
    assert_eq!(o.cancel("m"), 1);
    assert_eq!(o.get(b).unwrap().state, Failed);
    o.retry("m", NOW);
    assert_eq!(due(&o, &mut p, NOW), [b]);
    // A member whose first list is not accepted gets no group message before it (O8).
    assert!(
        o.due(&mut p, NOW, &|_| true, &|to, _| to == "ben")
            .0
            .is_empty()
    );
    assert_eq!(new_id([0xab; 16]), "ab".repeat(16));
}

// ---------------------------------------------------------------- CHT-013, CHT-014, CHT-016: groups

fn wm(key: &str, name: &str) -> WMember {
    WMember {
        key: key.into(),
        name: name.into(),
        inbox: format!("t{key}"),
        server: None,
    }
}

fn list(version: i64, members: &[&str]) -> GroupList {
    GroupList {
        id: "0123456789abcdef0123456789abcdef".into(),
        name: "Trip".into(),
        colour: Some("#112233".into()),
        version,
        members: members.iter().map(|k| wm(k, &k.to_uppercase())).collect(),
    }
}

#[test]
fn cht_014_who_may_change_a_group() {
    let friends = [FriendCard {
        key: "ann",
        name: "Annie",
        inbox: "inbox-ann",
        server: Some("https://relay.holmnotch.ch"),
    }];
    let mut gs = Vec::new();
    let l = list(1, &["me", "ann", "zed"]);
    assert_eq!(
        groups::take_list(&mut gs, &[], &l, "me", "zed", Sender::Other, &friends, NOW),
        Outcome::Ignored
    );
    assert_eq!(
        groups::take_list(
            &mut gs,
            &[],
            &list(1, &["ann"]),
            "me",
            "ann",
            Sender::Friend,
            &friends,
            NOW
        ),
        Outcome::Ignored,
        "a list missing me"
    );
    let Outcome::New(g) =
        groups::take_list(&mut gs, &[], &l, "me", "ann", Sender::Friend, &friends, NOW)
    else {
        panic!("new group");
    };
    assert_eq!(
        g.members[1].name, "Annie",
        "a friend's entry from my friends list"
    );
    assert_eq!(g.members[2].name, "ZED");

    // A friend who is no member may not change a known group.
    let friends2 = [
        FriendCard {
            key: "ann",
            name: "Annie",
            inbox: "inbox-ann",
            server: None,
        },
        FriendCard {
            key: "bob",
            name: "Bob",
            inbox: "inbox-bob",
            server: None,
        },
    ];
    let l2 = list(2, &["me", "bob", "new"]);
    assert_eq!(
        groups::take_list(
            &mut gs,
            &[],
            &l2,
            "me",
            "bob",
            Sender::Friend,
            &friends2,
            NOW
        ),
        Outcome::Ignored
    );

    // A second list renames a member who is no friend: the entry stays.
    let mut l3 = list(2, &["me", "ann", "zed"]);
    l3.members[2].name = "Other".into();
    l3.name = "Trip 2".into();
    assert_eq!(
        groups::take_list(
            &mut gs,
            &[],
            &l3,
            "me",
            "ann",
            Sender::Friend,
            &friends,
            NOW
        ),
        Outcome::Merged { accepted: true }
    );
    assert_eq!(gs[0].members[2].name, "ZED");
    assert_eq!(gs[0].name, "Trip 2");
    // A version more than 100 above is ignored; a lower one with nothing new changes nothing.
    assert_eq!(
        groups::take_list(
            &mut gs,
            &[],
            &list(103, &["me", "ann", "x"]),
            "me",
            "ann",
            Sender::Friend,
            &friends,
            NOW
        ),
        Outcome::Ignored
    );
    assert_eq!(
        groups::take_list(
            &mut gs,
            &[],
            &list(1, &["me", "ann"]),
            "me",
            "ann",
            Sender::Friend,
            &friends,
            NOW
        ),
        Outcome::Unchanged
    );
    // Identity changed: orphaned.
    assert_eq!(groups::local(&gs[0], "me2"), groups::Local::Orphaned);
}

#[test]
fn cht_013_sixteen_and_gone() {
    let mut gs = Vec::new();
    let keys: Vec<String> = (0..20).map(|i| format!("k{i}")).collect();
    let mut ks: Vec<&str> = vec!["me"];
    ks.extend(keys.iter().map(String::as_str));
    let out = groups::take_list(
        &mut gs,
        &[],
        &list(1, &ks),
        "me",
        "k0",
        Sender::Own,
        &[],
        NOW,
    );
    let Outcome::New(g) = out else { panic!() };
    assert_eq!(g.members.len(), 16);
    // A member who left is not added again.
    let mut g = gs.remove(0);
    g.members.truncate(3);
    assert!(groups::member_left(&mut g, "k1"));
    gs.push(g);
    groups::take_list(
        &mut gs,
        &[],
        &list(2, &["me", "k0", "k1", "k5"]),
        "me",
        "k0",
        Sender::Friend,
        &[],
        NOW,
    );
    assert!(!gs[0].members.iter().any(|m| m.key == "k1"));
    assert!(gs[0].members.iter().any(|m| m.key == "k5"));
    assert!(!groups::may_add(&gs[0], "k1"));
    assert!(groups::may_add(&gs[0], "k9"));
    assert!(groups::fits(&groups::as_list(&gs[0])));
}

#[test]
fn cht_016_leave_then_an_old_list() {
    let mut gs = Vec::new();
    let mut left = Vec::new();
    let l = list(1, &["me", "ann"]);
    groups::take_list(&mut gs, &left, &l, "me", "ann", Sender::Friend, &[], NOW);
    groups::leave(&mut gs, &mut left, &l.id);
    assert!(gs.is_empty());
    assert_eq!(
        groups::take_list(&mut gs, &left, &l, "me", "ann", Sender::Friend, &[], NOW),
        Outcome::Ignored
    );
    // 64 groups: a new one is refused with the line.
    for i in 0..64 {
        let mut li = list(1, &["me", "ann"]);
        li.id = format!("{i:032x}");
        groups::take_list(&mut gs, &left, &li, "me", "ann", Sender::Friend, &[], NOW);
    }
    let mut li = list(1, &["me", "ann"]);
    li.id = "f".repeat(32);
    assert_eq!(
        groups::take_list(&mut gs, &left, &li, "me", "ann", Sender::Friend, &[], NOW),
        Outcome::TooMany
    );
}

// ---------------------------------------------------------------- CHT-018, CHT-019: reactions

#[test]
fn cht_019_quick_reactions() {
    let defaults: Vec<String> = reactions::DEFAULTS.iter().map(|s| s.to_string()).collect();
    assert_eq!(reactions::quick(&[]), defaults);
    let saved = vec!["🔥".to_string(), "x".into(), "🔥".into(), "👍".into()];
    assert_eq!(
        reactions::quick(&saved),
        ["🔥", "👍", "❤️", "😂", "😮", "😢"]
    );
    // 👍 on place 1 (the second place).
    assert_eq!(
        reactions::set(&[], 1, "👍"),
        ["❤️", "👍", "😮", "😢", "😡", "😂"]
    );
    assert_eq!(reactions::PICKER.len(), 64);
    // Two 🔥: choosing the one I have takes it away.
    assert_eq!(reactions::toggle(Some("🔥"), "🔥"), None);
    assert_eq!(reactions::toggle(Some("🔥"), "❤️").as_deref(), Some("❤️"));
}

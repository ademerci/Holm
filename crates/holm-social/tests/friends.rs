//! Tests of `friends.md` that run on the core's pure parts with a fake clock (seconds as plain numbers).

use holm_social::friends::*;
use holm_social::inbox::{Door, GroupAnswer, Known, NoteIn, Why, door, fork_host, fresh};
use holm_social::pacing::{Arrival, Class, From, Gate, Pace, Proof, SendClass, Verdict};

fn a(from: From, class: Class, proof: Proof, catch_up: bool, ticket: u64) -> Arrival {
    Arrival {
        from,
        class,
        proof,
        catch_up,
        ticket,
    }
}
use holm_wire::note::Kind;

const NOW: i64 = 1_800_000_000;
const OWN_DEV: &str = "0123456789abcdef0123456789abcdef";
const OTHER_DEV: &str = "fedcba9876543210fedcba9876543210";

fn known() -> Known {
    let mut k = Known {
        own_key: "me".into(),
        device_id: Some(OWN_DEV.into()),
        ..Known::default()
    };
    k.friends
        .insert("ann".into(), Some("https://relay.holmnotch.ch".into()));
    k.blocked.insert("bad".into());
    k
}

fn note(sender: &str, kind: Kind, t: i64) -> NoteIn {
    NoteIn {
        sender: sender.into(),
        device: None,
        kind,
        t,
        relay_age: 0,
        waited: false,
        seen: false,
        ticket: 1,
        request_id: None,
        proof: Proof::None,
        group: GroupAnswer::Member,
        list_part: false,
    }
}

// FRD-028
#[test]
fn default_face_initials_and_colour() {
    assert_eq!(
        default_face("Lena Hoffmann", None),
        ("LH".into(), "#34C759".into())
    );
    assert_eq!(default_face("", None).0, "?");
    assert_eq!(default_face("Lena", None), ("L".into(), "#FF7A59".into()));
    assert_eq!(default_face("Lena", Some("#5E5CE6")).1, "#5E5CE6");
    assert_eq!(default_face("anna maria berg", None).0, "AB");
}

// F3, B3, G4
#[test]
fn hashes_are_short_and_stable() {
    let h = profile_hash("Lena", "", "", &[]);
    assert_eq!(h.len(), 22);
    assert_eq!(h, profile_hash("Lena", "", "", &[]));
    assert_ne!(h, profile_hash("Lena", "hi", "", &[]));
    let s = short_key("some key");
    assert_eq!(s.len(), 8);
    assert!(s.bytes().all(|b| b.is_ascii_hexdigit()) && !s.contains("key"));
}

// FRD-012, D1 to D4
#[test]
fn door_order_and_sorting() {
    let mut g = Gate::default();
    let k = known();
    let mut seen = note("ann", Kind::Ping, NOW);
    seen.seen = true;
    assert_eq!(door(&mut g, &k, NOW, &seen), Err(Why::Seen));
    assert_eq!(
        door(&mut g, &k, NOW, &note("bad", Kind::Request, NOW)),
        Err(Why::Blocked)
    );
    assert_eq!(
        door(&mut g, &k, NOW, &note("ann", Kind::Ping, NOW - 605_101)),
        Err(Why::Time)
    );
    assert_eq!(
        door(&mut g, &k, NOW, &note("ann", Kind::Ping, NOW + 301)),
        Err(Why::Time)
    );
    assert_eq!(
        door(&mut g, &k, NOW, &note("ann", Kind::Ping, NOW)),
        Ok(Door::Pass(From::Friend))
    );
    // Own key: only another computer's device id.
    assert_eq!(
        door(&mut g, &k, NOW, &note("me", Kind::Device, NOW)),
        Err(Why::Sort)
    );
    let mut own = note("me", Kind::Device, NOW);
    own.device = Some(OWN_DEV.into());
    assert_eq!(door(&mut g, &k, NOW, &own), Err(Why::Sort));
    own.device = Some(OTHER_DEV.into());
    assert_eq!(door(&mut g, &k, NOW, &own), Ok(Door::Pass(From::Own)));
    // A stranger's friends-only kind is dropped without a violation.
    for _ in 0..10 {
        assert_eq!(
            door(&mut g, &k, NOW, &note("zed", Kind::Chat, NOW)),
            Err(Why::Sort)
        );
    }
    assert!(!g.is_silenced("zed", NOW));
}

// FRD-012: 25 strangers writing friends-only kinds get nothing through
#[test]
fn twenty_five_strangers_pass_nothing() {
    let mut g = Gate::default();
    let k = known();
    for i in 0..25 {
        for kind in [Kind::Ping, Kind::Profile, Kind::Files, Kind::Wave] {
            assert!(door(&mut g, &k, NOW, &note(&format!("s{i}"), kind, NOW)).is_err());
        }
    }
}

// FRD-026, S7
#[test]
fn fork_hosts_are_refused() {
    for h in [
        "https://holynotch.example",
        "https://a.elifox.ch/x",
        "https://62-83-85-236.sslip.io:8443",
        "https://ELIFOX.CH",
    ] {
        assert!(fork_host(h), "{h}");
    }
    for h in [
        "https://relay.holmnotch.ch",
        "https://notelifox.ch",
        "https://ntfy.sh",
    ] {
        assert!(!fork_host(h), "{h}");
    }
    let mut k = known();
    k.friends
        .insert("fork".into(), Some("https://x.elifox.ch".into()));
    assert_eq!(
        door(
            &mut Gate::default(),
            &k,
            NOW,
            &note("fork", Kind::Ping, NOW)
        ),
        Err(Why::Server)
    );
}

// L1, D4
#[test]
fn freshness_of_kinds() {
    assert!(fresh(Kind::Ping, NOW, NOW - 30, 0));
    assert!(!fresh(Kind::Ping, NOW, NOW - 31, 31));
    // clock 10 min behind: relay age counts while now - T is at most 645 s
    assert!(fresh(Kind::Files, NOW, NOW - 600, 5));
    assert!(!fresh(Kind::Files, NOW, NOW - 120, 120));
    assert!(fresh(Kind::Request, NOW, NOW - 172_800, 0));
    assert!(!fresh(Kind::Request, NOW, NOW, 172_801));
    assert!(!fresh(Kind::Wave, NOW, NOW - 121, 121));
}

// FRD-025, CRY-022: stranger flood gives 3, then silence for 5 min
#[test]
fn stranger_flood_three_then_silenced() {
    let mut g = Gate::default();
    let k = known();
    let mut passed = 0;
    for i in 0..10 {
        if door(&mut g, &k, NOW + i, &note("zed", Kind::Request, NOW))
            == Ok(Door::Pass(From::Stranger))
        {
            passed += 1;
        }
    }
    assert_eq!(passed, 3);
    assert!(g.is_silenced("zed", NOW + 10));
    assert!(g.is_silenced("zed", NOW + 5 + 299));
    assert!(!g.is_silenced("zed", NOW + 5 + 301));
}

// CRY-022: all strangers together get at most 15 requests a minute
#[test]
fn stranger_total() {
    let mut g = Gate::default();
    let passed = (0..30)
        .filter(|i| {
            g.pass(
                &format!("s{i}"),
                a(From::Stranger, Class::Stranger, Proof::None, false, 0),
                NOW,
            ) == Verdict::Pass
        })
        .count();
    assert_eq!(passed, 15);
}

// C8: wrong proofs, 5 per sender in 10 min; right proofs count against nothing
#[test]
fn wrong_and_right_proofs() {
    let mut g = Gate::default();
    for i in 0..20 {
        assert_eq!(
            g.pass(
                "r",
                a(From::Stranger, Class::Stranger, Proof::Right, false, 0),
                NOW + i
            ),
            Verdict::Pass
        );
    }
    let mut passed = 0;
    for t in [0, 1, 2, 200, 400] {
        if g.pass(
            "w",
            a(From::Stranger, Class::Stranger, Proof::Wrong, false, 0),
            NOW + t,
        ) == Verdict::Pass
        {
            passed += 1;
        }
    }
    assert_eq!(passed, 5);
    assert_eq!(
        g.pass(
            "w",
            a(From::Stranger, Class::Stranger, Proof::Wrong, false, 0),
            NOW + 590
        ),
        Verdict::Drop
    );
}

// CRY-023: decline at 0 s: offer at 25 s dropped, at 31 s shown; second decline 60 s
#[test]
fn quiet_after_decline() {
    let mut g = Gate::default();
    g.declined("ann", NOW);
    assert_eq!(
        g.pass(
            "ann",
            a(From::Friend, Class::Offer, Proof::None, false, 0),
            NOW + 25
        ),
        Verdict::Drop
    );
    assert_eq!(
        g.pass(
            "ann",
            a(From::Friend, Class::Offer, Proof::None, false, 0),
            NOW + 31
        ),
        Verdict::Pass
    );
    g.declined("ann", NOW + 40);
    assert_eq!(
        g.pass(
            "ann",
            a(From::Friend, Class::Offer, Proof::None, false, 0),
            NOW + 40 + 59
        ),
        Verdict::Drop
    );
    assert_eq!(
        g.pass(
            "ann",
            a(From::Friend, Class::Offer, Proof::None, false, 0),
            NOW + 40 + 61
        ),
        Verdict::Pass
    );
}

// CRY-024: three violations: dropped at 4 min, accepted at 6 min; restart lifts it; a burst of catch-up is no
// violation; steps 5 min, 30 min, 24 h
#[test]
fn silence_steps() {
    let mut g = Gate::default();
    for _ in 0..7 {
        g.pass(
            "ann",
            a(From::Friend, Class::Talk, Proof::None, false, 0),
            NOW,
        );
    }
    assert!(g.is_silenced("ann", NOW + 240));
    assert!(!g.is_silenced("ann", NOW + 360));
    assert!(!Gate::default().is_silenced("ann", NOW + 240));
    for i in 0..100 {
        assert_eq!(
            g.pass(
                "bob",
                a(From::Friend, Class::Talk, Proof::None, true, 0),
                NOW + i / 10
            ),
            Verdict::Pass
        );
    }
    // Next silence of ann is 30 min.
    let t = NOW + 400;
    for i in 0..8 {
        g.pass(
            "ann",
            a(From::Friend, Class::Talk, Proof::None, false, 0),
            t + i,
        );
    }
    assert!(g.is_silenced("ann", t + 1700));
    assert!(!g.is_silenced("ann", t + 1900));
    g.clear("ann");
    assert!(!g.is_silenced("ann", t + 10));
}

// G2: a friend's card notes wait in order and are released with tokens
#[test]
fn card_notes_wait_and_release() {
    let mut g = Gate::default();
    let v: Vec<_> = (0..4)
        .map(|i| {
            g.pass(
                "ann",
                a(From::Friend, Class::Card, Proof::None, false, i),
                NOW,
            )
        })
        .collect();
    assert_eq!(
        v,
        [Verdict::Pass, Verdict::Pass, Verdict::Wait, Verdict::Wait]
    );
    assert_eq!(g.release("ann", NOW + 10), Vec::<u64>::new());
    assert_eq!(g.release_at("ann", NOW + 10), Some(NOW + 200));
    assert_eq!(g.release("ann", NOW + 200), vec![2]);
    assert_eq!(g.release("ann", NOW + 400), vec![3]);
    assert!(!g.is_silenced("ann", NOW + 400));
}

// G2: the line holds 300; a full line is held and counted
#[test]
fn line_of_300() {
    let mut g = Gate::default();
    let mut held = 0;
    for i in 0..305 {
        if g.pass(
            "ann",
            a(From::Friend, Class::Card, Proof::None, false, i),
            NOW,
        ) == Verdict::Held
        {
            held += 1;
        }
    }
    assert_eq!(held, 3);
    assert_eq!(g.drain("ann").len(), 300);
}

// G1: at most 512 senders
#[test]
fn gate_tracks_512() {
    let mut g = Gate::default();
    for i in 0..600 {
        g.pass(
            &format!("f{i}"),
            a(From::Friend, Class::Talk, Proof::None, false, 0),
            NOW + i,
        );
    }
    assert_eq!(g.tracked(), 512);
}

// P2, P4, L3: offers at 0, 17, then spacing; after a "no" 30 s + reserve
#[test]
fn sending_pace() {
    let mut p = Pace::default();
    assert_eq!(p.at("ann", SendClass::Offer, NOW), NOW);
    p.sent("ann", SendClass::Offer, NOW);
    assert_eq!(p.at("ann", SendClass::Offer, NOW + 5), NOW + 17);
    p.sent("ann", SendClass::Offer, NOW + 17);
    assert_eq!(p.at("ann", SendClass::Offer, NOW + 18), NOW + 34);
    p.no("bob", NOW);
    assert_eq!(p.at("bob", SendClass::Offer, NOW), NOW + 32);
    p.no("bob", NOW + 40);
    assert_eq!(p.at("bob", SendClass::Offer, NOW + 40), NOW + 102);
}

// P3, P5: a friend returns after 2 held card notes: next note waits the full spacing
#[test]
fn heard_sets_bucket() {
    let mut p = Pace::default();
    p.heard("ann", SendClass::Card, 2, NOW);
    assert_eq!(p.at("ann", SendClass::Card, NOW), NOW + 202);
    p.heard("bob", SendClass::Talk, 4, NOW);
    assert_eq!(p.at("bob", SendClass::Talk, NOW), NOW + 7);
}

// FRD-013, T4, O1
#[test]
fn presence_online_two_minutes() {
    let mut pr = Presence::default();
    assert!(pr.heard("ann", NOW));
    assert!(!pr.heard("ann", NOW + 60));
    assert!(pr.online("ann", NOW + 179));
    assert!(pr.expire(NOW + 179).is_empty());
    assert_eq!(pr.expire(NOW + 180), vec!["ann".to_string()]);
    pr.heard("ann", NOW);
    assert!(pr.failed("ann", NOW + 1));
    assert!(
        pr.may_ask("ann", NOW, false)
            && !pr.may_ask("ann", NOW + 59, false)
            && pr.may_ask("ann", NOW + 60, false)
    );
    assert!(pr.may_ask("ann", NOW + 61, true));
    assert!(
        pr.may_answer("ann", NOW)
            && !pr.may_answer("ann", NOW + 9)
            && pr.may_answer("ann", NOW + 10)
    );
    assert!(is_sign_of_life(Kind::Chat, 30, false));
    assert!(!is_sign_of_life(Kind::Chat, 31, false));
    assert!(!is_sign_of_life(Kind::Ping, 0, true));
    assert!(!is_sign_of_life(Kind::Files, 0, false));
}

// FRD-017, W1: a wave within 10 s shows the wait; a failure gives the counts back; 20 per hour
#[test]
fn waves() {
    let mut w = Limiter::default();
    assert_eq!(w.try_take("ann", NOW), Ok(()));
    assert_eq!(w.try_take("ann", NOW + 10), Err(20));
    w.give_back("ann");
    assert_eq!(w.try_take("ann", NOW + 10), Ok(()));
    for i in 0..19 {
        assert_eq!(w.try_take(&format!("f{i}"), NOW + 11), Ok(()));
    }
    assert!(w.try_take("late", NOW + 12).is_err());
    assert_eq!(w.try_take("late", NOW + 3600 + 11), Ok(()));
}

// FRD-019, T5
#[test]
fn own_devices() {
    let mut d = Devices::default();
    d.heard("a", "Laptop", NOW);
    d.heard("b", "", NOW);
    assert_eq!(d.list()[1].name, "Holm");
    // the same name with a new id replaces
    assert_eq!(d.heard("c", "Laptop", NOW + 1), vec!["a".to_string()]);
    assert!(d.failed("c"));
    assert_eq!(d.expire(NOW + 1800), vec!["b".to_string()]);
    for i in 0..33 {
        d.heard(&format!("d{i}"), &format!("PC {i}"), NOW + i);
    }
    assert_eq!(d.list().len(), 32);
    assert!(d.list().iter().all(|x| x.id != "d0"));
}

// FRD-005, R2 to R4, R8
#[test]
fn requests_lists() {
    let mut inc = Incoming::default();
    for i in 0..32 {
        assert!(inc.add(InRequest {
            id: format!("{i}"),
            key: format!("k{i}"),
            name: "x".into(),
            sent: NOW + i,
            by_invite: false
        }));
    }
    assert!(!inc.add(InRequest {
        id: "n".into(),
        key: "kn".into(),
        name: "x".into(),
        sent: NOW + 40,
        by_invite: false
    }));
    assert!(inc.add(InRequest {
        id: "p".into(),
        key: "kp".into(),
        name: "x".into(),
        sent: NOW + 41,
        by_invite: true
    }));
    assert!(inc.list.iter().all(|r| r.id != "0") && inc.list.len() == 32);
    assert!(inc.cancel("p", "other").is_none());
    assert!(inc.cancel("p", "kp").is_some());
    assert_eq!(inc.expire(NOW + 2 * 86_400 + 2), vec!["1".to_string()]);

    let out = OutRequest {
        id: "r".into(),
        key: "k".into(),
        sent: NOW,
        by_invite: false,
        state: OutState::Sent,
    };
    assert!(out.listed(NOW + 2 * 86_400) && !out.listed(NOW + 2 * 86_400 + 1));
    assert!(out.answered_by("r", "k", NOW + 3 * 86_400));
    assert!(!out.answered_by("r", "other", NOW));
    assert!(!out.answered_by("r", "k", NOW + 11 * 86_400 + 1));
    assert!(same_name(" Lena ", "lena") && !same_name("", ""));
}

// C1, C7, T3
#[test]
fn invite_codes() {
    let inv = [
        Invite {
            code: "A".into(),
            expires: NOW + 7200,
        },
        Invite {
            code: "B".into(),
            expires: NOW + 3000,
        },
    ];
    assert_eq!(
        shown_code(&inv, NOW, None).map(|i| i.code.as_str()),
        Some("A")
    );
    assert!(shown_code(&inv[1..], NOW, None).is_none());
    assert!(shown_code(&inv, NOW, Some(NOW)).is_none());
    let exp = NOW;
    assert!(proof_time_ok(exp + 300, exp + 300, exp));
    assert!(!proof_time_ok(exp + 301, exp, exp));
    assert!(!proof_time_ok(exp - 700, exp, exp));
}

// ---- C3, C5, C10: codes typed into Add a friend (FRD-002 to FRD-004)

const KEY_A: &str = "MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAEVtxLOuqW7V9elCLImX1GvnSHoe6aeEVkvzYK6sVFqeqe-2xjwNLnXx9UnKgUUYLF4pfcFKHkHTZfTR0hjoM1tQ";
const INBOX_A: &str = "wnf-w5ldl65a5wszbikvrhuwqfsoly";

fn long(server: &str) -> String {
    let key = holm_wire::KeyText::parse(KEY_A).unwrap();
    holm_wire::code::write("Lena", "", INBOX_A, &key, server)
}

#[test]
fn typed_codes_in_the_order_of_c5() {
    let https = |s: &str| s.starts_with("https://relay");
    let no = |_: &str| false;
    let yes = |_: &str| true;
    let t = |text: &str,
             own: &str,
             inv: &[String],
             b: &dyn Fn(&str) -> bool,
             f: &dyn Fn(&str) -> bool| { typed(text, own, inv, &https, b, f) };
    let relay = long("https://relay.holmnotch.ch");
    assert_eq!(t("hello there", "me", &[], &no, &no), Typed::NoCode);
    assert_eq!(
        t(&long("https://other.example.org"), "me", &[], &no, &no),
        Typed::Refused
    );
    // Own key wins over blocked and friend.
    assert_eq!(t(&relay, KEY_A, &[], &yes, &yes), Typed::OwnLong);
    assert!(matches!(
        t(&relay, "me", &[], &yes, &yes),
        Typed::Blocked(_)
    ));
    let Typed::Friend(c) = t(&relay, "me", &[], &no, &yes) else {
        panic!()
    };
    assert_eq!(
        Typed::Friend(c).line().unwrap(),
        "Lena is already your friend."
    );
    assert!(matches!(
        t(&format!("see {relay} ok"), "me", &[], &no, &no),
        Typed::Long(_)
    ));
    let own = vec!["HOLM-7KQ2-X9XF-4M8P-2RTV".to_owned()];
    assert_eq!(
        t("holm 7kq2 x9xf 4m8p 2rtv", "me", &own, &no, &no),
        Typed::OwnInvite
    );
    assert_eq!(
        t("HOLM-OIL0-X9XF-4M8P-2RTV", "me", &own, &no, &no),
        Typed::Invite("HOLM-0110-X9XF-4M8P-2RTV".into())
    );
    assert_eq!(
        Typed::NoCode.line().unwrap(),
        "That isn't a Holm code. Codes look like HOLM-7KQ2-9XF4-M3NP-8VWZ."
    );
    assert_eq!(
        Typed::OwnInvite.line().unwrap(),
        "That's your own code: send it to a friend."
    );
    assert!(
        !can_add("123456789", false)
            && can_add("1234567890", false)
            && !can_add("1234567890", true)
    );
    assert_eq!(long_result("Lena", Outcome::No), "Lena declined.");
    assert_eq!(
        invite_message("HOLM-7KQ2-X9XF-4M8P-2RTV"),
        "Add me as a friend on Holm: HOLM-7KQ2-X9XF-4M8P-2RTV (get Holm at holmnotch.ch)"
    );
    assert_eq!(Copied::Busy.line(), "The clipboard is busy, try again");
}

#[test]
fn profile_text_is_cleaned_and_cut_f1() {
    use holm_social::friends::clean_profile;
    let (n, s) = clean_profile("  Lena\u{202E}  ", &"s".repeat(70));
    assert_eq!(n, "Lena");
    assert_eq!(s.len(), 60);
    // 40 clusters of two UTF-16 units each are cut to 40 units, between whole characters.
    let (n, _) = clean_profile(&"\u{1F600}".repeat(40), "");
    assert_eq!(n.encode_utf16().count(), 40);
    assert_eq!(n.chars().count(), 20);
}

#[test]
fn badge_table_keys_are_valid_f6() {
    use holm_social::friends::{BADGES, badge};
    for (k, _) in BADGES {
        assert!(
            holm_wire::KeyText::parse(k).is_ok(),
            "badge key {k} is not valid"
        );
    }
    assert_eq!(
        badge("Admin", BADGES),
        None,
        "a name without a key gets no badge"
    );
}

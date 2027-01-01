//! Tests of `account-sync.md` *Tests* and the vectors of `formats-account.md`, against the account fake only.

use crate::fake::Fake;
use crate::file::{self, Reading, State};
use crate::merge::*;
use crate::section::{self, *};
use crate::wire::{self, Answer, Doc, Error};
use holm_crypto::{Secret, section_open, section_seal};

const KEY_A: &str = "MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAEVtxLOuqW7V9elCLImX1GvnSHoe6aeEVkvzYK6sVFqeqe-2xjwNLnXx9UnKgUUYLF4pfcFKHkHTZfTR0hjoM1tQ";
const KEY_B: &str = "MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAEFsJKwAEz0F1yHLivRKOq8eXdGBNaH71PSaRAYV43nl_gSaz3ukFTRLbaX6XrIN4WDfONtGbiPM5KwYThKxiIEQ";
const I1: &str = "{\"Topic\":\"wnf-w5ldl65a5wszbikvrhuwqfsoly\",\"Server\":null,\"Key\":\"MIGHAgEAMBMGByqGSM49AgEGCCqGSM49AwEHBG0wawIBAQQgjHlXHjYUF4uEfQ79k5ln5WdqrOSX9nXOJuujD3NYJWehRANCAARW3Es66pbtX16UIsiZfUa+dIeh7pp4RWS/NgrqxUWp6p77bGPA0udfH1ScqBRRgsXil9wUoeQdNl9NHSGOgzW1\",\"Stamp\":1767000000000}";
const T0: i64 = 1_767_000_000_000;

/// Test stand-in for the server check of `formats-identity.md` 6.4 (holm-account cannot reach `holm-net`; finding).
fn server_ok(s: &str) -> bool {
    s.starts_with("https://") && !s.contains("192.168.") && !s.contains("localhost") && s.len() > 8
}

fn sha(s: &[u8]) -> String {
    holm_crypto::sha256(&[s])
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

// ---------------------------------------------------------------- vectors of formats-account.md

#[test]
fn profile_p1_h1() {
    let p = Profile {
        name: Some("Test".into()),
        color: Some("#FF8800".into()),
        ..Profile::default()
    };
    assert_eq!(
        write_profile(&p, T0),
        "{\"Name\":\"Test\",\"Status\":null,\"Color\":\"#FF8800\",\"Picture\":null,\"Stamp\":1767000000000}"
    );
    assert_eq!(
        p.hash(),
        "4BCC1A51E9148CF5E5384C8E10A583D25433B7801D77808B24BBC59C0AB79802"
    );
}

#[test]
fn settings_g1_g2() {
    let g1 = write_settings(&[
        ("BounceLevel".into(), "1".into(), T0),
        ("Ai".into(), "null".into(), 0),
    ]);
    assert_eq!(
        g1,
        "{\"Values\":{\"BounceLevel\":1,\"Ai\":null},\"Stamps\":{\"BounceLevel\":1767000000000,\"Ai\":0}}"
    );
    assert_eq!(crate::relaxed("<ä>&'+\""), "\"<ä>&'+\\\"\"");
    let g2 = default_settings();
    assert_eq!(g2.len(), 2763);
    assert_eq!(
        sha(g2.as_bytes()),
        "7da9e87da4e4ee048443df2d2f9abaadf3e3ed9fe0a0e37e77937a0f02b43eba"
    );
    assert_eq!(SETTINGS.len(), 76);
}

#[test]
fn achievements_a1() {
    let t = Trophies {
        counters: vec![("Songs".into(), 70)],
        unlocked: vec![("FirstSong".into(), 300)],
        streak_day: Some("2026-11-17".into()),
    };
    let s = write_trophies(&t);
    assert_eq!(
        s,
        "{\"Counters\":{\"Songs\":70},\"Unlocked\":{\"FirstSong\":300},\"StreakDay\":\"2026-11-17\"}"
    );
    assert_eq!(read_trophies(s.as_bytes()), Read::Opened(t));
}

#[test]
fn identity_i1_i1f_n1() {
    let Read::Opened(i) = read_identity(I1.as_bytes(), &server_ok) else {
        panic!()
    };
    assert_eq!(
        i.fingerprint(),
        format!("wnf-w5ldl65a5wszbikvrhuwqfsoly|{KEY_A}")
    );
    assert_eq!(&*write_identity(&i.identity, None, T0), I1);
    for k in ["\"\"", "\"AAAA\""] {
        let bad = I1.replace(
            &I1[I1.find("\"Key\":").unwrap() + 6..I1.find(",\"Stamp").unwrap()],
            k,
        );
        assert!(matches!(
            read_identity(bad.as_bytes(), &server_ok),
            Read::Unreadable
        ));
    }
    let bad_topic = I1.replace("wnf-w5ldl65a5wszbikvrhuwqfsoly", "a b");
    assert!(matches!(
        read_identity(bad_topic.as_bytes(), &server_ok),
        Read::Unreadable
    ));
}

#[test]
fn refusals_w1_to_w8_and_j() {
    let un = |s: &[u8]| matches!(read_settings(s), Read::Unreadable);
    assert!(un(b"{\"Values\":null,\"Stamps\":{}}"));
    assert!(un(b"{\"Values\":{},\"Stamps\":{\"Bounce\":\"1\"}}"));
    assert!(matches!(
        read_settings(b"{\"Values\":{\"Bounce\":\"yes\"},\"Stamps\":{\"Bounce\":1}}"),
        Read::Opened(_)
    ));
    assert!(matches!(
        read_settings(b"{\"Values\":{\"QuietFrom\":\"\\ud800\"},\"Stamps\":{}}"),
        Read::Opened(_)
    ));
    assert!(un(b"{\"Values\":{\"QuietFrom\":\"\xFF\"},\"Stamps\":{}}"));
    assert!(un(b"") && un(b"{") && un(b"\xEF\xBB\xBF{}"));
    assert!(matches!(read_settings(b"null"), Read::Missing));
    assert!(matches!(
        read_friends(b"{\"Friends\":[null],\"Removed\":{}}", &server_ok),
        Read::Unreadable
    ));
    let Read::Opened(f) = read_friends(
        b"{\"Friends\":[{\"Name\":null,\"Topic\":null,\"Key\":null}],\"Removed\":{}}",
        &server_ok,
    ) else {
        panic!()
    };
    assert!(matches!(f.entries[0], Entry::Skipped(_)));
    let Read::Opened(t) = read_trophies(b"{\"Counters\":{},\"Unlocked\":{},\"StreakDay\":\"abc\"}")
    else {
        panic!()
    };
    assert!(!is_day(t.streak_day.as_deref().unwrap()));
    assert!(matches!(
        read_trophies(b"{\"Counters\":{},\"Unlocked\":{},\"StreakDay\":5}"),
        Read::Unreadable
    ));
}

#[test]
fn friends_f1_and_checks() {
    let f1 = format!(
        "{{\"Friends\":[{{\"Name\":\"Lena\",\"Topic\":\"abc_DEF-123\",\"Key\":\"{KEY_A}\",\"Server\":null,\"Picture\":null,\"Status\":null,\"Color\":null,\"Added\":1767000000000}}],\"Removed\":{{\"{KEY_B}\":1766000000000}}}}"
    );
    let Read::Opened(f) = read_friends(f1.as_bytes(), &server_ok) else {
        panic!()
    };
    let Entry::Friend(e) = &f.entries[0] else {
        panic!()
    };
    assert_eq!(
        (e.name.as_str(), e.added, e.key.as_str()),
        ("Lena", T0, KEY_A)
    );
    assert_eq!(f.removed, vec![(KEY_B.to_owned(), 1_766_000_000_000)]);
    let j = f1.replace(KEY_A, "KEY");
    let Read::Opened(f) = read_friends(j.as_bytes(), &server_ok) else {
        panic!()
    };
    assert!(matches!(f.entries[0], Entry::Skipped(_)));
    assert!(topic_ok("abc_DEF-123") && topic_ok(&"a".repeat(64)));
    for t in ["", &"a".repeat(65), "a b", "ä"] {
        assert!(!topic_ok(t));
    }
    assert_eq!(
        friend_server(Some("https://relay.holmnotch.ch/"), &server_ok).as_deref(),
        Some("https://relay.holmnotch.ch")
    );
    for s in ["   ", "/", "https://192.168.1.5"] {
        assert_eq!(friend_server(Some(s), &server_ok), None);
    }
}

#[test]
fn friends_m1_duplicates_and_m3_skipped() {
    let e = |n: &str, t: &str, st: &str, c: &str, a: i64| {
        format!(
            "{{\"Name\":\"{n}\",\"Topic\":\"{t}\",\"Key\":\"{KEY_A}\",\"Server\":null,\"Picture\":null,\"Status\":{st},\"Color\":{c},\"Added\":{a}}}"
        )
    };
    let text = format!(
        "{{\"Friends\":[{},{}],\"Removed\":{{}}}}",
        e("Lena", "a", "null", "null", 1),
        e("L2", "b", "\"hi\"", "\"#ff8800\"", 2)
    );
    let Read::Opened(f) = read_friends(text.as_bytes(), &server_ok) else {
        panic!()
    };
    assert_eq!(f.entries.len(), 1);
    let Entry::Friend(x) = &f.entries[0] else {
        panic!()
    };
    assert_eq!(
        (x.name.as_str(), x.topic.as_str(), x.added),
        ("Lena", "a", 2)
    );
    assert_eq!(
        (x.status.as_deref(), x.color.as_deref()),
        (Some("hi"), Some("#FF8800"))
    );
}

#[test]
fn pictures_g() {
    for ok in [
        "iVBORw0KGgoAAAANSUhEUgAAAAEAAAAB",
        "iVBORw0KGgoAAAANSUhEUgAAAgAAAAIA",
        "/9j/wAAHCAAQACAA",
        "R0lGODlhAgADAA==",
    ] {
        assert_eq!(picture(ok).as_deref(), Some(ok), "{ok}");
    }
    for no in [
        "iVBORw0KGgoAAAANSUhEUgAAAgEAAAAB",
        "iVBORw0KGgoAAAANSUhEUgAAAAAAAAAB",
        "iVBORw0KGgoAAAANSUhEUgAAAAEAAAA=",
        "R0lGODlhAQIBAA==",
        "AAAA",
        "!",
        "/9j/2gAC",
        "/9j/wAAGCAAQACA=",
        "/9j/4AAQqrs=",
        "  ",
    ] {
        assert_eq!(picture(no), None, "{no}");
    }
}

#[test]
fn account_json_aj() {
    let aj1 = "{\"Email\":\"test@example.com\",\"Uid\":\"TESTUID0001\",\"RefreshToken\":\"AAAA\",\"DataKey\":\"AAAA\",\"LastSync\":1767000000,\"State\":{\"SettingsValues\":{\"Bounce\":true,\"BounceLevel\":1.5},\"SettingsStamps\":{\"Bounce\":0,\"BounceLevel\":1767000000000},\"ProfileHash\":\"4BCC1A51E9148CF5E5384C8E10A583D25433B7801D77808B24BBC59C0AB79802\",\"ProfileStamp\":0,\"FriendsAdded\":{},\"FriendsKnown\":[],\"FriendsRemoved\":{},\"IdentityFingerprint\":null,\"IdentityStamp\":0}}";
    let Reading::SignedIn(f) = file::read(aj1.as_bytes()) else {
        panic!()
    };
    assert_eq!(file::write(&f), aj1);
    assert_eq!(file::read(b"{\"Uid\":5}"), Reading::Refused);
    assert_eq!(file::read(b"[1]"), Reading::Refused);
    assert_eq!(file::read(b"{}"), Reading::SignedOut);
    assert_eq!(file::read(b"null"), Reading::SignedOut);
    assert_eq!(
        file::read(b"{\"Uid\":\"TESTUID0001\",\"RefreshToken\":\"AAAA\",\"DataKey\":null}"),
        Reading::Damaged
    );
    // Empty State is the nine defaults; unknown top-level members are kept.
    let Reading::SignedIn(f) =
        file::read(b"{\"Uid\":\"U\",\"RefreshToken\":\"A\",\"DataKey\":\"A\",\"Future\":[1]}")
    else {
        panic!()
    };
    assert!(
        file::write(&f)
            .ends_with("\"IdentityFingerprint\":null,\"IdentityStamp\":0},\"Future\":[1]}")
    );
}

#[test]
fn wire_q_examples() {
    let r = wire::sign_in(
        true,
        "KEY",
        "test@example.com",
        "1WjLZDlvUytWN80Q4MFU15VJslE_8K1Ne1zJGbdyFcA",
    );
    assert_eq!(
        r.body.unwrap(),
        "{\"email\":\"test@example.com\",\"password\":\"1WjLZDlvUytWN80Q4MFU15VJslE_8K1Ne1zJGbdyFcA\",\"returnSecureToken\":true}"
    );
    let a = |s: u16, b: &str| -> (u16, Vec<u8>) { (s, b.as_bytes().to_vec()) };
    let sess = |(s, b): (u16, Vec<u8>)| {
        wire::read_session(&Answer {
            status: s,
            body: &b,
        })
    };
    assert_eq!(sess(a(200, "{\"localId\":\"TESTUID0001\",\"idToken\":\"T\",\"refreshToken\":\"R\",\"expiresIn\":\"3600\"}")).unwrap().uid, "TESTUID0001");
    assert_eq!(
        sess(a(
            200,
            "{\"localId\":\"TESTUID0001\",\"refreshToken\":\"R\"}"
        )),
        Err(Error::Missing("idToken"))
    );
    for e in ["", ",\"expiresIn\":\"abc\"", ",\"expiresIn\":\"-1\""] {
        let b = format!("{{\"localId\":\"U\",\"idToken\":\"T\",\"refreshToken\":\"R\"{e}}}");
        assert_eq!(sess(a(200, &b)).unwrap().expires_in, 3600);
    }
    assert_eq!(
        sess(a(
            200,
            "{\"localId\":\"\",\"idToken\":\"T\",\"refreshToken\":\"R\"}"
        )),
        Err(Error::Missing("localId"))
    );
    assert_eq!(sess(a(200, "[]")), Err(Error::Missing("localId")));
    assert_eq!(
        wire::renew("KEY", "a b+c").body.unwrap(),
        "grant_type=refresh_token&refresh_token=a+b%2Bc"
    );
    let ren = |(s, b): (u16, Vec<u8>)| {
        wire::read_renewal(&Answer {
            status: s,
            body: &b,
        })
    };
    assert_eq!(ren(a(200, "{\"user_id\":\"TESTUID0001\",\"id_token\":\"T\",\"refresh_token\":\"R\",\"expires_in\":\"3600\"}")).unwrap().uid, "TESTUID0001");
    assert_eq!(ren(a(200, "")), Err(Error::NoAnswer));
    assert_eq!(
        wire::delete_user("KEY", "T").body.unwrap(),
        "{\"idToken\":\"T\"}"
    );
    let q7 = wire::write_doc("users/TESTUID0001", "T", "vault", "v1.x", None).unwrap();
    assert!(
        q7.url
            .ends_with("/users/TESTUID0001?currentDocument.exists=false")
    );
    assert_eq!(
        q7.body.unwrap(),
        "{\"fields\":{\"vault\":{\"stringValue\":\"v1.x\"}}}"
    );
    let q8 = wire::write_doc(
        "users/TESTUID0001/sync/profile",
        "T",
        "data",
        "v1.x",
        Some("2026-12-27T08:05:03.123456Z"),
    )
    .unwrap();
    assert!(
        q8.url
            .ends_with("profile?currentDocument.updateTime=2026-12-27T08%3A05%3A03.123456Z")
    );
    let doc = |(s, b): (u16, Vec<u8>)| {
        wire::read_document(
            &Answer {
                status: s,
                body: &b,
            },
            "data",
        )
    };
    assert_eq!(
        doc(a(
            200,
            "{\"name\":\"x\",\"fields\":{\"data\":{\"stringValue\":\"S\"}},\"updateTime\":\"2026-12-27T08:05:03.123456Z\"}"
        )),
        Ok(Doc::Found {
            text: Some("S".into()),
            update_time: "2026-12-27T08:05:03.123456Z".into()
        })
    );
    assert_eq!(doc(a(200, "{\"fields\":{}}")), Err(Error::NoAnswer));
    assert_eq!(doc(a(200, "[]")), Err(Error::NoAnswer));
    assert_eq!(doc(a(404, "x")), Ok(Doc::None));
    assert_eq!(
        wire::error_code(
            400,
            b"{\"error\":{\"message\":\"WEAK_PASSWORD : some words\"}}"
        ),
        "WEAK_PASSWORD"
    );
    assert_eq!(
        wire::error_code(
            400,
            b"{\"error\":{\"message\":\"Bad request.\",\"status\":\"FAILED_PRECONDITION\"}}"
        ),
        "FAILED_PRECONDITION"
    );
    assert_eq!(wire::error_code(404, b"x"), "NOT_FOUND");
    assert_eq!(wire::error_code(500, b"{}"), "500");
    assert_eq!(wire::error_code(302, b""), "302");
    for p in ["users/TESTUID0001", "users/TESTUID0001/sync/settings"] {
        assert!(wire::path_ok(p));
    }
    let long = "a".repeat(1025);
    for p in [
        "",
        "users//x",
        "users/..",
        "users/a%2Fb",
        "users/a%2",
        "users/a%25",
        "users/a b",
        "users/a?b",
        "users/a#b",
        "users/a\\b",
        &long,
    ] {
        assert!(!wire::path_ok(p), "{p}");
    }
    let big = vec![b' '; wire::MAX_ANSWER + 1];
    assert_eq!(
        wire::read_session(&Answer {
            status: 200,
            body: &big
        }),
        Err(Error::TooLarge)
    );
}

#[test]
fn sealed_s2_and_limits() {
    let key = Secret::from_bytes(std::array::from_fn(|i| i as u8));
    let p1 = b"{\"Name\":\"Test\",\"Status\":null,\"Color\":\"#FF8800\",\"Picture\":null,\"Stamp\":1767000000000}";
    let s = section_seal(&key, "TESTUID0001", "profile", p1).unwrap();
    assert!(wire::sealed_ok(Some("profile"), &s));
    assert_eq!(
        section_open(&key, "TESTUID0001", "profile", &s)
            .unwrap()
            .expose(),
        p1
    );
    assert!(section_open(&key, "TESTUID0001", "settings", &s).is_err());
    assert!(!wire::sealed_ok(
        Some("identity"),
        &format!("v1.{}", "A".repeat(4094))
    ));
    assert!(!wire::sealed_ok(None, "v1.AAA"));
}

// ---------------------------------------------------------------- merge: table-driven

fn settings_local(pairs: &[(&str, &str)]) -> Vec<LocalSetting> {
    SETTINGS
        .iter()
        .map(|(n, _, d)| LocalSetting {
            name: (*n).into(),
            text: pairs
                .iter()
                .find(|p| p.0 == *n)
                .map_or((*d).into(), |p| p.1.into()),
            defaulted: false,
            held: false,
        })
        .collect()
}

fn remote_none() -> Remote {
    Remote {
        settings: Read::Missing,
        profile: Read::Missing,
        friends: Read::Missing,
        trophies: Read::Missing,
    }
}

fn round(now: i64) -> Round {
    Round {
        now,
        tomorrow: "2027-01-02".into(),
        skip_friends: false,
    }
}

fn opened_settings(text: &str) -> Read<Settings> {
    read_settings(text.as_bytes())
}

/// T11: ACC-011 acceptance lines, the tie rule and M0's "+1".
#[test]
fn t11_settings() {
    // First sync: the account wins where it has the name.
    let remote = write_settings(&[("ClockStyle".into(), "\"dark\"".into(), 5)]);
    let l = Local {
        settings: settings_local(&[("ClockStyle", "\"light\"")]),
        ..Local::default()
    };
    let rm = Remote {
        settings: opened_settings(&remote),
        ..remote_none()
    };
    let o = merge(&l, &State::default(), &rm, &round(T0));
    assert_eq!(
        o.settings_changed,
        vec![("ClockStyle".into(), "\"dark\"".into())]
    );
    // A later change here beats the account, stamped at least the replaced stamp + 1.
    let st = o.state.clone();
    let l2 = Local {
        settings: settings_local(&[("ClockStyle", "\"neon\"")]),
        ..Local::default()
    };
    let o2 = merge(&l2, &st, &rm, &round(1)); // clock far behind
    assert!(o2.settings_changed.is_empty());
    assert_eq!(get_stamp(&o2.state, "ClockStyle"), 6);
    assert!(
        o2.writes
            .iter()
            .any(|w| w.0 == "settings" && w.1.contains("\"ClockStyle\":\"neon\""))
    );
    // Equal stamps, neither 0: the larger raw text wins (2.10.1 rule).
    let st3 = State {
        settings_values: vec![("QuietFrom".into(), "\"21:00\"".into())],
        settings_stamps: vec![("QuietFrom".into(), 7)],
        ..State::default()
    };
    let l3 = Local {
        settings: settings_local(&[("QuietFrom", "\"22:00\"")]),
        stamps: vec![("setting:QuietFrom".into(), 7)],
        ..Local::default()
    };
    let r3 = write_settings(&[("QuietFrom".into(), "\"23:00\"".into(), 8)]);
    let o3 = merge(
        &l3,
        &st3,
        &Remote {
            settings: opened_settings(&r3),
            ..remote_none()
        },
        &round(0),
    );
    assert_eq!(
        o3.settings_changed,
        vec![("QuietFrom".into(), "\"23:00\"".into())]
    );
    // A value in another text form (2.10.1 `account.json`) is no change (W3, AJ2).
    let st4 = State {
        settings_values: vec![("SearchEngine".into(), "\"\\u0067oogle\"".into())],
        settings_stamps: vec![("SearchEngine".into(), 3)],
        ..State::default()
    };
    let r4 = write_settings(&[("SearchEngine".into(), "\"bing\"".into(), 4)]);
    let o4 = merge(
        &Local {
            settings: settings_local(&[]),
            ..Local::default()
        },
        &st4,
        &Remote {
            settings: opened_settings(&r4),
            ..remote_none()
        },
        &round(T0),
    );
    assert_eq!(
        o4.settings_changed,
        vec![("SearchEngine".into(), "\"bing\"".into())]
    );
}

fn get_stamp(s: &State, n: &str) -> i64 {
    *file::get(&s.settings_stamps, n).unwrap()
}

/// T25 and M1.3: `Ai` = custom never written; a wrong kind is kept; exactly 76 names.
#[test]
fn t25_ai_custom_and_kept_values() {
    let mut vals: Vec<(String, String, i64)> = SETTINGS
        .iter()
        .map(|(n, _, d)| ((*n).into(), (*d).into(), 0))
        .collect();
    vals[1].1 = "\"yes\"".into(); // Bounce of a wrong kind
    vals.push(("Unknown".into(), "1".into(), 0));
    let r = write_settings(&vals);
    let l = Local {
        settings: settings_local(&[("Ai", "\"custom\"")]),
        ..Local::default()
    };
    let mut st = State::default();
    let rm = Remote {
        settings: opened_settings(&r),
        ..remote_none()
    };
    for _ in 0..5 {
        let o = merge(&l, &st, &rm, &round(T0));
        let w = o.writes.iter().find(|w| w.0 == "settings");
        assert!(w.is_none(), "section rewritten: {w:?}");
        assert!(o.settings_changed.is_empty());
        st = o.state;
    }
    assert_eq!(
        file::get(&st.settings_values, "Ai").map(String::as_str),
        Some("\"custom\"")
    );
    // No Ai in the account: "custom" goes with stamp 0; Messages/Beam keep the account names; 76 names written.
    let o = merge(&l, &State::default(), &remote_none(), &round(T0));
    let text = &o.writes.iter().find(|w| w.0 == "settings").unwrap().1;
    assert!(
        text.contains("\"Ai\":\"custom\"")
            && text.contains("\"Messages\":true")
            && text.contains("\"Beam\":true")
    );
    let Read::Opened(s) = read_settings(text.as_bytes()) else {
        panic!()
    };
    assert_eq!(s.values.len(), 76);
    assert_eq!(s.stamp("Ai"), 0);
    assert_eq!(
        (file_name("Messages"), file_name("Beam")),
        ("TeamsMessages", "AirDrop")
    );
    assert_eq!(
        (
            account_name("TeamsMessages"),
            account_name("AirDrop"),
            account_name("Messages")
        ),
        (Some("Messages"), Some("Beam"), None)
    );
}

/// T28: a held setting is neither uploaded nor overwritten; raw texts stay byte-identical (W2).
#[test]
fn held_and_raw_texts() {
    let raw = "{\"Values\":{\"Bounce\":false,\"BounceLevel\":1.50},\"Stamps\":{\"Bounce\":9,\"BounceLevel\":9}}";
    let mut l = Local {
        settings: settings_local(&[]),
        ..Local::default()
    };
    l.settings
        .iter_mut()
        .find(|s| s.name == "Bounce")
        .unwrap()
        .held = true;
    let o = merge(
        &l,
        &State::default(),
        &Remote {
            settings: opened_settings(raw),
            ..remote_none()
        },
        &round(T0),
    );
    assert!(o.held);
    assert!(!o.settings_changed.iter().any(|c| c.0 == "Bounce"));
    let w = &o.writes.iter().find(|w| w.0 == "settings").unwrap().1;
    assert!(
        w.starts_with("{\"Values\":{\"Bounce\":false,\"BounceLevel\":1.50,"),
        "{w}"
    );
    // Missing in the account: the settings section is not written this round.
    let o = merge(&l, &State::default(), &remote_none(), &round(T0));
    assert!(!o.writes.iter().any(|w| w.0 == "settings"));
}

/// T13: profile rules.
#[test]
fn t13_profile() {
    let pic_bad = ProfileSection {
        profile: Profile {
            name: Some("Ana".into()),
            picture: Some("AAAA".into()),
            ..Profile::default()
        },
        stamp: 10,
    };
    let l = Local {
        profile: Profile {
            name: Some("Old".into()),
            ..Profile::default()
        },
        ..Local::default()
    };
    let st = State {
        profile_hash: Some(l.profile.hash()),
        profile_stamp: 5,
        ..State::default()
    };
    let o = merge(
        &l,
        &st,
        &Remote {
            profile: Read::Opened(pic_bad),
            ..remote_none()
        },
        &round(T0),
    );
    assert_eq!(
        o.profile,
        Some(Profile {
            name: Some("Ana".into()),
            ..Profile::default()
        })
    );
    assert!(!o.writes.iter().any(|w| w.0 == "profile"));
    // Same after cleaning: nothing written, the account's stamp taken.
    let same = ProfileSection {
        profile: l.profile.clone(),
        stamp: 99,
    };
    let o = merge(
        &l,
        &st,
        &Remote {
            profile: Read::Opened(same),
            ..remote_none()
        },
        &round(T0),
    );
    assert_eq!(
        (
            o.profile.clone(),
            o.state.profile_stamp,
            o.writes.iter().any(|w| w.0 == "profile")
        ),
        (None, 99, false)
    );
    // First sync, empty account profile: local goes up with stamp + 1.
    let empty = ProfileSection {
        profile: Profile::default(),
        stamp: 40,
    };
    let o = merge(
        &l,
        &State::default(),
        &Remote {
            profile: Read::Opened(empty),
            ..remote_none()
        },
        &round(T0),
    );
    assert!(
        o.writes
            .iter()
            .any(|w| w.0 == "profile" && w.1.ends_with("\"Stamp\":41}"))
    );
}

/// T14: 40/70 and 300/500, streak days, `2569-12-21` not rewritten.
#[test]
fn t14_trophies() {
    let l = Local {
        trophies: Trophies {
            counters: vec![("Songs".into(), 40)],
            unlocked: vec![("FirstSong".into(), 500)],
            streak_day: Some("2026-12-30".into()),
        },
        ..Local::default()
    };
    let r = Trophies {
        counters: vec![("Songs".into(), 70)],
        unlocked: vec![("FirstSong".into(), 300)],
        streak_day: Some("2569-12-21".into()),
    };
    let rm = Remote {
        trophies: Read::Opened(r.clone()),
        ..remote_none()
    };
    let o = merge(&l, &State::default(), &rm, &round(T0));
    assert_eq!(o.trophies.counters, vec![("Songs".into(), 70)]);
    assert_eq!(o.trophies.unlocked, vec![("FirstSong".into(), 300)]);
    assert_eq!(o.trophies.streak_day.as_deref(), Some("2026-12-30"));
    assert!(
        !o.writes.iter().any(|w| w.0 == "achievements"),
        "an unusable later day alone is no write"
    );
    assert!(!is_day("2026-02-29") && is_day("2024-02-29"));
}

fn friend(key: &str, name: &str) -> LocalFriend {
    LocalFriend {
        key: key.into(),
        topic: "abc".into(),
        name: name.into(),
        server: None,
        picture: None,
        status: None,
        color: None,
    }
}

/// T15: ACC-015 — added elsewhere arrives; removed elsewhere goes; removed here stays removed, with a clock a day ahead.
#[test]
fn t15_friends() {
    let day = 86_400_000;
    // Computer A adds Lena (first sync, empty account).
    let a = Local {
        friends: vec![friend(KEY_A, "Lena")],
        ..Local::default()
    };
    let oa = merge(&a, &State::default(), &remote_none(), &round(T0 + day));
    let acc = oa
        .writes
        .iter()
        .find(|w| w.0 == "friends")
        .unwrap()
        .1
        .clone();
    // Computer B joins: Lena arrives.
    let rb = Remote {
        friends: read_friends(acc.as_bytes(), &server_ok),
        ..remote_none()
    };
    let ob = merge(&Local::default(), &State::default(), &rb, &round(T0));
    assert_eq!(ob.added, vec![KEY_A.to_owned()]);
    // B removes Lena; A sees her go though A's clock is a day ahead.
    let b_after = Local {
        stamps: vec![(format!("friend-removed:{KEY_A}"), T0 + 10)],
        ..Local::default()
    };
    let ob2 = merge(&b_after, &ob.state, &rb, &round(T0 + 10));
    let acc2 = ob2
        .writes
        .iter()
        .find(|w| w.0 == "friends")
        .unwrap()
        .1
        .clone();
    let ra = Remote {
        friends: read_friends(acc2.as_bytes(), &server_ok),
        ..remote_none()
    };
    let oa2 = merge(&a, &oa.state, &ra, &round(T0 + day));
    assert_eq!(oa2.removed, vec![KEY_A.to_owned()]);
    assert_eq!(oa2.friends, Some(vec![]));
    // A blocked key in the account is neither added nor removed.
    let blocked = Local {
        blocked: vec![KEY_A.into()],
        ..Local::default()
    };
    let ob3 = merge(&blocked, &State::default(), &rb, &round(T0));
    assert!(ob3.added.is_empty() && !ob3.state.friends_known.contains(&KEY_A.to_owned()));
    // A friend with a damaged key stays here and in no section.
    let odd = Local {
        friends: vec![friend("nonsense", "X")],
        ..Local::default()
    };
    let o = merge(&odd, &State::default(), &rb, &round(T0));
    assert!(
        o.friends
            .as_ref()
            .unwrap()
            .iter()
            .any(|f| f.key == "nonsense")
    );
    assert!(!o.writes.iter().any(|w| w.1.contains("nonsense")));
    // Skipped friends: nothing merged, state carried.
    let st = oa.state.clone();
    let o = merge(
        &a,
        &st,
        &ra,
        &Round {
            skip_friends: true,
            ..round(T0)
        },
    );
    assert_eq!(o.state.friends_known, st.friends_known);
    assert!(!o.writes.iter().any(|w| w.0 == "friends"));
}

/// T28: a removed picture of a marked card stays removed; an unmarked card is filled.
#[test]
fn friend_cards() {
    let mut acc_f = friend(KEY_A, "Lena");
    acc_f.picture = Some("R0lGODlhAgADAA==".into());
    let a = Local {
        friends: vec![acc_f],
        ..Local::default()
    };
    let acc = merge(&a, &State::default(), &remote_none(), &round(T0))
        .writes
        .into_iter()
        .find(|w| w.0 == "friends")
        .unwrap()
        .1;
    let rm = Remote {
        friends: read_friends(acc.as_bytes(), &server_ok),
        ..remote_none()
    };
    let st = State {
        friends_known: vec![KEY_A.into()],
        friends_added: vec![(KEY_A.into(), T0)],
        ..State::default()
    };
    let b = Local {
        friends: vec![friend(KEY_A, "Lena")],
        ..Local::default()
    };
    let o = merge(&b, &st, &rm, &round(T0));
    assert_eq!(o.updated, vec![KEY_A.to_owned()]);
    let marked = Local {
        stamps: vec![(format!("friend-card:{KEY_A}"), T0 + 1)],
        ..b
    };
    let o = merge(&marked, &st, &rm, &round(T0 + 1));
    assert!(o.updated.is_empty());
    let w = &o.writes.iter().find(|w| w.0 == "friends").unwrap().1;
    assert!(w.contains("\"Picture\":null"), "{w}");
}

/// T16: identity decisions.
#[test]
fn t16_identity() {
    let loaded = |fp: &str| LocalIdentity::Loaded {
        fingerprint: fp.into(),
        server_refused: false,
    };
    let acc = RemoteIdentity::Opened {
        fingerprint: "B".into(),
        inbox: "wnf-b".into(),
        server_refused: false,
    };
    assert_eq!(
        decide(&loaded("A"), &acc, None, false, Question::None),
        (Decision::Take, 7)
    );
    assert_eq!(
        decide(&loaded("A"), &acc, Some("A"), true, Question::None),
        (Decision::Take, 6)
    );
    assert_eq!(
        decide(&loaded("A"), &acc, None, true, Question::None),
        (Decision::Ask, 10)
    );
    assert_eq!(
        decide(
            &loaded("A"),
            &acc,
            None,
            true,
            Question::Answered(CodeAnswer::Keep)
        ),
        (Decision::Upload, 8)
    );
    assert_eq!(
        decide(
            &loaded("A"),
            &acc,
            None,
            true,
            Question::Answered(CodeAnswer::Account)
        ),
        (Decision::Take, 8)
    );
    let un = LocalIdentity::Unopenable {
        inbox: Some("wnf-b".into()),
        blocks: false,
    };
    assert_eq!(
        decide(&un, &acc, None, true, Question::None),
        (Decision::Take, 4)
    );
    assert_eq!(
        decide(
            &loaded("A"),
            &RemoteIdentity::Missing,
            None,
            true,
            Question::None
        ),
        (Decision::Upload, 2)
    );
    assert_eq!(
        decide(&LocalIdentity::Waiting, &acc, None, true, Question::None).0,
        Decision::Wait
    );
    let refused = RemoteIdentity::Opened {
        fingerprint: "A".into(),
        inbox: "x".into(),
        server_refused: true,
    };
    assert_eq!(
        decide(&loaded("A"), &refused, None, true, Question::None),
        (Decision::Upload, 3)
    );
    assert!(clears_question(7) && !clears_question(10) && !clears_question(8));
}

// ---------------------------------------------------------------- two computers against the fake

/// One computer: its local values and memory, syncing through the fake with sealing (S3 to S8 without the core).
struct Computer {
    local: Local,
    state: State,
    now: i64,
}

const UID: &str = "FAKEUID0001";

fn data_key() -> Secret<32> {
    Secret::from_bytes([7; 32])
}

impl Computer {
    fn fetch(&self, fake: &mut Fake) -> Vec<(Option<String>, Option<Vec<u8>>)> {
        ["friends", "profile", "settings", "achievements"]
            .iter()
            .map(|s| {
                let r = wire::read_doc(&wire::section_path(UID, s), &format!("T-{UID}")).unwrap();
                match fake.call(&r, |a| wire::read_document(a, "data")).unwrap() {
                    Doc::None => (None, None),
                    Doc::Found { text, update_time } => (
                        Some(update_time),
                        text.map(|t| {
                            section_open(&data_key(), UID, s, &t)
                                .unwrap()
                                .expose()
                                .to_vec()
                        }),
                    ),
                }
            })
            .collect()
    }

    /// One sync of up to 4 rounds; true when it ended without collision.
    fn sync(&mut self, fake: &mut Fake) -> bool {
        for _ in 0..4 {
            let f = self.fetch(fake);
            let rd = |i: usize| f[i].1.clone();
            let remote = Remote {
                friends: rd(0).map_or(Read::Missing, |b| read_friends(&b, &server_ok)),
                profile: rd(1).map_or(Read::Missing, |b| read_profile(&b)),
                settings: rd(2).map_or(Read::Missing, |b| read_settings(&b)),
                trophies: rd(3).map_or(Read::Missing, |b| read_trophies(&b)),
            };
            let o = merge(&self.local, &self.state, &remote, &round(self.now));
            for (n, v) in &o.settings_changed {
                self.local
                    .settings
                    .iter_mut()
                    .find(|s| s.name == *n)
                    .unwrap()
                    .text = v.clone();
            }
            if let Some(p) = o.profile.clone() {
                self.local.profile = p;
            }
            if let Some(fr) = o.friends.clone() {
                self.local.friends = fr;
            }
            self.local.trophies = o.trophies.clone();
            self.state = o.state.clone();
            let mut collided = false;
            for (s, plain) in &o.writes {
                let i = ["friends", "profile", "settings", "achievements"]
                    .iter()
                    .position(|x| x == s)
                    .unwrap();
                let sealed = section_seal(&data_key(), UID, s, plain.as_bytes()).unwrap();
                let r = wire::write_doc(
                    &wire::section_path(UID, s),
                    &format!("T-{UID}"),
                    "data",
                    &sealed,
                    f[i].0.as_deref(),
                )
                .unwrap();
                match fake.call(&r, |a| wire::read_confirmed(a, false)) {
                    Ok(()) => {}
                    Err(e) if wire::is_collision(&e) => {
                        collided = true;
                        break;
                    }
                    Err(e) => panic!("{e:?}"),
                }
            }
            if !collided {
                // SyncStamps pruned for sections merged in this round (all written or none needed).
                let read: Vec<(String, i64)> =
                    o.read_stamps.iter().map(|r| (r.1.clone(), r.2)).collect();
                self.local.stamps.retain(|s| !read.contains(s));
                return true;
            }
        }
        false
    }

    fn set(&mut self, name: &str, text: &str) {
        self.local
            .settings
            .iter_mut()
            .find(|s| s.name == name)
            .unwrap()
            .text = text.into();
        stamp_change(
            &mut self.local.stamps,
            &self.state,
            &format!("setting:{name}"),
            self.now,
        );
    }
}

fn computer(now: i64) -> Computer {
    Computer {
        local: Local {
            settings: settings_local(&[]),
            ..Local::default()
        },
        state: State::default(),
        now,
    }
}

/// T10 and the property test: random interleavings of two computers end equal; no section grows without change;
/// every sealed text passes the rules of section 6 in the fake (T26).
#[test]
fn t10_two_computers_converge() {
    let mut seed: u64 = 0x2545F4914F6CDD1D;
    let mut rnd = |n: u64| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed % n
    };
    for _case in 0..20 {
        let mut fake = Fake::default();
        let mut c = [computer(T0), computer(T0 + 86_400_000)];
        let names = ["ClockStyle", "Bounce", "SearchEngine", "QuietFrom"];
        for step in 0..20 {
            let who = rnd(2) as usize;
            match rnd(4) {
                0 => {
                    let n = names[rnd(4) as usize];
                    let v = match n {
                        "Bounce" => if rnd(2) == 0 { "true" } else { "false" }.to_owned(),
                        _ => format!("\"v{}\"", rnd(5)),
                    };
                    c[who].set(n, &v);
                }
                1 => {
                    let k = [KEY_A, KEY_B][rnd(2) as usize];
                    let now = c[who].now;
                    let st = c[who].state.clone();
                    if c[who].local.friends.iter().any(|f| f.key == k) {
                        c[who].local.friends.retain(|f| f.key != k);
                        stamp_change(
                            &mut c[who].local.stamps,
                            &st,
                            &format!("friend-removed:{k}"),
                            now,
                        );
                    } else {
                        c[who].local.friends.push(friend(k, "F"));
                        stamp_change(
                            &mut c[who].local.stamps,
                            &st,
                            &format!("friend-added:{k}"),
                            now,
                        );
                    }
                }
                _ => {
                    assert!(c[who].sync(&mut fake), "four collisions at step {step}");
                }
            }
            c[0].now += 1000;
            c[1].now += 1000;
        }
        for _ in 0..3 {
            assert!(c[0].sync(&mut fake) && c[1].sync(&mut fake));
        }
        assert_eq!(c[0].local.settings, c[1].local.settings);
        let keys = |x: &Computer| {
            let mut k: Vec<String> = x.local.friends.iter().map(|f| f.key.clone()).collect();
            k.sort();
            k
        };
        assert_eq!(keys(&c[0]), keys(&c[1]));
        // A sync with nothing changed writes nothing.
        let before = fake.docs.clone();
        assert!(c[0].sync(&mut fake) && c[1].sync(&mut fake));
        assert_eq!(fake.docs, before);
        for d in fake.docs.values() {
            assert!(
                wire::sealed_ok(Some("settings"), &d.text)
                    || wire::sealed_ok(Some("friends"), &d.text)
            );
        }
    }
}

/// T20: what never goes into the account.
#[test]
fn t20_nothing_private_in_sections() {
    let o = merge(
        &Local {
            settings: settings_local(&[]),
            ..Local::default()
        },
        &State::default(),
        &remote_none(),
        &round(T0),
    );
    let all: String = o.writes.iter().map(|w| w.1.clone()).collect();
    for n in [
        "TotpEntries",
        "NoteText",
        "ReminderList",
        "Shelf",
        "WeatherPlace",
        "AiPath",
        "GifSearchKey",
        "BlockedKeys",
        "DeviceId",
    ] {
        assert!(!all.contains(n), "{n}");
    }
}

/// The fake's rules: a stored vault is not replaced; a second create is refused; a foreign uid is refused.
#[test]
fn fake_rules() {
    let mut fake = Fake::default();
    let up = wire::sign_in(true, "", "test@example.com", "secret");
    let s = fake.call(&up, wire::read_session).unwrap();
    let vk = Secret::from_bytes([1; 32]);
    let v = holm_crypto::vault_seal(&vk, &s.uid, &data_key()).unwrap();
    let w = wire::write_doc(&wire::vault_path(&s.uid), &s.id_token, "vault", &v, None).unwrap();
    assert_eq!(fake.call(&w, |a| wire::read_confirmed(a, false)), Ok(()));
    let e = fake
        .call(&w, |a| wire::read_confirmed(a, false))
        .unwrap_err();
    assert!(wire::is_collision(&e));
    assert_eq!(
        fake.call(&up, wire::read_session).unwrap_err(),
        Error::Code("EMAIL_EXISTS".into())
    );
    let other = wire::read_doc(&wire::vault_path("OTHER"), &s.id_token).unwrap();
    assert_eq!(
        fake.call(&other, |a| wire::read_document(a, "vault"))
            .unwrap_err(),
        Error::Code("PERMISSION_DENIED".into())
    );
    assert!(
        fake.log
            .iter()
            .all(|r| !r.body.as_deref().unwrap_or("").contains("Correct horse"))
    );
    fake.offline = true;
    assert_eq!(
        fake.call(&up, wire::read_session).unwrap_err(),
        Error::Offline
    );
    assert_eq!(
        Error::Offline.text(),
        "Couldn't reach the Holm account service. Check the internet connection."
    );
}

#[test]
fn stamp_change_raises() {
    let st = State {
        settings_stamps: vec![("Bounce".into(), 100)],
        ..State::default()
    };
    let mut s = Vec::new();
    stamp_change(&mut s, &st, "setting:Bounce", 5);
    assert_eq!(s, vec![("setting:Bounce".to_owned(), 101)]);
    stamp_change(&mut s, &st, "setting:Bounce", 500);
    assert_eq!(s[0].1, 500);
    let _ = section::kind_of("Bounce");
}

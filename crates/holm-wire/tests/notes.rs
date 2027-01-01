//! Vectors of `formats-notes.md` section 7 and of `formats-identity.md` 6.5 (friend codes).

use holm_base::base64;
use holm_crypto::{Identity, KeyText, Suite, seal_note};
use holm_wire::code;
use holm_wire::group::{self, GroupList, Member, Pending};
use holm_wire::note::{self, Body, Kind, Note};

const D_A: &str = "8c79571e3614178b847d0efd939967e5676aace497f675ce26eba30f73582567";
const D_B: &str = "c97fa0295d0c300484e4f8f281e5c6f7bf007e0ba817a514946c3b3d58b9ad60";
const KEY_A: &str = "MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAEVtxLOuqW7V9elCLImX1GvnSHoe6aeEVkvzYK6sVFqeqe-2xjwNLnXx9UnKgUUYLF4pfcFKHkHTZfTR0hjoM1tQ";
const KEY_B: &str = "MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAEFsJKwAEz0F1yHLivRKOq8eXdGBNaH71PSaRAYV43nl_gSaz3ukFTRLbaX6XrIN4WDfONtGbiPM5KwYThKxiIEQ";
const INBOX_A: &str = "wnf-w5ldl65a5wszbikvrhuwqfsoly";
const INBOX_B: &str = "wnf-pid7whbfy3q43onp4fssuvfqbe";
const ID: &str = "0f8fad5bd9cb469fa16570867728950e";
const GROUP: &str = "5d8e3c1a9b2f4e6a8c7d0b1e2f3a4b5c";
const T: i64 = 1798358400;
const RELAY: &str = "https://relay.holmnotch.ch";

const V1_JSON: &str = r#"{"K":"chat","F":"Ann","T":1798358400,"S":null,"C":null,"R":null,"A":null,"U":null,"O":null,"P":null,"M":"SGkg8J+Riw==","I":"0f8fad5bd9cb469fa16570867728950e","Y":null,"V":null,"W":null,"Z":null,"Q":null,"G":null,"X":null,"D":null,"N":null,"H":null,"J":"AAECAwQFBgcICQoL","B":"holm","E":null}"#;
const V1: &str = "wnf1 MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAEVtxLOuqW7V9elCLImX1GvnSHoe6aeEVkvzYK6sVFqeqe-2xjwNLnXx9UnKgUUYLF4pfcFKHkHTZfTR0hjoM1tQ EBESExQVFhcYGRobvLK6_8ZsSQmaYdFICru1Xz7DsqYzSys5SVTBpcrOM2X91u2pKjw9ACui7ijZho8BChdiI-F0MtOvoSdZzWzGKr31m2ZUc9ues1A2mdJ0KnS3IdZHZpdQs_0DShsOSK8wCPZD76fCXMq1YvSMjRIpsYfhTYiujEzChLnhQDznW_beHW74UHDZcrirhz4qufFcwjrcv08K0E3XCtFs62h8-Q3RED6bhQ1TUPzUT74eaULCkVbN4zx82iiSxaEO7laPI5biQA3nUG3So-gsLPLJjJhX_Yqa4EG3l2QvY2EK28IWEAdXDNNPHNezWXyWVM5ybXsfxUG2za8pAB5UvCLpalhVz1qtwPezaWkCOUQSr7HnjXGcw0FIQEutM2nhljfNsxsXVyy5_hyCzKNmh5PZH3NlNg";
const V2: &str = "wnf1 MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAEVtxLOuqW7V9elCLImX1GvnSHoe6aeEVkvzYK6sVFqeqe-2xjwNLnXx9UnKgUUYLF4pfcFKHkHTZfTR0hjoM1tQ EBESExQVFhcYGRobmRZlkcAIGn1QhSH7ltG-4z7DsqYzSys5SVTBpcrOM2X91u2pKjw9ACui7ijZho8BChdiI-F0MtOvoSdZzWzGKr31m2ZUc9ues1A2mdJ0KnS3IdZHZpdQs_0DShsOSK8wCPZD76fCXMq1YvSMjRIpsYfhTYiujEzChLnhQDznW_beHW74UHDZcrirhz4qufFcwjrcv08K0E3XCtFs62h8-Q3RED6bhQ1TUPzUT74eaULCkVbN4zx82iiSxaEO7laPI5biQA3nUG3So-gsLPLJjJhX_Yqa4EG3l2QvY2EK28IWEAdXDNNPHNezWXyWVM5ybXsfxUG2za8pAB5UvCLpalhVz1qtwPezaWkCOQgmgpiI7kTvvyFHTG6DQCqP8TnVn0xBGTk";
const V3_PART: &str = r#"{"id":"5d8e3c1a9b2f4e6a8c7d0b1e2f3a4b5c","n":"Trip ✈","v":1,"p":0,"q":1,"m":[{"k":"MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAEVtxLOuqW7V9elCLImX1GvnSHoe6aeEVkvzYK6sVFqeqe-2xjwNLnXx9UnKgUUYLF4pfcFKHkHTZfTR0hjoM1tQ","n":"Ann","t":"wnf-w5ldl65a5wszbikvrhuwqfsoly","s":"https://relay.holmnotch.ch"},{"k":"MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAEFsJKwAEz0F1yHLivRKOq8eXdGBNaH71PSaRAYV43nl_gSaz3ukFTRLbaX6XrIN4WDfONtGbiPM5KwYThKxiIEQ","n":"Ben","t":"wnf-pid7whbfy3q43onp4fssuvfqbe","s":"https://relay.holmnotch.ch"}]}"#;

fn hex(s: &str) -> Vec<u8> {
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
        .collect()
}
/// The 67-byte PKCS#8 shape (no parameters, no public key) around a test scalar.
fn identity(d: &str, inbox: &str) -> Identity {
    let head = hex("3041020100301306072a8648ce3d020106082a8648ce3d030107042730250201010420");
    Identity::from_pkcs8(&[head, hex(d)].concat(), inbox).unwrap()
}
fn ann() -> Identity {
    identity(D_A, INBOX_A)
}
fn ben() -> Identity {
    identity(D_B, INBOX_B)
}
fn key(k: &str) -> KeyText {
    KeyText::parse(k).unwrap()
}
fn https_only(s: &str) -> bool {
    s.starts_with("https://")
}
/// A note from Ann to Ben around `json` (or Ann to Ann when `own`), opened by the receiver.
fn open_json(json: &str, own: bool) -> Option<Body> {
    let (to, inbox, reader) = if own {
        (KEY_A, INBOX_A, ann())
    } else {
        (KEY_B, INBOX_B, ben())
    };
    let outer = seal_note(Suite::Suite1, &ann(), &key(to), inbox, json.as_bytes()).unwrap();
    note::open(&reader, &outer, &https_only).map(|o| o.body)
}
fn ann_code() -> String {
    let json = format!(r#"{{"n":"Ann","t":"{INBOX_A}","k":"{KEY_A}","s":"{RELAY}"}}"#);
    format!("WNF1.{}", base64::encode_url(json.as_bytes()))
}

#[test]
fn v1_plain_json_is_written_exactly() {
    let n = Note {
        k: Kind::Chat,
        f: "Ann".into(),
        t: T,
        m: Some(note::b64("Hi 👋")),
        i: Some(ID.into()),
        j: Some("AAECAwQFBgcICQoL".into()),
        b: Some("holm".into()),
        ..Note::default()
    };
    assert_eq!(n.to_json(), V1_JSON);
}

#[test]
fn v1_and_v2_open_with_their_replay_ids() {
    let o = note::open(&ben(), V1, &https_only).unwrap();
    assert_eq!(o.sender.as_str(), KEY_A);
    assert_eq!(o.body.kind, Kind::Chat);
    assert_eq!(o.body.text.as_deref(), Some("Hi 👋"));
    assert_eq!(o.body.id.as_deref(), Some(ID));
    assert_eq!(o.body.time, T);
    assert_eq!(o.replay_id, "n:AAECAwQFBgcICQoL");
    let o2 = note::open(&ben(), V2, &https_only).unwrap();
    assert_eq!(o2.body.text.as_deref(), Some("Hi 👋"));
    assert_eq!(
        o2.replay_id,
        "h:OuW7UGgybuBXByO5p3bC38VHbufEy6ybAppsHzyeeuk"
    );
    // P1: V2's sealed part leaves a remainder of 3, so one `=` is its padding; `==` cannot be read by
    // basics 6.4 (docs/findings-pkg-2-1.md, point 10).
    let p1 = note::open(&ben(), &format!("{V2}="), &https_only).unwrap();
    assert_eq!(p1.replay_id, o2.replay_id);
    assert!(note::open(&ben(), &format!("{V2}=="), &https_only).is_none());
}

#[test]
fn sealing_round_trip_and_fresh_nonce() {
    let mut n = Note::new(Kind::Chat, "Ann", T).unwrap();
    n.m = Some(note::b64("Hi 👋"));
    n.i = Some(ID.into());
    let a = note::seal(&n, &ann(), &key(KEY_B), INBOX_B).unwrap();
    let b = note::seal(&n, &ann(), &key(KEY_B), INBOX_B).unwrap();
    assert_ne!(a, b);
    let o = note::open(&ben(), &a, &https_only).unwrap();
    assert_eq!(o.body.text.as_deref(), Some("Hi 👋"));
    assert_eq!(o.replay_id, format!("n:{}", n.j.unwrap()));
    assert_eq!(n.b.as_deref(), Some("holm"));
}

#[test]
fn refusals_r1_to_r12() {
    // R1: Ben's key but Ann's inbox name as associated data.
    assert!(note::open(&identity(D_B, INBOX_A), V1, &https_only).is_none());
    assert!(note::open(&ben(), &format!("{V1} x"), &https_only).is_none()); // R2
    let r = |j: &str| open_json(j, false);
    assert!(r(r#"{"K":"chat","F":"Ann","T":1798358400,"M":"SGkg8J+Riw==","I":"0f8fad5bd9cb469fa16570867728950e","B":"x"}"#).is_none());
    assert!(note::open(&ben(), &format!("{V1}=="), &https_only).is_some()); // R4
    assert!(r(r#"{"K":"chat","F":"Ann","T":1798358400,"M":"SGkg8J+Riw==","I":"0f8fad5b-d9cb-469f-a165-70867728950e"}"#).is_none());
    let r6 = r(r#"{"K":"chat","F":"Ann","T":1798358400,"M":"SGkg8J+Riw==","I":"0F8FAD5BD9CB469FA16570867728950E"}"#).unwrap();
    assert_eq!(r6.id.as_deref(), Some("0F8FAD5BD9CB469FA16570867728950E"));
    assert!(r(r#"{"K":"chat","F":"Ann","T":"1798358400","M":"SGkg8J+Riw==","I":"0f8fad5bd9cb469fa16570867728950e"}"#).is_none());
    assert!(r(r#"{"K":"chat","F":"Ann","T":1798358400,"M":"SGkg8J+Riw","I":"0f8fad5bd9cb469fa16570867728950e"}"#).is_none());
    assert!(r(r#"{"K":"files","F":"Ann","T":1798358400,"S":"AAECAwQFBgcICQoLDA0O"}"#).is_none());
    let r10 =
        r(r#"{"K":"files","F":"Ann","T":1798358400,"S":"AAECAwQFBgcICQoLDA0ODw=="}"#).unwrap();
    assert_eq!(r10.secret, Some(core::array::from_fn(|i| i as u8)));
    assert!(r(r#"{"k":"chat","F":"Ann","T":1798358400}"#).is_none());
    assert!(r(r#"{"K":"poke","F":"Ann","T":1798358400}"#).is_none());
}

#[test]
fn refusals_r13_to_r22() {
    let long = format!("{V1}{}", "A".repeat(4097 - V1.len()));
    assert!(note::open(&ben(), &long, &https_only).is_none()); // R13
    let r14 = format!("wnf1 {KEY_A} {}", base64::encode_url(&[7u8; 29]));
    assert!(note::open(&ben(), &r14, &https_only).is_none());
    let r = |j: String| open_json(&j, false);
    assert!(
        r(format!(
            r#"{{"K":"response","F":"Ann","T":{T},"R":"{ID}","A":true,"C":"x"}}"#
        ))
        .is_none()
    );
    assert!(
        r(format!(
            r#"{{"K":"device","F":"Ann","T":{T},"D":"{}1","Y":"phone"}}"#,
            "0".repeat(31)
        ))
        .is_none()
    );
    assert!(
        r(format!(
            r#"{{"K":"chat","F":"Ann","T":{T},"M":"{}","I":"{ID}"}}"#,
            "A".repeat(2001)
        ))
        .is_none()
    );
    assert!(
        r(format!(
            r#"{{"K":"chat","F":"Ann","T":{T},"M":"{}","I":"{ID}"}}"#,
            note::b64(&format!("a{}b", "\n".repeat(41)))
        ))
        .is_none()
    );
    assert!(
        r(format!(
            r#"{{"K":"react","F":"Ann","T":{T},"M":"{}","I":"{ID}"}}"#,
            note::b64("👍👍")
        ))
        .is_none()
    );
    let r20 = base64::encode(&[b'{'; 1601]);
    assert!(
        r(format!(
            r#"{{"K":"group-invite","F":"Ann","T":{T},"M":"{r20}","E":"{GROUP}"}}"#
        ))
        .is_none()
    );
    let q17 = V3_PART.replace(r#""q":1"#, r#""q":17"#);
    let b = r(format!(
        r#"{{"K":"group-invite","F":"Ann","T":{T},"M":"{}","E":"{GROUP}"}}"#,
        base64::encode(q17.as_bytes())
    ))
    .unwrap();
    assert!(group::read_part(&b.part.unwrap(), GROUP, &https_only).is_none()); // R21
    let b = r(format!(
        r#"{{"K":"group-invite","F":"Ann","T":{T},"M":"{}","E":"{}"}}"#,
        base64::encode(V3_PART.as_bytes()),
        GROUP.to_uppercase()
    ))
    .unwrap();
    assert!(
        group::read_part(&b.part.clone().unwrap(), &GROUP.to_uppercase(), &https_only).is_none()
    ); // R22
}

#[test]
fn json_faults_refuse_the_note() {
    let r = |j: &str| open_json(j, false);
    assert!(r("null").is_none());
    assert!(r("[]").is_none());
    assert!(
        r(&format!(
            "\u{FEFF}{{\"K\":\"wave\",\"F\":\"Ann\",\"T\":{T}}}"
        ))
        .is_none()
    ); // byte order mark
    assert!(r(&format!(r#"{{"K":"wave","F":"Ann","T":{T},"A":1}}"#)).is_none()); // A as a number
    assert!(r(&format!(r#"{{"K":"wave","F":"Ann","T":{T},"U":5}}"#)).is_none()); // unused member of wrong type
    assert_eq!(r(r#"{"K":"wave","F":"Ann"}"#).unwrap().time, 0); // T missing gives 0
    assert!(!note::in_window(0, T));
}

#[test]
fn one_note_per_kind_opens() {
    let own_d = format!("{}1", "0".repeat(31));
    let own_n = format!("{}2", "0".repeat(31));
    let code = ann_code();
    let base = |k: Kind| Note {
        k,
        f: "Ann".into(),
        t: T,
        j: Some("AAECAwQFBgcICQoL".into()),
        b: Some("holm".into()),
        ..Note::default()
    };
    let open = |n: &Note, own: bool| {
        open_json(&n.to_json(), own).unwrap_or_else(|| panic!("{:?} own={own}", n.k))
    };
    let secret = Some(base64::encode(&(0..16).collect::<Vec<u8>>()));
    for k in [Kind::Files, Kind::Stream, Kind::VideoCall] {
        let b = open(
            &Note {
                s: secret.clone(),
                ..base(k)
            },
            false,
        );
        assert_eq!(b.secret.unwrap()[15], 15);
    }
    let b = open(
        &Note {
            s: secret.clone(),
            d: Some(own_d.clone()),
            n: Some(own_n.clone()),
            f: "ANN-PC".into(),
            ..base(Kind::Files)
        },
        true,
    );
    assert_eq!(
        (b.device.as_deref(), b.for_device.as_deref()),
        (Some(own_d.as_str()), Some(own_n.as_str()))
    );
    let b = open(
        &Note {
            c: Some(code.clone()),
            ..base(Kind::Added)
        },
        false,
    );
    assert_eq!(b.card.unwrap().server.as_deref(), Some(RELAY));
    let rq = Some("1".repeat(32));
    let b = open(
        &Note {
            c: Some(code.clone()),
            r: rq.clone(),
            x: Some("0123456789abcdef0123456789abcdef".into()),
            ..base(Kind::Request)
        },
        false,
    );
    assert_eq!(b.proof.as_deref(), Some("0123456789abcdef0123456789abcdef"));
    open(
        &Note {
            c: Some(code.clone()),
            r: rq.clone(),
            ..base(Kind::CancelRequest)
        },
        false,
    );
    assert_eq!(
        open(
            &Note {
                r: rq.clone(),
                a: Some(true),
                ..base(Kind::Response)
            },
            false
        )
        .accepted,
        Some(true)
    );
    for k in [Kind::Removed, Kind::Wave, Kind::Waiting] {
        open(&base(k), false);
    }
    for k in [Kind::Ping, Kind::Here] {
        let b = open(
            &Note {
                y: Some("music".into()),
                v: Some("Song".into()),
                w: Some("Artist".into()),
                z: Some(T),
                q: Some(3),
                ..base(k)
            },
            false,
        );
        let a = b.activity.unwrap();
        assert_eq!(
            (
                a.kind.as_str(),
                a.title.as_str(),
                a.detail.as_deref(),
                a.start,
                b.count
            ),
            ("music", "Song", Some("Artist"), T, Some(3))
        );
    }
    let pic = base64::encode(&[0xFF, 0xD8, 0xFF, 0xE0, 0, 0, 0, 0, 0]);
    let p = open(
        &Note {
            u: Some("Busy".into()),
            o: Some("#ff8800".into()),
            p: Some(pic),
            ..base(Kind::Profile)
        },
        false,
    )
    .profile
    .unwrap();
    assert_eq!(
        (
            p.name.as_deref(),
            p.status.as_deref(),
            p.colour.as_deref(),
            p.picture.map(|p| p.len())
        ),
        (Some("Ann"), Some("Busy"), Some("#FF8800"), Some(9))
    );
    let msg = Some(note::b64("Hi 👋"));
    let thumbs = Some(note::b64("👍"));
    for (k, m) in [
        (Kind::Chat, &msg),
        (Kind::React, &thumbs),
        (Kind::ChatEdit, &msg),
    ] {
        open(
            &Note {
                m: m.clone(),
                i: Some(ID.into()),
                ..base(k)
            },
            false,
        );
        let b = open(
            &Note {
                m: m.clone(),
                i: Some(ID.into()),
                c: Some(KEY_B.into()),
                d: Some(own_d.clone()),
                f: "ANN-PC".into(),
                ..base(k)
            },
            true,
        );
        assert_eq!(b.c.as_deref(), Some(KEY_B));
    }
    assert_eq!(
        open(
            &Note {
                m: thumbs.clone(),
                i: Some(ID.into()),
                ..base(Kind::React)
            },
            false
        )
        .emoji
        .as_deref(),
        Some("👍")
    );
    assert!(
        open(
            &Note {
                d: Some(own_d.clone()),
                h: Some(true),
                ..base(Kind::Device)
            },
            true
        )
        .question
    );
    let part = Some(base64::encode(V3_PART.as_bytes()));
    for (k, m, i) in [
        (Kind::GroupInvite, &part, None),
        (Kind::GroupChat, &msg, Some(ID)),
        (Kind::GroupReact, &thumbs, Some(ID)),
        (Kind::GroupLeave, &None, None),
        (Kind::GroupChatEdit, &msg, Some(ID)),
    ] {
        for own in [false, true] {
            let b = open(
                &Note {
                    m: m.clone(),
                    i: i.map(Into::into),
                    e: Some(GROUP.into()),
                    d: own.then(|| own_d.clone()),
                    ..base(k)
                },
                own,
            );
            assert_eq!(b.group.as_deref(), Some(GROUP));
        }
    }
}

#[test]
fn gif_flag_and_chat_c_limit() {
    let j = format!(
        r#"{{"K":"chat","F":"Ann","T":{T},"M":"{}","I":"{ID}","G":true,"C":"{}"}}"#,
        note::b64("https://media.giphy.com/a.gif"),
        "x".repeat(201)
    );
    let b = open_json(&j, false).unwrap();
    assert!(b.gif);
    assert_eq!(b.c, None);
}

#[test]
fn added_needs_the_senders_own_code() {
    let j = format!(
        r#"{{"K":"added","F":"Ann","T":{T},"C":"see {}"}}"#,
        ann_code()
    );
    assert!(open_json(&j, false).is_some());
    let bens = format!(
        "WNF1.{}",
        base64::encode_url(format!(r#"{{"n":"Ben","t":"{INBOX_B}","k":"{KEY_B}"}}"#).as_bytes())
    );
    assert!(
        open_json(
            &format!(r#"{{"K":"added","F":"Ann","T":{T},"C":"{bens}"}}"#),
            false
        )
        .is_none()
    );
}

#[test]
fn name_is_cut_at_40_units() {
    let f = format!("{}\u{1F600}", "a".repeat(39));
    let b = open_json(&format!(r#"{{"K":"wave","F":"{f}","T":{T}}}"#), false).unwrap();
    assert_eq!(b.name, format!("{}\u{FFFD}", "a".repeat(39)));
}

#[test]
fn w1_sender_name() {
    assert_eq!(
        note::sender_name(Some(&format!("{}\u{1F600}b", "a".repeat(39))), "PC"),
        "a".repeat(39)
    );
    assert_eq!(note::sender_name(None, " Lena "), "Lena");
    assert_eq!(note::sender_name(Some("  "), ""), "Friend");
}

#[test]
fn w2_here_is_shortened_to_fit() {
    let cluster = format!("a{}", "\u{0301}".repeat(100));
    let mut n = Note::new(Kind::Here, "Ann", T).unwrap();
    n.y = Some("music".into());
    n.v = Some("Song".into());
    n.w = Some(cluster.repeat(80));
    let outer = note::seal(&n, &ann(), &key(KEY_B), INBOX_B).unwrap();
    assert!(outer.len() <= 4096);
    let b = note::open(&ben(), &outer, &https_only).unwrap().body;
    let w = b.activity.unwrap().detail.unwrap();
    assert!(w.len() < cluster.len() * 80 && w.len().is_multiple_of(cluster.len()));
}

#[test]
fn w3_group_list_parts() {
    let m = |k: &str, n: &str, t: &str| Member {
        key: k.into(),
        name: n.into(),
        inbox: t.into(),
        server: Some(RELAY.into()),
    };
    let v3 = GroupList {
        id: GROUP.into(),
        name: "Trip ✈".into(),
        colour: None,
        version: 1,
        members: vec![m(KEY_A, "Ann", INBOX_A), m(KEY_B, "Ben", INBOX_B)],
    };
    assert_eq!(group::write_parts(&v3), vec![V3_PART.to_owned()]);
    assert_eq!(V3_PART.len(), 502);
    let mut w3 = v3.clone();
    w3.members = std::iter::once(m(KEY_A, "Ann", INBOX_A))
        .chain(std::iter::repeat_n(m(KEY_B, "Ben", INBOX_B), 11))
        .collect();
    let parts = group::write_parts(&w3);
    assert!(parts.len() > 1);
    let mut pending: Option<Pending> = None;
    for (p, text) in parts.iter().enumerate() {
        assert!(text.len() <= 1600);
        let part = group::read_part(text.as_bytes(), GROUP, &https_only).unwrap();
        assert_eq!((part.p, part.q), (p as i64, parts.len() as i64));
        match &mut pending {
            None => pending = Some(Pending::new(part, T)),
            Some(x) => x.add(part, T),
        }
    }
    let list = pending.unwrap().complete().unwrap();
    assert_eq!(list.members.len(), 2);
    assert_eq!(list.name, "Trip ✈");
}

#[test]
fn group_part_reading_rules() {
    let read = |s: &str| group::read_part(s.as_bytes(), GROUP, &https_only);
    assert!(read(V3_PART).is_some());
    assert!(read(&format!("\u{FEFF}{V3_PART}")).is_none());
    assert!(read(&V3_PART.replace(r#""v":1,"#, "")).is_none()); // v missing counts as 0
    assert!(read(&V3_PART.replace(r#""p":0,"#, "")).is_some()); // p missing reads as 0
    assert!(read(&V3_PART.replace(r#""p":0"#, r#""p":null"#)).is_none());
    assert!(read(&V3_PART.replace("Trip ✈", " ")).is_none());
    assert!(
        read(&V3_PART.replace(r#""n":"Ann""#, r#""n":"""#))
            .unwrap()
            .members[0]
            .name
            == "Friend"
    );
    let c = read(&V3_PART.replace(r#""v":1"#, r##""c":"#ab12cd","v":1"##)).unwrap();
    assert_eq!(c.colour.as_deref(), Some("#AB12CD"));
    assert!(read(&V3_PART.replace(RELAY, "http://x.example")).is_none());
    // A complete list of one member is ignored.
    let one = V3_PART.replace(
        &format!(r#",{{"k":"{KEY_B}","n":"Ben","t":"{INBOX_B}","s":"{RELAY}"}}"#),
        "",
    );
    assert!(Pending::new(read(&one).unwrap(), T).complete().is_none());
}

#[test]
fn w4_reactions() {
    for ok in [
        "👍",
        "1\u{FE0F}\u{20E3}",
        "\u{2764}\u{FE0F}",
        "\u{1F1E8}\u{1F1ED}",
    ] {
        assert_eq!(note::reaction(ok).as_deref(), Some(ok), "{ok:?}");
    }
    for bad in ["a", "👍👍", "7", "", "\u{1D400}", "!!!!"] {
        assert_eq!(note::reaction(bad), None, "{bad:?}");
    }
    assert_eq!(note::reaction(" 👍 ").as_deref(), Some("👍"));
}

#[test]
fn message_rule() {
    assert_eq!(note::message(" a\r\nb "), Some("a\nb".into()));
    assert_eq!(note::message(&"x".repeat(1501)), None);
    assert_eq!(note::message(&format!("{}b", "a\n".repeat(41))), None);
    assert!(note::message(&format!("{}b", "a\n".repeat(40))).is_some());
    assert_eq!(note::message("\u{200B}"), None);
}

#[test]
fn time_rules() {
    assert!(note::in_window(T - 605_100, T) && note::in_window(T + 300, T));
    assert!(!note::in_window(T - 605_101, T) && !note::in_window(T + 301, T));
    assert_eq!(note::age(T, T - 20, 5), 5);
    assert_eq!(note::age(T, T - 700, 5), 700);
    assert_eq!(note::age(T, T + 50, 5), 0);
    assert_eq!(note::max_age(Kind::Files), Some(45));
    assert_eq!(note::max_age(Kind::Chat), None);
}

// ---- formats-identity.md 6.5: friend codes as notes read them

const F2: &str = "WNF1.eyJuIjoiTGVuYSIsInQiOiJ3bmYtdzVsZGw2NWE1d3N6YmlrdnJodXdxZnNvbHkiLCJrIjoiTUZrd0V3WUhLb1pJemowQ0FRWUlLb1pJemowREFRY0RRZ0FFVnR4TE91cVc3VjllbENMSW1YMUd2blNIb2U2YWVFVmt2ellLNnNWRnFlcWUtMnhqd05Mblh4OVVuS2dVVVlMRjRwZmNGS0hrSFRaZlRSMGhqb00xdFEifQ";
const F1: &str = "WNF1.eyJuIjoiTGVuYSBcdUQ4M0RcdURFMDAgXHUwMDNDeFx1MDAzRSIsInQiOiJ3bmYtdzVsZGw2NWE1d3N6YmlrdnJodXdxZnNvbHkiLCJrIjoiTUZrd0V3WUhLb1pJemowQ0FRWUlLb1pJemowREFRY0RRZ0FFVnR4TE91cVc3VjllbENMSW1YMUd2blNIb2U2YWVFVmt2ellLNnNWRnFlcWUtMnhqd05Mblh4OVVuS2dVVVlMRjRwZmNGS0hrSFRaZlRSMGhqb00xdFEiLCJzIjoiaHR0cHM6Ly9yZWxheS5ob2xtbm90Y2guY2gifQ";

fn as_code(json: &str) -> String {
    format!("WNF1.{}", base64::encode_url(json.as_bytes()))
}
fn f7(extra: &str) -> String {
    as_code(&format!(
        r#"{{"n":"","t":"{INBOX_A}","k":"{KEY_A}"{extra}}}"#
    ))
}

#[test]
fn friend_codes() {
    let read = |t: &str| code::read(t, &https_only);
    let f3 = read(&format!("see {F2}, ok")).unwrap();
    assert_eq!(
        (
            f3.name.as_str(),
            f3.inbox.as_str(),
            f3.key.as_str(),
            f3.server.as_deref()
        ),
        ("Lena", INBOX_A, KEY_A, None)
    );
    let f4 = read(F1).unwrap();
    assert_eq!(
        (f4.name.as_str(), f4.server.as_deref()),
        ("Lena 😀 <x>", Some(RELAY))
    );
    assert!(read(&format!("{F2}x")).is_none()); // F5
    assert!(read(&F2.replace("WNF1.", "wnf1.")).is_none()); // F6
    assert_eq!(read(&f7("")).unwrap().name, "Friend"); // F7
    assert_eq!(
        read(&f7(r#","s":"https://relay.holmnotch.ch/""#))
            .unwrap()
            .server
            .as_deref(),
        Some(RELAY)
    ); // F12
    assert!(read(&f7(r#","s":"http://relay.holmnotch.ch""#)).is_none()); // F8 with the test check
    assert!(
        read(&as_code(&format!(
            r#"{{"n":"","t":"wnf-a b","k":"{KEY_A}"}}"#
        )))
        .is_none()
    ); // F13
    assert_eq!(
        read(&as_code(&format!(
            r#"{{"n":"{}","t":"{INBOX_A}","k":"{KEY_A}"}}"#,
            "a".repeat(41)
        )))
        .unwrap()
        .name,
        "a".repeat(40)
    );
    assert_eq!(
        read(&as_code(&format!(
            r#"{{"n":"{}😀","t":"{INBOX_A}","k":"{KEY_A}"}}"#,
            "a".repeat(39)
        )))
        .unwrap()
        .name,
        "a".repeat(39)
    );
    assert!(
        read(&as_code(&format!(
            r#"{{"N":"x","T":"{INBOX_A}","k":"{KEY_A}"}}"#
        )))
        .is_none()
    ); // F18
    assert!(read(&format!("{F2}{}", " ".repeat(10_001 - F2.len()))).is_none()); // F17
    assert!(read(&format!("WNF1.{}", "A".repeat(41))).is_none()); // F19
    assert!(read(&format!("WNF1.{}", "A".repeat(40))).is_none()); // F20
    let f7_json = format!(r#"{{"n":"","t":"{INBOX_A}","k":"{KEY_A}"}}"#);
    assert!(
        read(&format!(
            "WNF1.{}",
            base64::encode_url(&[&[0xEF, 0xBB, 0xBF][..], f7_json.as_bytes()].concat())
        ))
        .is_none()
    ); // F21
    assert!(read(&as_code(&format!("[{f7_json}]"))).is_none()); // F22
    assert_eq!(
        read(&f7(r#","s":"   ""#)).unwrap().server.as_deref(),
        Some("https://ntfy.sh")
    ); // F23
    assert!(read(&f7(r#","s":"/""#)).is_none()); // F24
}

// ---- formats-identity.md 6.2: writing the own long code (friends.md C9)

#[test]
fn friend_code_written_f1() {
    let key = KeyText::parse(KEY_A).unwrap();
    assert_eq!(code::write("Lena 😀 <x>", "acct", INBOX_A, &key, RELAY), F1);
    // Empty profile name: the account's name; both empty: "Friend". The name is cut at 40 units between clusters.
    let name = |n: &str, a: &str| {
        code::read(&code::write(n, a, INBOX_A, &key, RELAY), &https_only)
            .unwrap()
            .name
    };
    assert_eq!(name("  ", "Noah"), "Noah");
    assert_eq!(name("", "\u{200B}"), "Friend");
    assert_eq!(name(&format!("{}😀", "a".repeat(39)), ""), "a".repeat(39));
}

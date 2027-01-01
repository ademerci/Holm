//! Vectors of `formats-relay.md` section 5 that need no socket (the framing of P10 to P12 and P26 is checked on
//! the values the WebSocket layer hands over).

use holm_wire::relay::{self, Clock, Lines, PollFail, Refused, TopicKind};

const INBOX: &str = "wnf-kgkv6my27is462a567tapripxv";
const INVITE: &str = "holm-inv-aaaaaaaaaaaaaaaaaaaa";
const TOKEN: &str = "AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8";
const NOW: i64 = 1767225600;

fn r3() -> String {
    format!(
        "wnf1 MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAE{} {}",
        "B".repeat(86),
        "C".repeat(30)
    )
}
fn header<'a>(r: &'a relay::Request, name: &str) -> Option<&'a str> {
    r.headers
        .iter()
        .find(|(n, _)| *n == name)
        .map(|(_, v)| v.as_str())
}

#[test]
fn r1_r2_inbox_of_token() {
    assert_eq!(holm_crypto::inbox_of(TOKEN), INBOX);
    assert_eq!(
        holm_crypto::inbox_of(&"A".repeat(43)),
        "wnf-patfwzuxosugfpbjead7dquq6k"
    );
    assert_eq!(relay::topic_kind(INBOX), Some(TopicKind::Inbox));
    assert_eq!(relay::topic_kind(INVITE), Some(TopicKind::Invite));
}

#[test]
fn r3_requests_as_written() {
    let post = relay::post(INBOX, &r3(), false, "3.0.0").unwrap();
    assert_eq!(
        (post.method, post.path.as_str(), post.body.as_deref()),
        (
            "POST",
            "/wnf-kgkv6my27is462a567tapripxv",
            Some(r3().as_str())
        )
    );
    assert_eq!(post.body.as_ref().unwrap().len(), 158);
    assert_eq!(
        post.headers,
        vec![
            ("User-Agent", "Holm-Friends/1".to_owned()),
            ("X-Holm-Client", "holm/3.0.0".to_owned()),
            ("Content-Type", "text/plain; charset=utf-8".to_owned()),
        ]
    );
    assert_eq!(
        header(&relay::post(INBOX, &r3(), true, "3.0.0").unwrap(), "Cache"),
        Some("no")
    );
    let card = format!("hinv1 {}", "D".repeat(30));
    assert_eq!(
        relay::post(INVITE, &card, false, "3.0.0")
            .unwrap()
            .body
            .unwrap()
            .len(),
        36
    );
    let poll = relay::poll(INVITE, "3.0.0").unwrap();
    assert_eq!(
        (poll.method, poll.path.as_str(), poll.headers.len()),
        (
            "GET",
            "/holm-inv-aaaaaaaaaaaaaaaaaaaa/json?poll=1&since=12h",
            2
        )
    );
    let ws = relay::follow(INBOX, TOKEN, NOW, "3.0.0").unwrap();
    assert_eq!(
        ws.path,
        "/wnf-kgkv6my27is462a567tapripxv/ws?since=1767225600"
    );
    assert_eq!(header(&ws, "X-Holm-Read-Token"), Some(TOKEN));
}

#[test]
fn r4_r5_lines() {
    let line = format!(
        r#"{{"id":"abcdefghijkl","time":1767225600,"event":"message","topic":"{INBOX}","message":"{}"}}"#,
        r3()
    );
    let l = relay::read_line(line.as_bytes()).unwrap();
    assert_eq!(
        (l.id.as_deref(), l.time, l.event.as_deref(), l.message),
        (Some("abcdefghijkl"), NOW, Some("message"), Some(r3()))
    );
    let open =
        format!(r#"{{"id":"abcdefghijkl","time":1767225600,"event":"open","topic":"{INBOX}"}}"#);
    let o = relay::read_line(open.as_bytes()).unwrap();
    assert_eq!(
        (o.event.as_deref(), o.time, o.message),
        (Some("open"), NOW, None)
    );
}

#[test]
fn v1_to_v5_client_version() {
    for (app, want) in [
        ("3.0.0-beta.2", "holm/3.0.0"),
        ("3.1", "holm/3.1.0"),
        ("3.0.1000.7", "holm/3.0.999"),
        ("", "holm/2"),
        ("3.x.0", "holm/2"),
        ("0.9.0", "holm/2"),
        ("3.0.0+abc", "holm/3.0.0"),
        ("03.010.0", "holm/3.10.0"),
    ] {
        assert_eq!(relay::client_version(app), want, "{app}");
    }
}

#[test]
fn x1_to_x15_refused_before_sending() {
    let n = r3();
    assert_eq!(
        relay::post(INBOX, &format!("{n}\n"), false, "3.0.0"),
        Err(Refused::Note)
    ); // X1
    let x2 = n.replace(&"C".repeat(30), &"C".repeat(29));
    assert_eq!(relay::post(INBOX, &x2, false, "3.0.0"), Err(Refused::Note));
    let x3 = n.replace(&"B".repeat(86), &"B".repeat(85));
    assert_eq!(relay::post(INBOX, &x3, false, "3.0.0"), Err(Refused::Note));
    assert_eq!(relay::post(INVITE, &n, false, "3.0.0"), Err(Refused::Note)); // X4
    assert_eq!(
        relay::post("wnf-KGKV6MY27IS462A567TAPRIPXV", &n, false, "3.0.0"),
        Err(Refused::Topic)
    );
    assert_eq!(
        relay::post("wnf-kgkv6my27is462a567tapripx1", &n, false, "3.0.0"),
        Err(Refused::Topic)
    );
    let x7 = format!("{n}{}", "C".repeat(4097 - n.len()));
    assert_eq!(relay::post(INBOX, &x7, false, "3.0.0"), Err(Refused::Note));
    assert!(!relay::client_version("3.0.0-beta").contains('-')); // X8: never written
    assert_eq!(
        relay::follow(INVITE, TOKEN, NOW, "3.0.0"),
        Err(Refused::Topic)
    ); // X9
    assert_eq!(
        relay::follow(INBOX, "short", NOW, "3.0.0"),
        Err(Refused::Token)
    ); // X10
    // X11, X12: no request carries Origin or Authorization; the token only on its own inbox's /ws.
    let all = [
        relay::post(INBOX, &n, true, "3.0.0").unwrap(),
        relay::poll(INVITE, "3.0.0").unwrap(),
        relay::follow(INBOX, TOKEN, NOW, "3.0.0").unwrap(),
        relay::own_post(INBOX, &n, false, "3.0.0").unwrap(),
        relay::own_follow(INBOX, None, "3.0.0").unwrap(),
    ];
    for (i, r) in all.iter().enumerate() {
        for bad in [
            "Origin",
            "Authorization",
            "Referer",
            "Cookie",
            "Accept-Encoding",
        ] {
            assert!(header(r, bad).is_none());
        }
        assert_eq!(header(r, "X-Holm-Read-Token").is_some(), i == 2);
    }
    assert_eq!(
        relay::own_post(&"a".repeat(65), &n, false, "3.0.0"),
        Err(Refused::Topic)
    ); // X13
    assert_eq!(
        relay::own_post("a.b", &n, false, "3.0.0"),
        Err(Refused::Topic)
    );
    assert_eq!(
        relay::own_post(INBOX, &x7, false, "3.0.0"),
        Err(Refused::Note)
    ); // X14
    assert_eq!(
        relay::own_post(INBOX, &x2, false, "3.0.0"),
        Err(Refused::Note)
    );
    assert_eq!(
        relay::own_post(INVITE, &format!("hinv1 {}", "D".repeat(30)), false, "3.0.0"),
        Err(Refused::Note)
    ); // X15
    assert!(
        !relay::header_value_ok("x Holm_Bridge y")
            && !relay::header_value_ok("ELIFOX")
            && relay::header_value_ok("holm/3.0.0")
    );
    assert!(relay::read_token_ok(&format!(" {TOKEN} ")) && !relay::read_token_ok(&"a".repeat(129)));
}

fn line(s: &str) -> relay::Line {
    relay::read_line(s.as_bytes()).unwrap()
}

#[test]
fn p1_to_p9_reading() {
    let p1 = b"{\"id\":\"a\",\"time\":1767225000,\"message\":\"hinv1 X\",\"event\":\"message\"}\nnot json\n{\"id\":\"b\",\"time\":1767225100,\"message\":\"hinv1 Y\",\"event\":\"message\"}\n";
    assert_eq!(
        relay::read_poll(200, None, p1, true).unwrap(),
        ["hinv1 Y", "hinv1 X"]
    );
    let p18 = String::from_utf8_lossy(p1).replace('\n', "\r\n");
    assert_eq!(
        relay::read_poll(200, None, p18.as_bytes(), true).unwrap(),
        ["hinv1 Y", "hinv1 X"]
    );
    let mut c = Clock::default();
    assert_eq!(
        c.line(&line(r#"{"time":1767225600,"event":"open"}"#), NOW),
        None
    );
    let n = c
        .line(
            &line(r#"{"id":"a","time":1767225000,"event":"message","message":"wnf1 X"}"#),
            NOW,
        )
        .unwrap();
    assert_eq!(
        (n.relay_id.as_str(), n.age, n.text.as_str()),
        ("a", 600, "wnf1 X")
    );
    assert_eq!(relay::clamp(1767229999, NOW), 1767225900); // P3
    assert_eq!(line(r#"{"event":"message","time":"1767225000"}"#).time, 0); // P4
    assert_eq!(
        Clock::default().line(
            &line(r#"{"time":1,"event":"message","message":"wnf1 X"}"#),
            NOW
        ),
        None
    ); // P5
    assert_eq!(
        relay::read_poll(
            429,
            None,
            br#"{"code":429,"error":"too many notes, wait a minute"}"#,
            true
        ),
        Err(PollFail::Status(
            429,
            Some("too many notes, wait a minute".into())
        ))
    );
    assert_eq!(relay::refusal_text(b"busy"), None); // P7
    let long = format!(r#"{{"code":429,"error":"{}"}}"#, "x".repeat(4096));
    assert_eq!(relay::refusal_text(long.as_bytes()), None); // P8
    assert_eq!(
        relay::read_poll(200, None, &vec![b' '; 262_145], true),
        Err(PollFail::TooLarge)
    ); // P9
    assert_eq!(
        relay::read_poll(200, Some(262_145), b"", true),
        Err(PollFail::TooLarge)
    );
}

#[test]
fn p10_p11_p12_p26_websocket_messages() {
    let ok = vec![b' '; 65_536];
    assert!(relay::ws_message(false, &ok, 1).is_ok());
    assert!(relay::ws_message(false, &vec![b' '; 65_537], 1).is_err());
    assert!(relay::ws_message(false, b"{}", 32).is_ok());
    assert!(relay::ws_message(false, b"{}", 33).is_err());
    assert!(relay::ws_message(true, b"{}", 1).is_err());
    assert!(relay::ws_message(false, b"{\"a\":\"\xFF\"}", 1).is_err());
    assert_eq!(relay::ws_message(false, b"not json", 1), Ok(None));
}

#[test]
fn p13_to_p24() {
    assert_eq!(
        relay::read_poll(
            200,
            None,
            br#"{"message":"hinv1 Z","event":"message"}"#,
            true
        )
        .unwrap(),
        ["hinv1 Z"]
    );
    assert_eq!(
        relay::read_poll(404, None, br#"{"code":404,"error":"no such inbox"}"#, true),
        Err(PollFail::Status(404, Some("no such inbox".into())))
    );
    assert_eq!(
        relay::read_poll(200, Some(100), b"{}\n", true),
        Err(PollFail::BrokenOff)
    ); // P15
    assert_eq!(
        relay::read_poll(200, None, b"{}\n", false),
        Err(PollFail::BrokenOff)
    );
    let p16: String = (1..=33)
        .map(|i| format!("{{\"event\":\"message\",\"message\":\"hinv1 {i}\"}}\n"))
        .collect();
    let cards = relay::read_poll(200, None, p16.as_bytes(), true).unwrap();
    assert_eq!(
        (cards.len(), cards[0].as_str(), cards[31].as_str()),
        (32, "hinv1 32", "hinv1 1")
    );
    let p17 = b"{\"event\":\"message\",\"message\":\"wnf1 X\"}\n{\"event\":\"open\",\"message\":\"hinv1 X\"}\n";
    assert!(relay::read_poll(200, None, p17, true).unwrap().is_empty());
    let mut c = Clock::default();
    c.line(&line(r#"{"time":1767225600,"event":"open"}"#), NOW);
    let p19 = |id: &str| {
        format!(r#"{{"id":"{id}","time":1767225000,"event":"message","message":"wnf1 X"}}"#)
    };
    assert!(c.line(&line(&p19(&"a".repeat(64))), NOW).is_some());
    assert!(c.line(&line(&p19(&"a".repeat(65))), NOW).is_none());
    assert_eq!(line(r#"{"time":5,"time":1767225000}"#).time, 1767225000); // P20
    let nest = |n: usize| format!(r#"{{"x":{}{},"time":1}}"#, "[".repeat(n), "]".repeat(n));
    assert!(relay::read_line(nest(63).as_bytes()).is_some()); // P21
    assert!(relay::read_line(nest(64).as_bytes()).is_none());
    assert!(relay::read_line(br#"{"event":"message","message":"wnf1 \ud800"}"#).is_none()); // P22
    assert!(
        relay::read_line(br#"{"event":"message","message":"wnf1 X","topic":"\ud800"}"#).is_some()
    );
    assert_eq!(
        relay::read_poll(
            200,
            None,
            b"{\"event\":\"message\",\"message\":\"hinv1 X\xFF\"}",
            true
        )
        .unwrap(),
        ["hinv1 X\u{FFFD}"]
    ); // P23
    assert_eq!(
        relay::read_poll(204, None, b"", true).unwrap(),
        Vec::<String>::new()
    ); // P24
}

#[test]
fn p25_p27_to_p31() {
    assert_eq!(relay::relay_since(Some(-1), NOW), (1766620800, None));
    assert_eq!(
        relay::relay_since(Some(1767225901), NOW),
        (1766620800, None)
    );
    assert_eq!(
        relay::relay_since(Some(1767225900), NOW),
        (1767225900, Some(1767225900))
    );
    assert_eq!(relay::relay_since(None, NOW).0, 1766620800);
    let mut c = Clock::default();
    c.line(&line(r#"{"time":1767225600,"event":"open"}"#), NOW);
    for t in ["1767225000.0", "1e9"] {
        let n = c
            .line(
                &line(&format!(
                    r#"{{"id":"a","time":{t},"event":"message","message":"wnf1 X"}}"#
                )),
                NOW,
            )
            .unwrap();
        assert_eq!(n.age, 1767225600); // P27
    }
    assert_eq!(line(r#"{"time":"x","time":1767225000}"#).time, 1767225000); // P28
    assert_eq!(
        relay::read_poll(429, None, br#"{"error":"busy"}"#, true),
        Err(PollFail::Status(429, Some("busy".into())))
    ); // P29
    assert_eq!(relay::own_since(Some(-1), NOW, None), None); // P30
    assert_eq!(relay::own_since(Some(1767225901), NOW, None), None);
    assert_eq!(
        relay::own_since(Some(1767225900), NOW, None),
        Some(1767225900)
    );
    assert_eq!(
        relay::own_since(None, NOW, Some(1767225645)),
        Some(1767225645)
    );
    assert_eq!(
        relay::own_follow(INBOX, Some(1767225600), "3.0.0")
            .unwrap()
            .path,
        "/wnf-kgkv6my27is462a567tapripxv/json?since=1767225600"
    );
    // P31
    let msg = br#"{"id":"a","time":1,"event":"message","message":"wnf1 X"}"#;
    let mut l = Lines::default();
    assert!(l.push(msg).unwrap().is_empty());
    assert!(relay::read_lossy_line(&l.end().unwrap()).is_some());
    let mut broken = Lines::default();
    broken.push(msg).unwrap();
    drop(broken); // broken off: nothing is read
    let mut long = Lines::default();
    assert!(long.push(&vec![b'a'; 65_537]).is_err());
    let mut fits = Lines::default();
    assert_eq!(
        fits.push(&[vec![b'a'; 65_536], b"\r\n".to_vec()].concat())
            .unwrap()[0]
            .len(),
        65_536
    );
    // 7.4 keep-alive line only moves the time.
    let mut c = Clock::default();
    assert!(
        c.line(
            &line(&format!(
                r#"{{"id":"abcdefghijkl","time":1767225645,"event":"keepalive","topic":"{INBOX}"}}"#
            )),
            NOW
        )
        .is_none()
    );
    assert_eq!(c.relay_now(), 1767225645);
}

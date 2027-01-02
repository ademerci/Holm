//! Vectors of `formats-transfer.md` 2.5, 3.4, 4.6 and 5.4, and G1 to G8 of `formats-channel.md` 5.

use holm_base::json::{Guid, Source, parse};
use holm_wire::transfer::*;
use std::net::SocketAddr;

const N1: &str = r#"{"App":"WinNotch","V":1,"T":"query","Id":"6f9619ff-8b86-d011-b42d-00c04fc964ff","Name":"Zo\u00EB","Port":50123}"#;
const OWN: Guid = Guid([9; 16]);

fn at(a: &str) -> SocketAddr {
    format!("{a}:47811").parse().unwrap()
}
fn packet(id: &str, name: &str, t: &str) -> Vec<u8> {
    format!(r#"{{"App":"WinNotch","V":1,"T":"{t}","Id":"{id}","Name":"{name}","Port":50123}}"#)
        .into_bytes()
}
fn id(n: u32) -> String {
    format!("{n:08x}-0000-0000-0000-000000000000")
}
fn one(bytes: &[u8]) -> (Option<SocketAddr>, Vec<Peer>) {
    let mut t = NearbyTable::new(OWN);
    let r = t.receive(bytes, at("192.168.1.5"), 0);
    (r, t.peers().to_vec())
}

#[test]
fn n1_written_and_read() {
    let g = Guid::parse("6f9619ff-8b86-d011-b42d-00c04fc964ff").unwrap();
    let w = write_packet(PacketKind::Query, &g, Some("Zoë"), 50123);
    assert_eq!(w, N1.as_bytes());
    assert_eq!(w.len(), 111);
    let (r, p) = one(N1.as_bytes());
    assert_eq!(r, Some(at("192.168.1.5")));
    assert_eq!((p[0].name.as_str(), p[0].port), ("Zoë", 50123));
    // no profile name, and never empty
    assert!(
        String::from_utf8(write_packet(PacketKind::Bye, &g, None, 1))
            .unwrap()
            .contains(r#""Name":"Holm""#)
    );
}

#[test]
fn n2_to_n11_and_n15_to_n23() {
    let v = |from: &str, to: &str| N1.replace(from, to);
    let (r, p) = one(v("query", "hello").as_bytes());
    assert_eq!((r, p.len()), (None, 1)); // N2
    let mut t = NearbyTable::new(OWN);
    t.receive(N1.as_bytes(), at("192.168.1.5"), 0);
    t.receive(
        v(r#""T":"query""#, r#""T":"bye""#)
            .replace("50123", "0")
            .as_bytes(),
        at("192.168.1.5"),
        10,
    );
    assert!(t.peers().is_empty()); // N3
    for bad in [
        v(r#""V":1"#, r#""V":2"#),
        v("WinNotch", "Holm"),
        v("50123", "0"),
        v("50123", "65536"),
        v(
            "6f9619ff-8b86-d011-b42d-00c04fc964ff",
            "6f9619ff8b86d011b42d00c04fc964ff",
        ),
        N1.replacen(
            '}',
            &format!(r#","Pad":"{}"}}"#, "x".repeat(2049 - N1.len() - 9)),
            1,
        ),
        v(r#""6f9619ff-8b86-d011-b42d-00c04fc964ff""#, "null"),
        v(r#""V":1"#, r#""V":null"#),
        v(r#""Zo\u00EB""#, "5"),
        "null".into(),
        "not json".into(),
    ] {
        assert_eq!(one(bad.as_bytes()), (None, vec![]), "{bad}");
    }
    let pad = N1.replacen(
        '}',
        &format!(r#","Pad":"{}"}}"#, "x".repeat(2049 - N1.len() - 9)),
        1,
    );
    assert_eq!(pad.len(), 2049); // N8 is 2049 bytes
    let mut ff = N1.as_bytes().to_vec(); // N18
    let i = N1.find("Zo").unwrap();
    ff[i] = 0xFF;
    assert_eq!(one(&ff), (None, vec![]));
    let mut t = NearbyTable::new(OWN); // N9, N22
    assert_eq!(t.receive(N1.as_bytes(), at("8.8.8.8"), 0), None);
    assert_eq!(
        t.receive(N1.as_bytes(), "192.168.1.5:0".parse().unwrap(), 0),
        None
    );
    assert!(t.peers().is_empty());
    assert_eq!(
        one(v(r#""Zo\u00EB""#, r#""\u202EHi\u0007 ""#).as_bytes()).1[0].name,
        "Hi"
    ); // N10
    assert_eq!(
        one(v(r#""Zo\u00EB""#, r#""""#).as_bytes()).1[0].name,
        "Holm"
    ); // N11
    let (r, p) = one(v(r#""T":"query""#, r#""T":null"#).as_bytes()); // N21
    assert_eq!((r, p.len()), (None, 1));
    // own id ignored; IPv4-mapped source read as IPv4
    let mut t = NearbyTable::new(Guid::parse("6f9619ff-8b86-d011-b42d-00c04fc964ff").unwrap());
    assert_eq!(t.receive(N1.as_bytes(), at("192.168.1.5"), 0), None);
    let mut t = NearbyTable::new(OWN);
    assert!(
        t.receive(N1.as_bytes(), "[::ffff:10.0.0.2]:47811".parse().unwrap(), 0)
            .is_some()
    );
}

#[test]
fn n12_n20_address_kept() {
    let mut t = NearbyTable::new(OWN);
    t.receive(N1.as_bytes(), at("192.168.1.5"), 0);
    assert_eq!(t.receive(N1.as_bytes(), at("192.168.1.6"), 10_000), None);
    let bye = N1.replace(r#""T":"query""#, r#""T":"bye""#);
    t.receive(bye.as_bytes(), at("192.168.1.6"), 11_000);
    assert_eq!(t.peers()[0].address.to_string(), "192.168.1.5");
    // after 3 minutes the entry is gone and may come from elsewhere
    assert!(
        t.receive(N1.as_bytes(), at("192.168.1.6"), 200_000)
            .is_some()
    );
}

#[test]
fn n13_answer_limits() {
    let mut t = NearbyTable::new(OWN);
    let mut answers = 0;
    for i in 0..11u32 {
        let a = format!("10.0.0.{}", i + 1);
        answers += t
            .receive(
                &packet(&id(i), &format!("p{i}"), "query"),
                at(&a),
                i as i64 * 50,
            )
            .is_some() as u32;
    }
    assert_eq!(answers, 10);
    assert_eq!(
        t.receive(&packet(&id(0), "p0", "query"), at("10.0.0.1"), 1500),
        None
    );
    assert!(
        t.receive(&packet(&id(0), "p0", "query"), at("10.0.0.1"), 2100)
            .is_some()
    );
}

#[test]
fn n14_n16_entry_limits() {
    let mut t = NearbyTable::new(OWN);
    for i in 0..3 {
        let r = t.receive(
            &packet(&id(i), &format!("n{i}"), "query"),
            at("10.0.0.1"),
            i as i64 * 3000,
        );
        assert_eq!(r.is_some(), i < 2);
    }
    assert_eq!(t.peers().len(), 2);
    let mut t = NearbyTable::new(OWN);
    for i in 0..64u32 {
        t.receive(
            &packet(&id(i), &format!("m{i}"), "hello"),
            at(&format!("10.0.1.{}", i / 2 + 1)),
            0,
        );
    }
    assert_eq!(t.peers().len(), 64);
    assert_eq!(
        t.receive(&packet(&id(99), "new", "query"), at("10.0.2.1"), 0),
        None
    );
    assert_eq!(t.peers().len(), 64);
    // a restarted Holm (same name, same address, new id) replaces its old entry; a name change is a new entry
    let mut t = NearbyTable::new(OWN);
    t.receive(&packet(&id(1), "lena", "hello"), at("10.0.0.1"), 0);
    t.receive(&packet(&id(2), "lena", "hello"), at("10.0.0.1"), 10);
    assert_eq!(t.peers().len(), 1);
    t.receive(&packet(&id(3), "lena2", "hello"), at("10.0.0.1"), 20);
    assert_eq!(t.peers().len(), 2);
}

#[test]
fn broadcast_targets_skip_virtual() {
    let a = |s: &str| s.parse().unwrap();
    let t = broadcast_targets(&[
        (
            "Ethernet Intel".into(),
            a("192.168.1.5"),
            a("255.255.255.0"),
        ),
        (
            "vEthernet (WSL)".into(),
            a("172.20.0.1"),
            a("255.255.240.0"),
        ),
        ("lo".into(), a("127.0.0.1"), a("255.0.0.0")),
        ("x".into(), a("10.1.1.1"), a("0.0.0.0")),
        ("Wi-Fi".into(), a("192.168.1.7"), a("255.255.255.0")),
    ]);
    assert_eq!(t, vec![a("255.255.255.255"), a("192.168.1.255")]);
}

#[test]
fn f_vectors() {
    let s = |x: &str| safe_name(Some(x));
    let cases: &[(&str, &str)] = &[
        ("CON.txt", "_CON.txt"),
        ("con.tar.gz", "_con.tar.gz"),
        ("COM1 .txt", "_COM1 .txt"),
        ("NUL", "_NUL"),
        (".bashrc", "_bashrc"),
        ("  .hidden . ", "_hidden"),
        ("...", "file"),
        ("", "file"),
        ("x:y?.txt", "x_y_.txt"),
        ("a\nb.txt", "a_b.txt"),
        ("tab\there", "tab_here"),
        ("..\\..\\Windows\\evil.exe", "evil.exe"),
        ("holiday\u{202E}gpj.exe", "holiday_gpj.exe"),
        ("a\u{A0}\u{3000}b.txt", "a b.txt"),
        ("x\u{E0041}y.txt", "x_y.txt"),
        ("\u{1F600}.png", "\u{1F600}.png"),
        ("report.", "report"),
        ("a\u{1D173}b.txt", "a_b.txt"),
        ("a\u{E0100}.txt", "a\u{E0100}.txt"),
        ("COM\u{B9}.txt", "_COM\u{B9}.txt"),
        ("CON\u{131}N$", "_CON\u{131}N$"),
        ("a\u{200D}b", "a_b"),
    ];
    for (i, o) in cases {
        assert_eq!(s(i), *o, "{i:?}");
    }
    assert_eq!(safe_name(None), "file");
    assert_eq!(
        s(&format!("invoice.pdf{}.exe", " ".repeat(80))),
        "invoice.pdf .exe"
    );
    assert_eq!(
        s(&format!("{}.pdf", "a".repeat(200))),
        format!("{}.pdf", "a".repeat(146))
    );
    assert_eq!(
        s(&format!("{}.{}", "a".repeat(200), "b".repeat(21))),
        "a".repeat(150)
    );
    assert_eq!(s("\u{1F600}.png").encode_utf16().count(), 6);
    // a cut never splits a pair
    let long = format!("{}{}", "a".repeat(149), "\u{1F600}".repeat(3));
    assert_eq!(s(&long), "a".repeat(149));
}

#[test]
fn t_vectors() {
    let t = |x: Option<&str>| safe_text_name(x);
    assert_eq!(t(Some("run.exe")), "run.txt");
    assert_eq!(t(Some("notes")), "notes.txt");
    assert_eq!(t(Some(".txt")), "_txt.txt");
    assert_eq!(t(Some("....txt")), "_txt.txt");
    for x in [None, Some(""), Some("...")] {
        assert_eq!(t(x), "Beamed text.txt");
    }
    assert_eq!(t(Some("file")), "file.txt");
}

#[test]
fn u_and_l_vectors() {
    let mut hex = || "0badf00d".to_string();
    let a = free_name("a.txt", &|n| n == "a.txt", &mut hex, false);
    assert_eq!(a.as_deref(), Some("a (1).txt"));
    let f = free_name("file", &|n| n == "file" || n == "file (1)", &mut hex, false);
    assert_eq!(f.as_deref(), Some("file (2)"));
    let zh = "\u{4E2D}";
    let l1 = free_name(&zh.repeat(150), &|_| false, &mut hex, true).unwrap();
    assert_eq!(l1, zh.repeat(85));
    let l2n = format!("{}.pdf", zh.repeat(146));
    let l2 = free_name(&l2n, &|_| false, &mut hex, true).unwrap();
    assert_eq!(
        (l2.as_str(), l2.len()),
        (format!("{}.pdf", zh.repeat(83)).as_str(), 253)
    );
    let l3 = free_name(&l2n, &|n| n == l2, &mut hex, true).unwrap();
    assert_eq!(
        (l3.as_str(), l3.len()),
        (format!("{} (1).pdf", zh.repeat(82)).as_str(), 254)
    );
    // all taken: random, then none
    let r = free_name("a", &|n| !n.contains("0badf00d"), &mut hex, false);
    assert_eq!(r.as_deref(), Some("a (0badf00d)"));
    assert_eq!(free_name("a", &|_| true, &mut hex, false), None);
}

fn offer_of(json: &str) -> Option<Offer> {
    let mut m = vec![1u8];
    m.extend(json.as_bytes());
    read_offer(&m)
}

#[test]
fn m_vectors() {
    let m1 = Offer {
        sender: Some("Lena".into()),
        files: vec![
            OfferFile {
                name: Some("a.txt".into()),
                size: 5,
            },
            OfferFile {
                name: Some("b c.pdf".into()),
                size: 0,
            },
        ],
        text: false,
    };
    let w = write_offer(&m1).unwrap();
    assert_eq!(w.len(), 82);
    assert_eq!(
        &w[..9],
        &[0x01, 0x7B, 0x22, 0x53, 0x65, 0x6E, 0x64, 0x65, 0x72]
    );
    assert_eq!(read_offer(&w), Some(m1));
    let m2 = Offer {
        sender: Some("Lena".into()),
        files: vec![OfferFile {
            name: Some("beam-k3j2x0a1b2c.txt".into()),
            size: 11,
        }],
        text: true,
    };
    let w = write_offer(&m2).unwrap();
    assert_eq!(
        &w[1..],
        br#"{"Sender":"Lena","Files":[{"Name":"beam-k3j2x0a1b2c.txt","Size":11}],"Text":true}"#
    );
    assert_eq!(read_offer(&w), Some(m2));
    assert_eq!(read_answer(&[2, 1]), Some(true));
    assert_eq!(read_answer(&[2, 0]), Some(false));
    assert_eq!(read_answer(&[2, 2]), Some(false));
    for bad in [&[2u8][..], &[2, 1, 0], &[5]] {
        assert_eq!(read_answer(bad), None);
    }
    assert_eq!(sender_name(None), "Holm");
    assert_eq!(shown_sender(None), "Someone");
    assert_eq!(shown_sender(Some(" \u{202E} ")), "Someone");
}

#[test]
fn r_vectors_refused() {
    let many = |n: usize, size: &str| {
        let e = format!(r#"{{"Name":"a","Size":{size}}}"#);
        format!(r#"{{"Files":[{}]}}"#, vec![e; n].join(","))
    };
    let deep = format!(
        r#"{{"Files":[{{"Name":"a","Size":1}}],"X":{}{}}}"#,
        "[".repeat(64),
        "]".repeat(64)
    );
    for bad in [
        r#"{"Sender":"x","Files":[]}"#.to_string(),
        many(1001, "0"),
        r#"{"Files":[{"Name":"a","Size":-1}]}"#.into(),
        r#"{"Files":[{"Name":"a","Size":107374182400},{"Name":"b","Size":1}]}"#.into(),
        r#"{"Files":[{"Name":"a","Size":1.0}]}"#.into(),
        r#"{"Files":[null]}"#.into(),
        r#"{"files":[{"Name":"a","Size":1}]}"#.into(),
        r#"{"Files":[{"Name":"a","Size":1}],"Text":1}"#.into(),
        deep,
        many(1000, "107374183"),
        "{}".into(),
        r#"{"Files":null}"#.into(),
        r#"{"Sender":5,"Files":[{"Name":"a","Size":1}]}"#.into(),
        r#"{"Files":[{"Name":"a","Size":null}]}"#.into(),
        r#"{"Files":{}}"#.into(),
    ] {
        assert_eq!(offer_of(&bad), None, "{}", &bad[..bad.len().min(80)]);
    }
    assert_eq!(read_offer(&[1]), None); // R9
    for k in 2..=6u8 {
        assert_eq!(read_offer(&[k, b'{', b'}']), None);
    }
    let mut r10 = br#"{"Files":[{"Name":"X","Size":1}]}"#.to_vec(); // R10
    let i = r10.iter().position(|&b| b == b'X').unwrap();
    r10[i] = 0xFF;
    r10.insert(0, 1);
    assert_eq!(read_offer(&r10), None);
    let mut ok10 = br#"{"Files":[{"Name":"a","Size":1}],"U":"X"}"#.to_vec();
    let i = ok10.iter().position(|&b| b == b'X').unwrap();
    ok10[i] = 0xFF;
    ok10.insert(0, 1);
    assert!(read_offer(&ok10).is_some());
}

#[test]
fn accepted_edges() {
    let o = offer_of(r#"{"Files":[{"Name":"a","Size":107374182400}]}"#).unwrap();
    assert_eq!(o.files[0].size, MAX_TOTAL);
    let e = vec![r#"{"Name":"a","Size":0}"#; 1000].join(",");
    assert_eq!(
        offer_of(&format!(r#"{{"Files":[{e}]}}"#))
            .unwrap()
            .files
            .len(),
        1000
    );
    assert!(offer_of(r#"{"Files":[{"Name":"a","Size":1}],"X":[1]}"#).is_some());
    let o = offer_of(r#"{"Files":[{"Name":"a"}]}"#).unwrap();
    assert_eq!((o.sender, o.files[0].size), (None, 0));
    let big = offer_of(
        r#"{"Sender":"Lena","Files":[{"Name":"beam-k3j2x0a1b2c.txt","Size":1048577}],"Text":true}"#,
    );
    assert!(!big.unwrap().text);
    // writing limits
    let f = |n, size| Offer {
        sender: None,
        files: vec![
            OfferFile {
                name: Some("a".into()),
                size
            };
            n
        ],
        text: false,
    };
    assert_eq!(write_offer(&f(0, 1)), Err(OfferRefused::Count));
    assert_eq!(write_offer(&f(1001, 1)), Err(OfferRefused::Count));
    assert_eq!(write_offer(&f(2, MAX_TOTAL)), Err(OfferRefused::Total));
    assert!(write_offer(&f(1000, 0)).is_ok());
}

fn queue_of(json: &str) -> Result<(Vec<WaitingSend>, bool), Damaged> {
    let n = parse(json.as_bytes(), Source::File).unwrap();
    read_queue(&n, &|_| 0, &mut || {
        "ffffffffffffffffffffffffffffffff".into()
    })
}

#[test]
fn w_vectors_and_5_4() {
    let v54 = r#"{"Id":"0f8fad5bd9cb469fa16570867728950e","FriendKey":"QUJD\u002B/w==","FriendName":"Lena","Paths":["C:\\Users\\test\\Desktop\\a.pdf","C:\\Users\\test\\AppData\\Roaming\\Holm\\Later\\0f8fad5bd9cb469fa16570867728950e\\Trip.zip"],"Text":false,"QueuedUtc":"2026-12-27T08:05:03.1234567Z","AskedUtc":"2026-12-27T08:05:03.1234567Z","NotedUtc":null}"#;
    let (q, changed) = queue_of(&format!("[{v54}]")).unwrap();
    assert!(!changed);
    assert_eq!(q[0].friend_key, "QUJD+/w==");
    assert_eq!(write_queue(&q), format!("[{v54}]"));
    let (w1, changed) = queue_of("[{}]").unwrap();
    assert!(changed);
    assert_eq!(w1[0].id.len(), 32);
    assert_eq!(
        (w1[0].queued, w1[0].text, w1[0].paths.len()),
        (NEVER, false, 0)
    );
    let (w2, _) = queue_of(r#"[{"Id":null,"FriendName":null}]"#).unwrap();
    assert_eq!((w2[0].id.len(), w2[0].friend_name.as_str()), (32, ""));
    for w3 in [r#"[{"Paths":null}]"#, r#"[{"Paths":[null]}]"#] {
        assert!(queue_of(w3).unwrap().0[0].paths.is_empty());
    }
    assert!(queue_of("[null]").unwrap().0.is_empty());
    for damaged in [
        r#"[{"Text":null}]"#,
        r#"[{"QueuedUtc":null}]"#,
        r#"[{"QueuedUtc":"yesterday"}]"#,
        r#"[{"Paths":"a"}]"#,
        r#"[{"Paths":[1]}]"#,
    ] {
        assert_eq!(queue_of(damaged), Err(Damaged), "{damaged}");
    }
    let (w10, _) = queue_of(r#"[{"AskedUtc":null,"NotedUtc":null}]"#).unwrap();
    assert_eq!((w10[0].asked, w10[0].noted), (None, None));
    // 5.2 folder names
    assert!(later_folder_ok("0f8fad5bd9cb469fa16570867728950e"));
    assert!(!later_folder_ok("../x"));
    assert!(!later_folder_ok("0F8FAD5B-D9CB-469F-A165-70867728950E"));
    let folders: Vec<String> = [
        "notes",
        "0F8FAD5BD9CB469FA16570867728950E",
        "00000000000000000000000000000000",
    ]
    .map(String::from)
    .to_vec();
    assert_eq!(later_unused(&folders, &q), vec![&folders[2]]);
}

#[test]
fn g_vectors() {
    let token: [u8; 32] = std::array::from_fn(|i| {
        u8::from_str_radix(
            &"a7d6f4f7b951c242f30437ef2801029c824006a3304b14ae0ec9ed7e800fc3e8"[i * 2..i * 2 + 2],
            16,
        )
        .unwrap()
    });
    let g = greeting(&token, &[0, 1, 2, 3, 4, 5, 6, 7]);
    assert_eq!(g.len(), 104);
    assert_eq!(
        g,
        b"please relay a7d6f4f7b951c242f30437ef2801029c824006a3304b14ae0ec9ed7e800fc3e8 for side 0001020304050607\n"
    );
    let feed = |bytes: &[u8]| {
        let mut r = AnswerReader::default();
        bytes.iter().find_map(|&b| r.push(b))
    };
    assert_eq!(feed(b"ok\n"), Some(true));
    assert_eq!(feed(b"ok\r\n"), Some(false));
    assert_eq!(feed(b"impatient\n"), Some(false));
    assert_eq!(feed(&[0x41; 200]), Some(false));
    assert_eq!(feed(&[0x41; 199]), None);
    assert_eq!(feed(b"o"), None); // G6: the close is the caller's failure
    assert_eq!(
        feed(&[0x62, 0x61, 0x64, 0x07, 0xC3, 0xA9, 0x21, 0x0A]),
        Some(false)
    );
    let mut g8 = vec![0x41; 130];
    g8.push(0x0A);
    assert_eq!(feed(&g8), Some(false));
}

#[test]
fn partial_round_trip_and_bad_entries() {
    let t = partial_token().unwrap();
    assert_eq!(t.len(), 12);
    assert!(
        t.bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
    );
    let json = r#"[{"Folder":"C:\\Users\\test\\Downloads","Token":"0123456789ab","Since":"2026-12-27T08:05:03.1234567Z"},{"Folder":"/home/test/Downloads","Token":"0123456789AB","Since":"2026-12-27T08:05:03Z"},{"Folder":"","Token":"0123456789ab"},{"Token":"0123456789ab"},7]"#;
    let n = parse(json.as_bytes(), Source::File).unwrap();
    let list = read_partial(&n, &|_| 0).unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].token, "0123456789ab");
    let again = parse(write_partial(&list).as_bytes(), Source::File).unwrap();
    assert_eq!(read_partial(&again, &|_| 0).unwrap(), list);
    let n = parse(b"{}", Source::File).unwrap();
    assert!(read_partial(&n, &|_| 0).is_err());
}

#[test]
fn phone_address_picks_first_private_real_adapter() {
    let a = |l: &str, ip: [u8; 4]| (l.to_string(), ip.into(), [255, 255, 255, 0].into());
    let list = [
        a("Loopback", [127, 0, 0, 1]),
        a("vEthernet (WSL)", [172, 20, 0, 1]),
        a("Ethernet", [8, 8, 8, 8]),
        a("Wi-Fi", [192, 168, 1, 20]),
        a("Ethernet 2", [10, 0, 0, 5]),
    ];
    assert_eq!(phone_address(&list), Some([192, 168, 1, 20].into()));
    assert_eq!(phone_address(&list[..3]), None);
    assert_eq!(phone_address(&[a("eth0", [172, 32, 0, 1])]), None);
}

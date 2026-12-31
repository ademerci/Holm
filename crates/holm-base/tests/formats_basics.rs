//! The vectors of `docs/design/formats-basics.md`, by their IDs.

use holm_base::base64 as b64;
use holm_base::json::{self, DocFault, Encoder, Node, Record, Source, Writer, kind};
use holm_base::number::{write_f32, write_f64};
use holm_base::text::*;
use holm_base::time::{Time, Zone, ticks_of, ticks_to_wall};

// ---------------------------------------------------------------- section 2

#[test]
fn o1_order_by_utf16_units() {
    let mut v = vec!["\u{F000}", "😀", "a", "B", "é"];
    v.sort_by(|a, b| cmp_utf16(a, b));
    assert_eq!(v, ["B", "a", "é", "😀", "\u{F000}"]);
}

#[test]
fn f3_to_f7_file_decoding() {
    assert_eq!(decode_file(&[0xE2, 0x82, 0x61]), "\u{FFFD}a");
    assert_eq!(decode_file(&[0xED, 0xA0, 0x80]), "\u{FFFD}\u{FFFD}\u{FFFD}");
    assert_eq!(
        decode_file(&[0xFF, 0xFE, 0x00, 0xD8, 0x61, 0x00]),
        "\u{FFFD}a"
    );
    assert_eq!(decode_file(&[0xFF, 0xFE, 0x61, 0x00, 0x62]), "a\u{FFFD}");
    assert_eq!(
        decode_file(&[0xFF, 0xFE, 0, 0, 0x00, 0xD8, 0, 0]),
        "\u{FFFD}"
    );
    assert_eq!(decode_file(&[0xFF, 0xFE, 0, 0, 0x35, 0, 0, 0]), "5");
    assert_eq!(decode_file(&[0xEF, 0xBB, 0xBF, b'{', b'}']), "{}");
}

// ---------------------------------------------------------------- section 3

fn s(v: &str, e: Encoder) -> String {
    let mut o = String::new();
    json::write_str(&mut o, v, e);
    o
}

#[test]
fn e1_to_e18_escapes() {
    use Encoder::*;
    let cases: &[(&str, &str, &str)] = &[
        ("\"", r#""\u0022""#, r#""\"""#),
        ("\\", r#""\\""#, r#""\\""#),
        ("/", r#""/""#, r#""/""#),
        ("\u{8}\u{C}\n\r\t", r#""\b\f\n\r\t""#, r#""\b\f\n\r\t""#),
        ("\u{1}", r#""\u0001""#, r#""\u0001""#),
        ("\u{7F}", r#""\u007F""#, r#""\u007F""#),
        (
            "<>&'+`",
            r#""\u003C\u003E\u0026\u0027\u002B\u0060""#,
            "\"<>&'+`\"",
        ),
        ("é", r#""\u00E9""#, "\"é\""),
        ("😀", r#""\uD83D\uDE00""#, r#""\uD83D\uDE00""#),
        ("\u{2028}", r#""\u2028""#, r#""\u2028""#),
        ("\u{FEFF}", r#""\uFEFF""#, r#""\uFEFF""#),
        ("\u{E000}", r#""\uE000""#, r#""\uE000""#),
        ("❤", r#""\u2764""#, "\"❤\""),
        ("\u{A0}", r#""\u00A0""#, r#""\u00A0""#),
        ("\u{3000}", r#""\u3000""#, r#""\u3000""#),
        ("\u{FFFD}", r#""\uFFFD""#, "\"\u{FFFD}\""),
    ];
    for (v, d, r) in cases {
        assert_eq!(s(v, Default), *d, "default {v:?}");
        assert_eq!(s(v, Relaxed), *r, "relaxed {v:?}");
    }
    assert_eq!(s("é😀\"<", Utf8), "\"é😀\\u0022\\u003C\"");
}

#[test]
fn relaxed_table_spot_checks() {
    for c in [
        '\u{1680}', '\u{2000}', '\u{200A}', '\u{202F}', '\u{205F}', '\u{FFF0}', '\u{FFFF}',
        '\u{0378}',
    ] {
        assert!(
            s(&c.to_string(), Encoder::Relaxed).starts_with("\"\\u"),
            "{c:?}"
        );
    }
    for c in ['\u{2027}', '\u{2764}', '\u{FFFD}', '\u{D7FB}'] {
        assert_eq!(s(&c.to_string(), Encoder::Relaxed), format!("\"{c}\""));
    }
}

#[test]
fn e16_e17_records_and_e19_not_finite() {
    for enc in [Encoder::Default, Encoder::Relaxed] {
        let mut w = Writer::new(enc);
        w.begin_object()
            .name("A")
            .text("a")
            .name("L")
            .null()
            .name("N")
            .int(1)
            .name("D");
        w.double(2.5).unwrap().name("E").int(1).end_object();
        assert_eq!(w.finish(), r#"{"A":"a","L":null,"N":1,"D":2.5,"E":1}"#);
        let mut w = Writer::new(enc);
        w.begin_object()
            .name("a")
            .text("a")
            .name("n")
            .int(1)
            .name("d");
        w.double(2.5).unwrap().name("e").int(1).end_object();
        assert_eq!(w.finish(), r#"{"a":"a","n":1,"d":2.5,"e":1}"#);
        let mut w = Writer::new(enc);
        assert!(
            w.double(f64::NAN).is_err()
                && w.double(f64::INFINITY).is_err()
                && w.double(f64::NEG_INFINITY).is_err()
        );
        assert!(w.float(f32::NAN).is_err());
    }
    let mut w = Writer::new(Encoder::Default);
    w.begin_list()
        .begin_list()
        .end_list()
        .int(-5)
        .begin_object()
        .end_object()
        .end_list();
    assert_eq!(w.finish(), "[[],-5,{}]");
}

#[test]
fn kinds_3_4() {
    let g = json::Guid::parse("0F8FAD5B-D9CB-469F-A165-70867728950E").unwrap();
    let mut w = Writer::new(Encoder::Default);
    w.begin_list()
        .bytes(&[0xFB, 0xFF, 0xBF])
        .bytes(&[])
        .guid(&g)
        .boolean(true)
        .boolean(false)
        .end_list();
    assert_eq!(
        w.finish(),
        r#"["+/+/","","0f8fad5b-d9cb-469f-a165-70867728950e",true,false]"#
    );
    assert_eq!(s("+/+/", Encoder::Default), r#""\u002B/\u002B/""#);
}

#[test]
fn numbers_3_3() {
    let d = [
        (0.0, "0"),
        (1.0, "1"),
        (1e16, "10000000000000000"),
        (-0.0, "-0"),
        (1e17, "1E+17"),
        (1.2345678901234568E+17, "1.2345678901234568E+17"),
        (9e-5, "9E-05"),
        (1.5e-7, "1.5E-07"),
        (f64::MAX, "1.7976931348623157E+308"),
        (0.1, "0.1"),
        (0.0001, "0.0001"),
        (0.1 + 0.2, "0.30000000000000004"),
        (2.5, "2.5"),
        (-123.456, "-123.456"),
        (5e-324, "5E-324"),
    ];
    for (v, t) in d {
        assert_eq!(write_f64(v).unwrap(), t);
    }
    let f = [
        (100000000.0f32, "100000000"),
        (1e9, "1E+09"),
        (0.1, "0.1"),
        (9e-5, "9E-05"),
        (-0.0, "-0"),
    ];
    for (v, t) in f {
        assert_eq!(write_f32(v).unwrap(), t);
    }
    assert_eq!(write_f64(f64::NAN), None);
    // Round trip over many bit patterns.
    let mut x: u64 = 0x9E37_79B9_7F4A_7C15;
    for _ in 0..20000 {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        let v = f64::from_bits(x);
        if let Some(t) = write_f64(v) {
            assert_eq!(t.parse::<f64>().unwrap().to_bits(), v.to_bits(), "{t}");
        }
        let v = f32::from_bits(x as u32);
        if let Some(t) = write_f32(v) {
            assert_eq!(t.parse::<f32>().unwrap().to_bits(), v.to_bits(), "{t}");
        }
    }
}

// ---------------------------------------------------------------- section 4

/// Europe/Zurich: +01:00, +02:00 from the last Sunday of March to that of October, switching at 01:00 UTC.
fn zurich(wall: i64) -> i32 {
    let ticks = wall * 10_000 + holm_base::time::UNIX_TICKS;
    let t = Time {
        ticks,
        zone: Zone::Utc,
    }
    .write();
    let y: i64 = t
        .get(..4)
        .and_then(|s| s.parse().ok())
        .unwrap_or(1)
        .clamp(1, 9998);
    let last_sunday_1am = |m: i64| {
        let first_next = ticks_of(y, m + 1, 1, 1, 0, 0, 0).unwrap();
        let day = 864_000_000_000i64;
        let days = first_next.div_euclid(day); // days since 0001-01-01, a Monday
        let back = days.rem_euclid(7) + 1; // to the Sunday before
        ticks_to_wall(first_next - back * day)
    };
    if wall >= last_sunday_1am(3) && wall < last_sunday_1am(10) {
        120
    } else {
        60
    }
}

fn dto(t: &str) -> Option<String> {
    Time::read_offset(t, &zurich).map(|t| t.write())
}
fn dt(t: &str) -> Option<String> {
    Time::read_date_time(t, &zurich).map(|t| t.write())
}

#[test]
fn zurich_helper() {
    let w = |s: &str| Time::read_date_time(s, &zurich).unwrap().to_wall(&zurich);
    assert_eq!(zurich(w("2027-03-28T00:59:59Z")), 60);
    assert_eq!(zurich(w("2027-03-28T01:00:00Z")), 120);
    assert_eq!(zurich(w("2027-10-31T00:59:59Z")), 120);
    assert_eq!(zurich(w("2027-10-31T01:00:00Z")), 60);
}

#[test]
fn t1_to_t6_writing() {
    let t1 = ticks_of(2026, 12, 27, 8, 5, 3, 0).unwrap();
    let w = |ticks, zone| Time { ticks, zone }.write();
    assert_eq!(w(t1, Zone::Utc), "2026-12-27T08:05:03Z");
    assert_eq!(w(t1 + 1_234_500, Zone::Utc), "2026-12-27T08:05:03.12345Z");
    assert_eq!(w(t1, Zone::None), "2026-12-27T08:05:03");
    assert_eq!(w(t1, Zone::Offset(0)), "2026-12-27T08:05:03+00:00");
    assert_eq!(
        w(t1 + 1, Zone::Offset(0)),
        "2026-12-27T08:05:03.0000001+00:00"
    );
    assert_eq!(w(t1, Zone::Offset(60)), "2026-12-27T08:05:03+01:00");
    assert_eq!(w(t1, Zone::Offset(-330)), "2026-12-27T08:05:03-05:30");
}

#[test]
fn r1_to_r14_reading() {
    assert_eq!(
        Time::read_date_time("2027-01-15", &zurich),
        Some(Time {
            ticks: ticks_of(2027, 1, 15, 0, 0, 0, 0).unwrap(),
            zone: Zone::None
        })
    );
    assert_eq!(
        dto("2027-01-15T08:05").unwrap(),
        "2027-01-15T08:05:00+01:00"
    );
    let r3 = Time::read_date_time("2027-01-15T08:05:03.123456789Z", &zurich).unwrap();
    assert_eq!((r3.ticks % 10_000_000, r3.zone), (1_234_567, Zone::Utc));
    assert_eq!(
        dt("2027-01-15T08:05:03+14:00").unwrap(),
        "2027-01-14T19:05:03+01:00"
    );
    assert!(matches!(
        Time::read_date_time("2027-01-15T08:05:03+14:00", &zurich)
            .unwrap()
            .zone,
        Zone::Local(60)
    ));
    for bad in [
        "2027-01-15T08:05:03+0100",
        "2027-01-15t08:05:03Z",
        "2027-01-15T08:05:03z",
        "2027-01-15 08:05:03",
        "2027-01-15Z",
        "2027-01-15T08:05:03,5Z",
    ] {
        assert_eq!((dt(bad), dto(bad)), (None, None), "R5 {bad}");
    }
    for bad in [
        "2027-01-15T24:00:00",
        "2027-01-15T08:05:60",
        "2027-02-29",
        "0000-01-15",
        "2027-01-15T08:05:00+14:01",
        "0001-01-01T00:00:00+01:00",
        "9999-12-31T23:59:59-01:00",
    ] {
        assert_eq!((dt(bad), dto(bad)), (None, None), "R6 {bad}");
    }
    assert_eq!(dto("0001-01-01T00:00:00"), None);
    assert_eq!(dt("0001-01-01T00:00:00").unwrap(), "0001-01-01T00:00:00");
    assert_eq!(
        dto("2027-03-28T02:30:00").unwrap(),
        "2027-03-28T02:30:00+01:00"
    );
    assert_eq!(
        dto("2027-10-31T02:30:00").unwrap(),
        "2027-10-31T02:30:00+01:00"
    );
    assert_eq!(
        dt("2027-01-15T08:05:03.99999999Z").unwrap(),
        "2027-01-15T08:05:03.9999999Z"
    );
    assert_eq!(
        dt("2027-01-15T08:05:03+05:00").unwrap(),
        "2027-01-15T04:05:03+01:00"
    );
    assert_eq!(
        dto("2027-01-15T08:05:03Z").unwrap(),
        "2027-01-15T08:05:03+00:00"
    );
    assert_eq!(
        dt("2027-10-31T02:30:00+02:00").unwrap(),
        "2027-10-31T02:30:00+02:00"
    );
    assert_eq!(
        dt("2027-10-31T02:30:00+01:00").unwrap(),
        "2027-10-31T02:30:00+01:00"
    );
    assert_eq!(
        dt("2027-03-28T02:30:00+01:00").unwrap(),
        "2027-03-28T03:30:00+02:00"
    );
    assert_eq!(
        Time::read_date_time("2027-01-15T08:05:03.1234567890123456Z", &zurich)
            .unwrap()
            .ticks
            % 10_000_000,
        1_234_567
    );
    assert_eq!(dt("2027-01-15T08:05:03.12345678901234567Z"), None);
    assert_eq!(dt("2027-01-15T08:05:03+01:60"), None);
    assert_eq!(
        dt("9999-12-31T23:59:59+00:00").unwrap(),
        "9999-12-31T23:59:59.9999999+01:00"
    );
    assert_eq!(
        dto("9999-12-31T23:59:59+00:00").unwrap(),
        "9999-12-31T23:59:59+00:00"
    );
    // Round trips of item 2's form into the type that writes it.
    for t in [
        "2026-12-27T08:05:03Z",
        "2026-12-27T08:05:03",
        "2026-12-27T08:05:03.12345Z",
    ] {
        assert_eq!(dt(t).unwrap(), t);
    }
    assert_eq!(
        dto("2026-12-27T08:05:03.0000001+00:00").unwrap(),
        "2026-12-27T08:05:03.0000001+00:00"
    );
    // Wall rounds towards the past.
    let before = Time::read_date_time("1969-12-31T23:59:59.9999Z", &zurich).unwrap();
    assert_eq!(before.to_wall(&zurich), -1);
}

// ---------------------------------------------------------------- section 5

const ENUMS: &[(&str, i32)] = &[("One", 0), ("Two", 1)];

#[derive(Debug, Default, PartialEq)]
struct Rec {
    a: Option<String>,
    l: Option<Vec<i32>>,
    n: i32,
    d: f64,
    e: i32,
    m: Option<Vec<(String, i32)>>,
}

fn read_with(input: &[u8], src: Source, enums_text: bool) -> Result<Option<Rec>, String> {
    let doc = json::parse(input, src).map_err(|e| format!("{e:?}"))?;
    let Some(mut r) = Record::root(&doc).map_err(|e| format!("{e:?}"))? else {
        return Ok(None);
    };
    let mut rec = Rec::default();
    if let Some(v) = r.get("A", kind::text) {
        rec.a = v
    }
    if let Some(v) = r.get("L", kind::list(kind::int32)) {
        rec.l = v
    }
    if let Some(v) = r.get("N", kind::int32) {
        rec.n = v
    }
    if let Some(v) = r.get("D", kind::double) {
        rec.d = v
    }
    let e = if enums_text {
        r.get("E", kind::enum_text(ENUMS))
    } else {
        r.get("E", kind::enum_number)
    };
    if let Some(v) = e {
        rec.e = v
    }
    if let Some(v) = r.get("M", kind::dict(kind::int32)) {
        rec.m = v
    }
    let _ = r.get("B", kind::boolean);
    let _ = r.get("G", kind::guid);
    let _ = r.get("S", kind::record(|s| s.get("X", kind::int32)));
    if r.refused().is_empty() {
        Ok(Some(rec))
    } else {
        Err(format!("refused {:?}", r.refused()))
    }
}

fn read(input: &str) -> Result<Option<Rec>, String> {
    read_with(input.as_bytes(), Source::Network, false)
}
fn ok(input: &str) -> Rec {
    read(input)
        .unwrap_or_else(|e| panic!("{input}: {e}"))
        .unwrap()
}
fn refused(input: &str) {
    assert!(read(input).is_err(), "{input} should be refused");
}

#[test]
fn j_vectors() {
    assert_eq!(ok(r#"{"A":"x","A":"y"}"#).a.as_deref(), Some("y"));
    assert_eq!(ok(r#"{"Z":5,"A":"x"}"#).a.as_deref(), Some("x"));
    for j in [
        r#"{"N":1.0}"#,
        r#"{"N":1e2}"#,
        r#"{"N":"1"}"#,
        r#"{"N":2147483648}"#,
        r#"{"D":"1.5"}"#,
        r#"{"E":"Two"}"#,
    ] {
        refused(j);
    }
    assert_eq!(ok(r#"{"A":null}"#).a, None);
    assert_eq!(ok(r#"{"a":"x"}"#).a, None);
    assert_eq!(ok(r#"{"D":1E400}"#).d, f64::INFINITY);
    assert_eq!(ok(r#"{"E":7}"#).e, 7);
    for j in [
        r#"{"A":"x",}"#,
        r#"{/*c*/"A":"x"}"#,
        r#"{"N":null}"#,
        r#"{"A":1}"#,
        r#"{"a":"x"} x"#,
        r#"{"A":"\ud800"}"#,
    ] {
        refused(j);
    }
    assert_eq!(ok(r#"{"L":null}"#).l, None);
    assert!(read_with(&[0xEF, 0xBB, 0xBF, b'{', b'}'], Source::Network, false).is_err()); // J18
    assert!(read_with(&[0xEF, 0xBB, 0xBF, b'{', b'}'], Source::File, false).is_ok());
    assert!(read("{\"a\":\"x\"}\r\n ").is_ok()); // J19
    assert_eq!(ok(r#"{"N":-0}"#).n, 0);
    for j in [
        r#"{"N":01}"#,
        r#"{"A":'x'}"#,
        r#"{"N":"1","N":2}"#,
        r#"{"N":null,"N":1}"#,
        r#"{"\ud800":1}"#,
        r#"{"L":[null]}"#,
    ] {
        refused(j);
    }
    assert_eq!(ok(r#"{"Z":"\ud800","N":1}"#).n, 1); // J26
    for j in [r#"{"E":" two "}"#, r#"{"E":"1"}"#, r#"{"E":" +01 "}"#] {
        assert_eq!(
            read_with(j.as_bytes(), Source::Network, true)
                .unwrap()
                .unwrap()
                .e,
            1,
            "J28 {j}"
        );
    }
    refused(r#"{"S":{"\ud800":1}}"#); // J29
    assert_eq!(ok(r#"{"Z":{"\ud800":1},"N":1}"#).n, 1); // J30
    let m = ok(r#"{"M":{"a":1,"a":2,"A":3}}"#).m.unwrap();
    assert_eq!(m, [("a".to_owned(), 2), ("A".to_owned(), 3)]);
    refused(r#"{"M":{"a":"x","a":2}}"#);
    refused(r#"{"M":{"a":null}}"#);
    let deep = |n| format!("{{\"Z\":{}{}}}", "[".repeat(n), "]".repeat(n));
    assert!(read(&deep(63)).is_ok());
    assert_eq!(read(&deep(64)), Err("TooDeep".into()));
    // J33 to J35: byte FF in a network body.
    let net = |b: &[u8]| read_with(b, Source::Network, false);
    assert_eq!(net(b"{\"Z\":\"\xFF\",\"N\":1}").unwrap().unwrap().n, 1);
    assert_eq!(net(b"{\"\xFF\":1,\"N\":1}").unwrap().unwrap().n, 1);
    assert!(net(b"{\"A\":\"\xFF\"}").is_err());
    assert!(net(b"{\"N\":1}\xFF").is_err());
    for j in [r#"{"B":"true"}"#, r#"{"B":1}"#, r#"{"L":5}"#, r#"{"S":[]}"#] {
        refused(j);
    }
    assert!(read(r#"{"G":"0F8FAD5B-D9CB-469F-A165-70867728950E"}"#).is_ok()); // J37
    for j in [
        r#"{"G":"0f8fad5bd9cb469fa16570867728950e"}"#,
        r#"{"G":"{0f8fad5b-d9cb-469f-a165-70867728950e}"}"#,
        r#"{"G":" 0f8fad5b-d9cb-469f-a165-70867728950e"}"#,
    ] {
        refused(j);
    }
    for j in ["[]", "5", "\"x\"", "true"] {
        assert_eq!(read(j), Err("NotRecord".into()), "J38 {j}");
    }
    assert_eq!(read("null"), Ok(None));
    assert_eq!(ok(r#"{"M":null}"#).m, None); // J39
    assert_eq!(
        read_with(br#"{"E":"-1"}"#, Source::Network, true)
            .unwrap()
            .unwrap()
            .e,
        -1
    ); // J40
    for j in [r#"{"E":"2147483648"}"#, r#"{"E":""}"#] {
        assert!(
            read_with(j.as_bytes(), Source::Network, true).is_err(),
            "J40 {j}"
        );
    }
    refused(r#"{"M":{"\ud800":1}}"#); // J41
    assert!(net(b"{\"M\":{\"\xFF\":1}}").is_err());
    for b in [1u8, 9] {
        assert!(
            net(&[b"{\"A\":\"".as_slice(), &[b], b"\"}"].concat()).is_err(),
            "J42"
        );
        assert!(
            net(&[b"{\"Z\":\"".as_slice(), &[b], b"\"}"].concat()).is_err(),
            "J42"
        );
    }
    refused(r#"{"E":1.0}"#);
    refused(r#"{"E":1e0}"#);
    assert_eq!(ok(r#"{"E":-0}"#).e, 0);
}

#[test]
fn f1_f2_files() {
    let f1 = read_with(b"{\"A\":\"\xFF\"}", Source::File, false)
        .unwrap()
        .unwrap();
    assert_eq!(f1.a.as_deref(), Some("\u{FFFD}"));
    let mut f2 = vec![0xFF, 0xFE];
    f2.extend("{\"A\":\"é\"}".encode_utf16().flat_map(u16::to_le_bytes));
    assert_eq!(
        read_with(&f2, Source::File, false)
            .unwrap()
            .unwrap()
            .a
            .as_deref(),
        Some("é")
    );
}

#[test]
fn every_refused_member_is_reported_and_raw_text_kept() {
    let doc = json::parse(
        br#"{"N":"x","A":1,"D":1.50,"Z":{"q" : [1]}}"#,
        Source::Network,
    )
    .unwrap();
    let mut r = Record::root(&doc).unwrap().unwrap();
    assert_eq!(r.get("N", kind::int32), None);
    assert_eq!(r.get("A", kind::text), None);
    assert_eq!(r.refused(), ["N", "A"]);
    assert_eq!(r.raw("D"), Some("1.50"));
    assert_eq!(r.raw("Z"), Some(r#"{"q" : [1]}"#));
    let raw_bad: &Node = &doc;
    assert!(raw_bad.raw.starts_with('{'));
    assert!(matches!(
        json::parse(b"", Source::Network),
        Err(DocFault::Syntax(_))
    ));
}

// ---------------------------------------------------------------- section 6

#[test]
fn b_u_w_vectors() {
    let d = b64::decode;
    assert_eq!(d("+/+/").unwrap(), [0xFB, 0xFF, 0xBF]);
    assert_eq!(d("AQI=").unwrap(), [1, 2]);
    assert_eq!(d("AQI"), None);
    assert_eq!(d("AQI=="), None);
    assert_eq!(d("A Q\tI\r\n=").unwrap(), [1, 2]);
    assert_eq!(d("-_-_"), None);
    assert_eq!(d("AQJ=").unwrap(), [1, 2]);
    assert_eq!(d("AQ==").unwrap(), [1]);
    assert_eq!(d("AR==").unwrap(), [1]);
    assert_eq!(d("").unwrap(), []);
    for b in ["====", "A===", "AQI=AQI="] {
        assert_eq!(d(b), None, "B11 {b}");
    }
    let j = |t: &str| kind::bytes(&json::parse(t.as_bytes(), Source::Network).unwrap());
    assert_eq!(j("\"AQI=\""), Ok(Some(vec![1, 2])));
    assert!(j("\"AQI\"").is_err());
    assert_eq!(j("\"A QI=\""), Ok(Some(vec![1, 2])));
    assert!(j("\"AR==\"").is_err());
    assert!(j("\"-_-_\"").is_err());
    let u = b64::decode_url;
    assert_eq!(u("AQI").unwrap(), [1, 2]);
    assert_eq!(u("AQI=").unwrap(), [1, 2]);
    assert_eq!(u("-_-_").unwrap(), [0xFB, 0xFF, 0xBF]);
    assert_eq!(u("+/+/").unwrap(), [0xFB, 0xFF, 0xBF]);
    for b in ["A", "AQ I", " AQI", "AQ\nI", "AQI=\n"] {
        assert_eq!(u(b), None, "U {b:?}");
    }
    assert_eq!(u("AQ").unwrap(), [1]);
    assert_eq!(u("AQ==").unwrap(), [1]);
    assert_eq!(u("AR").unwrap(), [1]);
    assert_eq!(u("AQI=\n\n\n\n").unwrap(), [1, 2]);
    assert_eq!(
        (b64::encode(&[1, 2]), b64::encode_url(&[1, 2])),
        ("AQI=".into(), "AQI".into())
    );
    assert_eq!(
        (
            b64::encode(&[0xFB, 0xFF, 0xBF]),
            b64::encode_url(&[0xFB, 0xFF, 0xBF])
        ),
        ("+/+/".into(), "-_-_".into())
    );
    assert_eq!(b64::encode(&[]), "");
    // RFC 4648 section 10.
    for (i, (b, b32)) in [
        ("", ""),
        ("f", "MY"),
        ("fo", "MZXQ"),
        ("foo", "MZXW6"),
        ("foob", "MZXW6YQ"),
        ("fooba", "MZXW6YTB"),
        ("foobar", "MZXW6YTBOI"),
    ]
    .iter()
    .enumerate()
    {
        assert_eq!(b64::encode_base32(b.as_bytes()), *b32, "{i}");
        assert_eq!(
            b64::decode(&b64::encode(b.as_bytes())).unwrap(),
            b.as_bytes()
        );
    }
}

// ---------------------------------------------------------------- section 7

#[test]
fn l_vectors() {
    assert_eq!(length("\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}"), 1);
    assert_eq!(length("\u{1F1E8}\u{1F1ED}\u{1F1E9}\u{1F1EA}"), 2);
    assert_eq!(length("e\u{301}"), 1);
    assert_eq!(length("a\r\nb"), 3);
}

#[test]
fn c_vectors() {
    let fam = "\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}";
    assert_eq!(
        clean_line("  Hi\u{202E}there\n ", 32).as_deref(),
        Some("Hithere")
    );
    assert_eq!(
        clean_line("a\u{200D}b\u{200B}c", 32).as_deref(),
        Some("a\u{200D}bc")
    );
    assert_eq!(clean_line(&format!("{fam}x"), 1).as_deref(), Some(fam));
    assert_eq!(clean_line("ab cd", 3).as_deref(), Some("ab"));
    assert_eq!(clean_line("\u{7}\u{A0}", 5), None);
    assert_eq!(
        clean_line("x\u{E0041}y\u{E0100}z", 9).as_deref(),
        Some("xyz")
    );
    assert_eq!(clean_line("a\u{600}b", 9).as_deref(), Some("ab"));
    assert_eq!(clean_line("\u{1D173}q", 9).as_deref(), Some("\u{1D173}q"));
    assert_eq!(remove_unsafe("a\r\nb\rc\n", true, true), "a\nbc\n");
    assert_eq!(remove_unsafe("a\u{200D}b", false, false), "ab");
    for c in [
        '\u{85}', '\u{9F}', '\u{200E}', '\u{2069}', '\u{34F}', '\u{180E}', '\u{2064}', '\u{FFFB}',
        '\u{6DD}', '\u{70F}', '\u{891}', '\u{8E2}', '\u{206F}', '\u{AD}',
    ] {
        assert_eq!(remove_unsafe(&format!("a{c}"), false, true), "a", "{c:?}");
    }
}

#[test]
fn letters_7_4() {
    for u in [b'A' as u16, b'z' as u16, 0x01C5, 0x02B0, 0x05D0] {
        assert!(is_letter_unit(u), "{u:X}");
    }
    for u in [b'1' as u16, 0x2160, 0x0345, 0xD83D, 0xDE00, b' ' as u16] {
        assert!(!is_letter_unit(u), "{u:X}");
    }
    assert!(is_control('\u{9F}') && is_control('\u{0}') && !is_control('\u{A0}'));
}

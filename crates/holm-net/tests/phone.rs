//! The phone link's send side over loopback (`transfer.md` H.2 to H.6, H.12; tests BEA-020, BEA-029).

use holm_net::phone::{
    Event, Link, Route, SendFile, Unsatisfiable, open_type, parse_range, route, send_page,
};
use std::io::{Read, Write};
use std::net::{Ipv4Addr, TcpStream};
use std::sync::mpsc;
use std::time::Duration;

fn temp(tag: &str) -> std::path::PathBuf {
    let p = std::env::temp_dir().join(format!("holm-phone-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&p);
    std::fs::create_dir_all(&p).unwrap();
    p
}

fn split(url: &str) -> (String, String) {
    let rest = url.strip_prefix("http://").unwrap();
    let (base, path) = rest.split_once('/').unwrap();
    (base.to_string(), format!("/{path}"))
}

fn get(base: &str, req: &str) -> (u16, String, Vec<u8>) {
    let mut s = TcpStream::connect(base).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    s.write_all(req.as_bytes()).unwrap();
    let mut all = vec![];
    let _ = s.read_to_end(&mut all);
    let i = all.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
    let head = String::from_utf8(all[..i].to_vec()).unwrap();
    let code = head[9..12].parse().unwrap();
    (code, head, all[i + 4..].to_vec())
}

fn req(method: &str, path: &str, host: &str, extra: &str) -> String {
    format!("{method} {path} HTTP/1.1\r\nHost: {host}\r\n{extra}\r\n")
}

fn safe_headers(head: &str) {
    for h in [
        "Cache-Control: no-store",
        "X-Content-Type-Options: nosniff",
        "Referrer-Policy: no-referrer",
        "X-Frame-Options: DENY",
        "frame-ancestors 'none'",
    ] {
        assert!(head.contains(h), "{h} missing in {head}");
    }
}

#[test]
fn gate_order_and_routes() {
    let b = "192.168.1.2:5000";
    let r = |m, t, h: Option<&str>, o| route(m, t, h, o, b, "tok", 2);
    assert_eq!(r("GET", "/x/", Some(b), None), Err(404));
    assert_eq!(r("GET", "/tok/", Some("evil:5000"), None), Err(400));
    assert_eq!(r("GET", "/tok/", None, None), Err(400));
    assert_eq!(r("POST", "/tok/", Some(b), Some("http://evil")), Err(403));
    assert_eq!(r("POST", "/tok/up/0/0", Some(b), None), Err(404));
    assert_eq!(r("GET", "/tok/", Some(b), None), Ok(Route::Page));
    assert_eq!(
        r("GET", "/tok/f/1?open", Some(b), None),
        Ok(Route::File(1, true))
    );
    assert_eq!(r("GET", "/tok/f/2", Some(b), None), Err(404));
    assert_eq!(r("GET", "/tok/f/../0", Some(b), None), Err(404));
    assert_eq!(r("GET", "/tok/f/0?x", Some(b), None), Err(404));
    assert_eq!(r("GET", "/tok/page.html", Some(b), None), Err(404));
}

#[test]
fn types_and_ranges() {
    assert_eq!(open_type("A.JPG"), Some("image/jpeg"));
    assert_eq!(open_type("x.svg"), None);
    assert_eq!(open_type("page.html"), None);
    assert_eq!(parse_range(None, 10), Ok(None));
    assert_eq!(parse_range(Some("bytes=2-4"), 10), Ok(Some((2, 5))));
    assert_eq!(parse_range(Some("bytes=8-"), 10), Ok(Some((8, 10))));
    assert_eq!(parse_range(Some("bytes=-3"), 10), Ok(Some((7, 10))));
    assert_eq!(parse_range(Some("bytes=5-100"), 10), Ok(Some((5, 10))));
    assert_eq!(parse_range(Some("bytes=10-"), 10), Err(Unsatisfiable));
    assert_eq!(parse_range(Some("bytes=x-"), 10), Err(Unsatisfiable));
    assert_eq!(parse_range(Some("bytes=0-1,4-5"), 10), Ok(None));
}

#[test]
fn page_escapes_names() {
    let p = send_page(&[SendFile {
        path: "x".into(),
        name: "<script>.txt".into(),
        len: 3,
    }]);
    assert!(p.contains("&lt;script&gt;.txt") && !p.contains("<script>"));
    assert!(p.contains("1 file"));
}

#[test]
fn serves_files_by_index_over_loopback() {
    let t = temp("serve");
    let a = t.join("a.txt");
    let b = t.join("b.bin");
    std::fs::write(&a, b"hello world").unwrap();
    std::fs::write(&b, b"0123456789").unwrap();
    let files = vec![
        SendFile {
            path: a.clone(),
            name: "a.txt".into(),
            len: 11,
        },
        SendFile {
            path: b.clone(),
            name: "b.bin".into(),
            len: 10,
        },
    ];
    let (tx, rx) = mpsc::channel();
    let link = Link::open_send(Ipv4Addr::LOCALHOST, files, tx).unwrap();
    let (base, path) = split(&link.url);
    assert_eq!(path.len(), 1 + 22 + 1); // 16 bytes base64url

    let (c, h, body) = get(&base, &req("GET", &path, &base, ""));
    assert_eq!(c, 200);
    safe_headers(&h);
    assert!(h.contains("text/html; charset=utf-8"));
    assert!(String::from_utf8(body).unwrap().contains("2 files"));

    let (c, h, _) = get(&base, &req("GET", "/wrong/", &base, ""));
    assert_eq!(c, 404);
    safe_headers(&h);
    assert_eq!(get(&base, &req("GET", &path, "evil.example", "")).0, 400);
    let (c, h, _) = get(&base, &req("POST", &path, &base, "Origin: http://evil\r\n"));
    assert_eq!(c, 403);
    safe_headers(&h);

    let (c, h, body) = get(&base, &req("GET", &format!("{path}f/0?open"), &base, ""));
    assert_eq!((c, body.as_slice()), (200, &b"hello world"[..]));
    assert!(
        h.contains("text/plain; charset=utf-8") && h.contains("inline") && h.contains("sandbox")
    );
    let (_, h, _) = get(&base, &req("GET", &format!("{path}f/1?open"), &base, ""));
    assert!(h.contains("application/octet-stream") && h.contains("attachment"));

    // b.bin in two ranges that overlap: delivered once their union covers every byte.
    let (c, h, body) = get(
        &base,
        &req("GET", &format!("{path}f/1"), &base, "Range: bytes=0-5\r\n"),
    );
    assert_eq!((c, body.as_slice()), (206, &b"012345"[..]));
    assert!(h.contains("Content-Range: bytes 0-5/10"));
    let (c, _, body) = get(
        &base,
        &req("GET", &format!("{path}f/1"), &base, "Range: bytes=4-\r\n"),
    );
    assert_eq!((c, body.as_slice()), (206, &b"456789"[..]));
    assert_eq!(
        get(
            &base,
            &req("GET", &format!("{path}f/1"), &base, "Range: bytes=50-\r\n")
        )
        .0,
        416
    );

    let ev: Vec<Event> = rx.try_iter().collect();
    assert!(ev.contains(&Event::Visited));
    assert!(ev.contains(&Event::FileDelivered(0)));
    assert_eq!(
        ev.iter().filter(|e| **e == Event::FileDelivered(1)).count(),
        1
    );

    std::fs::remove_file(&a).unwrap();
    let (c, _, body) = get(&base, &req("GET", &format!("{path}f/0"), &base, ""));
    assert_eq!(
        (c, body.as_slice()),
        (410, &b"This file is no longer there"[..])
    );

    link.drain();
    assert_eq!(get(&base, &req("GET", &path, &base, "")).0, 404);
    link.close();
    assert!(TcpStream::connect(&base).is_err() || get_fails(&base));
    let _ = std::fs::remove_dir_all(&t);
}

fn get_fails(base: &str) -> bool {
    let Ok(mut s) = TcpStream::connect(base) else {
        return true;
    };
    s.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
    let _ = s.write_all(b"GET / HTTP/1.1\r\n\r\n");
    let mut b = [0u8; 1];
    !matches!(s.read(&mut b), Ok(1))
}

#[test]
fn four_idle_connections_per_address_before_the_token() {
    let t = temp("limit");
    let a = t.join("a.txt");
    std::fs::write(&a, b"x").unwrap();
    let (tx, _rx) = mpsc::channel();
    let link = Link::open_send(
        Ipv4Addr::LOCALHOST,
        vec![SendFile {
            path: a,
            name: "a.txt".into(),
            len: 1,
        }],
        tx,
    )
    .unwrap();
    let (base, path) = split(&link.url);
    let idle: Vec<TcpStream> = (0..4).map(|_| TcpStream::connect(&base).unwrap()).collect();
    std::thread::sleep(Duration::from_millis(400));
    // The fifth is closed without an answer.
    assert!(get_fails(&base));
    drop(idle);
    std::thread::sleep(Duration::from_millis(400));
    assert_eq!(get(&base, &req("GET", &path, &base, "")).0, 200);
    link.close();
    let _ = std::fs::remove_dir_all(&t);
}

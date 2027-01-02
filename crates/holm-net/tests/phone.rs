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

/// A computer side for the receive link: answers `/ask` with `yes` after `wait`, allows uploads up to `room` bytes,
/// and logs what happened.
struct FakeInbox {
    yes: bool,
    wait: Duration,
    log: std::sync::Mutex<Vec<String>>,
    saved: std::sync::Mutex<Vec<u8>>,
}

struct Sink<'a>(&'a FakeInbox);

impl Write for Sink<'static> {
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
        self.0.saved.lock().unwrap().extend_from_slice(b);
        Ok(b.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl holm_net::phone::Inbox for &'static FakeInbox {
    fn ask(
        &self,
        _: std::net::IpAddr,
        agent: &str,
        body: &[u8],
        left: &dyn Fn() -> bool,
    ) -> Result<u64, u16> {
        self.log
            .lock()
            .unwrap()
            .push(format!("ask {agent} {}", String::from_utf8_lossy(body)));
        let end = std::time::Instant::now() + self.wait;
        while std::time::Instant::now() < end {
            if left() {
                self.log.lock().unwrap().push("left".into());
                return Err(403);
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        if self.yes { Ok(7) } else { Err(403) }
    }
    fn start(
        &self,
        _: std::net::IpAddr,
        batch: u64,
        index: usize,
        name: &str,
        len: u64,
    ) -> Result<Box<dyn Write + Send>, u16> {
        self.log
            .lock()
            .unwrap()
            .push(format!("start {batch} {index} {name} {len}"));
        if name == "nope.exe" {
            return Err(403);
        }
        Ok(Box::new(Sink(self)))
    }
    fn end(
        &self,
        _: std::net::IpAddr,
        batch: u64,
        index: usize,
        name: &str,
        len: u64,
        saved: bool,
    ) -> bool {
        self.log
            .lock()
            .unwrap()
            .push(format!("end {batch} {index} {name} {len} {saved}"));
        saved
    }
}

fn inbox(yes: bool, wait: Duration) -> &'static FakeInbox {
    Box::leak(Box::new(FakeInbox {
        yes,
        wait,
        log: Default::default(),
        saved: Default::default(),
    }))
}

fn open_receive(i: &'static FakeInbox) -> (holm_net::phone::Link, String, String) {
    let (tx, _rx) = mpsc::channel();
    std::mem::forget(_rx);
    let link = Link::open_receive(Ipv4Addr::LOCALHOST, std::sync::Arc::new(i), tx).unwrap();
    let (base, path) = split(&link.url);
    (link, base, path)
}

#[test]
fn receive_routes() {
    use holm_net::phone::{RxRoute, route_receive};
    let b = "192.168.1.2:5000";
    let r = |m, t, o| route_receive(m, t, Some(b), o, b, "tok");
    assert_eq!(r("GET", "/tok/", None), Ok(RxRoute::Page));
    assert_eq!(r("GET", "/tok/app.js", None), Ok(RxRoute::Script));
    assert_eq!(r("POST", "/tok/ask", None), Ok(RxRoute::Ask));
    assert_eq!(r("GET", "/tok/ask", None), Err(404));
    assert_eq!(
        r(
            "POST",
            "/tok/up/3/1?name=a%20b.jpg",
            Some("http://192.168.1.2:5000")
        ),
        Ok(RxRoute::Up {
            batch: 3,
            index: 1,
            name: "a b.jpg".into()
        })
    );
    assert_eq!(
        r("POST", "/tok/up/3/1?name=a.jpg", Some("http://evil")),
        Err(403)
    );
    assert_eq!(r("POST", "/tok/up/3/1", None), Err(404));
    assert_eq!(r("POST", "/tok/up/x/1?name=a", None), Err(404));
    assert_eq!(r("GET", "/tok/f/0", None), Err(404));
    assert_eq!(
        route_receive("GET", "/tok/", Some("evil"), None, b, "tok"),
        Err(400)
    );
}

#[test]
fn receive_page_script_ask_and_upload() {
    let i = inbox(true, Duration::from_millis(100));
    let (_link, base, path) = open_receive(i);
    let (code, head, body) = get(&base, &req("GET", &path, &base, ""));
    assert_eq!(code, 200);
    safe_headers(&head);
    assert!(head.contains("script-src 'self'"));
    let page = String::from_utf8(body).unwrap();
    assert!(page.contains("Send to your computer") && page.contains("Choose photos or files"));
    let (code, _, js) = get(&base, &req("GET", &format!("{path}app.js"), &base, ""));
    assert_eq!(code, 200);
    assert!(String::from_utf8(js).unwrap().contains("fetch('ask'"));

    let batch = r#"{"count":1,"total":10,"names":["a.jpg"]}"#;
    let ask = req(
        "POST",
        &format!("{path}ask"),
        &base,
        &format!("User-Agent: Phone\r\nContent-Length: {}\r\n", batch.len()),
    ) + batch;
    let (code, _, body) = get(&base, &ask);
    assert_eq!((code, body), (200, br#"{"batch":7}"#.to_vec()));

    // A body longer than its Content-Length saves only the length.
    let up = req(
        "POST",
        &format!("{path}up/7/0?name=a.jpg"),
        &base,
        "Content-Length: 10\r\n",
    ) + "0123456789EXTRA";
    let (code, _, _) = get(&base, &up);
    assert_eq!(code, 200);
    assert_eq!(*i.saved.lock().unwrap(), b"0123456789");

    let chunked = req(
        "POST",
        &format!("{path}up/7/0?name=a.jpg"),
        &base,
        "Transfer-Encoding: chunked\r\n",
    );
    assert_eq!(get(&base, &chunked).0, 411);
    let none = req("POST", &format!("{path}up/7/0?name=a.jpg"), &base, "");
    assert_eq!(get(&base, &none).0, 411);
    let refused = req(
        "POST",
        &format!("{path}up/7/1?name=nope.exe"),
        &base,
        "Content-Length: 1\r\n",
    ) + "x";
    let (code, _, body) = get(&base, &refused);
    assert_eq!(
        (code, body),
        (403, holm_net::phone::NOT_ACCEPTED.as_bytes().to_vec())
    );

    // An upload that breaks off is not saved.
    let mut s = TcpStream::connect(&base).unwrap();
    s.write_all(
        (req(
            "POST",
            &format!("{path}up/7/0?name=a.jpg"),
            &base,
            "Content-Length: 10\r\n",
        ) + "0123")
            .as_bytes(),
    )
    .unwrap();
    drop(s);
    std::thread::sleep(Duration::from_millis(500));
    let log = i.log.lock().unwrap().clone();
    assert_eq!(
        log,
        [
            format!("ask Phone {batch}"),
            "start 7 0 a.jpg 10".into(),
            "end 7 0 a.jpg 10 true".into(),
            "start 7 1 nope.exe 1".into(),
            "start 7 0 a.jpg 10".into(),
            "end 7 0 a.jpg 10 false".into(),
        ]
    );
}

/// H.8: the phone leaving the page closes its `/ask`; the inbox sees `left` and withdraws the question.
#[test]
fn leaving_the_page_withdraws_the_question() {
    let i = inbox(true, Duration::from_secs(10));
    let (_link, base, path) = open_receive(i);
    let batch = r#"{"count":1,"total":1,"names":["a"]}"#;
    let mut s = TcpStream::connect(&base).unwrap();
    s.write_all(
        (req(
            "POST",
            &format!("{path}ask"),
            &base,
            &format!("Content-Length: {}\r\n", batch.len()),
        ) + batch)
            .as_bytes(),
    )
    .unwrap();
    std::thread::sleep(Duration::from_millis(300));
    drop(s);
    let t = std::time::Instant::now();
    while !i.log.lock().unwrap().contains(&"left".to_string()) {
        assert!(t.elapsed() < Duration::from_secs(3), "no Left");
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// H.7: an `/ask` body over 64 KiB is refused without a question.
#[test]
fn oversized_ask_is_refused() {
    let i = inbox(true, Duration::from_millis(0));
    let (_link, base, path) = open_receive(i);
    let ask = req(
        "POST",
        &format!("{path}ask"),
        &base,
        "Content-Length: 70000\r\n",
    );
    assert_eq!(get(&base, &ask).0, 403);
    assert!(i.log.lock().unwrap().is_empty());
}

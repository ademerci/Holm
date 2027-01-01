//! Tests of `docs/design/relay.md` (*Tests*) that belong to `holm-net`, against a small fake relay on loopback.
//! Nothing live is contacted (SRV-028).
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::{IpAddr, Ipv4Addr, TcpListener, TcpStream},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use holm_net::{dialler::*, relay::*};
use tungstenite::{Message, WebSocket, handshake::derive_accept_key, protocol::Role};

const INBOX: &str = "wnf-abcdefghijklmnopqrstuvwxyz";
const INVITE: &str = "holm-inv-abcdefghijklmnopqrst";
const TOKEN: &str = "0123456789abcdef0123456789abcdef";

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64
}

fn note(i: usize) -> String {
    // the form of relay contract 2.5: `wnf1 <key> <sealed>` (checked by holm-wire)
    format!(
        "wnf1 MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAE{} {}",
        "A".repeat(86),
        format!("{i:04}").repeat(8)
    )
}

type Seen = Vec<(String, String, Vec<(String, String)>)>;

#[derive(Default)]
struct Relay {
    /// method, path, headers
    seen: Mutex<Seen>,
    /// topic, id, time, text
    notes: Mutex<Vec<(String, String, i64, String)>>,
    /// The next answers to give instead of the usual one: status and body.
    answers: Mutex<Vec<(u16, String)>>,
    /// Close each follower with this frame after so long (ms).
    close_after: Mutex<Option<(u64, u16, String)>>,
    /// Do not answer pings.
    deaf: AtomicBool,
    next: AtomicU64,
}

fn refusal(code: u16, text: &str) -> (u16, String) {
    (code, format!("{{\"code\":{code},\"error\":\"{text}\"}}\n"))
}

impl Relay {
    fn start() -> (Arc<Relay>, u16) {
        let r = Arc::new(Relay::default());
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        let r2 = r.clone();
        thread::spawn(move || {
            for s in l.incoming().flatten() {
                let r = r2.clone();
                thread::spawn(move || r.serve(s));
            }
        });
        (r, port)
    }

    fn leave(&self, topic: &str, text: &str) -> String {
        let id = format!("id{:010}", self.next.fetch_add(1, Ordering::SeqCst));
        let t = now();
        self.notes
            .lock()
            .unwrap()
            .push((topic.into(), id.clone(), t, text.into()));
        format!(
            "{{\"id\":\"{id}\",\"time\":{t},\"event\":\"message\",\"topic\":\"{topic}\",\"message\":\"{text}\"}}"
        )
    }

    fn serve(&self, s: TcpStream) {
        let mut rd = BufReader::new(s.try_clone().unwrap());
        let mut w = s;
        loop {
            let mut first = String::new();
            if rd.read_line(&mut first).unwrap_or(0) == 0 {
                return;
            }
            let mut parts = first.split_whitespace();
            let method = parts.next().unwrap_or("").to_string();
            let path = parts.next().unwrap_or("").to_string();
            let mut headers = vec![];
            loop {
                let mut l = String::new();
                rd.read_line(&mut l).unwrap();
                let l = l.trim_end();
                if l.is_empty() {
                    break;
                }
                let (k, v) = l.split_once(':').unwrap();
                headers.push((k.trim().to_string(), v.trim().to_string()));
            }
            let h = |n: &str| {
                headers
                    .iter()
                    .find(|(k, _)| k.eq_ignore_ascii_case(n))
                    .map(|(_, v)| v.clone())
            };
            let mut body = vec![
                0u8;
                h("content-length")
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(0)
            ];
            rd.read_exact(&mut body).unwrap();
            self.seen
                .lock()
                .unwrap()
                .push((method.clone(), path.clone(), headers.clone()));
            let over = { self.answers.lock().unwrap().pop() };
            if let Some((status, b)) = over {
                let _ = write!(
                    w,
                    "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{b}",
                    b.len()
                );
                continue;
            }
            let topic = path
                .trim_start_matches('/')
                .split(['/', '?'])
                .next()
                .unwrap()
                .to_string();
            if method == "POST" {
                let line = self.leave(&topic, &String::from_utf8(body).unwrap());
                let _ = write!(
                    w,
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{line}\n",
                    line.len() + 1
                );
            } else if path.contains("/ws?") {
                let since: i64 = path.rsplit('=').next().unwrap().parse().unwrap();
                let key = h("sec-websocket-key").unwrap();
                let _ = write!(
                    w,
                    "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {}\r\n\r\n",
                    derive_accept_key(key.as_bytes())
                );
                return self.follower(
                    WebSocket::from_raw_socket(w, Role::Server, None),
                    &topic,
                    since,
                );
            } else if path.contains("poll=1") {
                let mut out = String::new();
                for (t, id, time, text) in self.notes.lock().unwrap().iter() {
                    if *t == topic {
                        out += &format!(
                            "{{\"id\":\"{id}\",\"time\":{time},\"event\":\"message\",\"message\":\"{text}\"}}\n"
                        );
                    }
                }
                // chunked, as a real server may send it
                let _ = write!(
                    w,
                    "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n{:x}\r\n{out}\r\n0\r\n\r\n",
                    out.len()
                );
            } else {
                // own server follow (O2): a stream of lines
                let _ = write!(w, "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n");
                let open = format!("{{\"event\":\"open\",\"time\":{}}}\n", now());
                let _ = write!(w, "{:x}\r\n{open}\r\n", open.len());
                let mut sent = 0;
                let start = Instant::now();
                while start.elapsed() < Duration::from_secs(5) {
                    let lines: Vec<String> = {
                        let n = self.notes.lock().unwrap();
                        n.iter()
                            .filter(|x| x.0 == topic)
                            .skip(sent)
                            .map(|(_, id, time, text)| {
                                format!("{{\"id\":\"{id}\",\"time\":{time},\"event\":\"message\",\"message\":\"{text}\"}}\n")
                            })
                            .collect()
                    };
                    for l in lines {
                        sent += 1;
                        if write!(w, "{:x}\r\n{l}\r\n", l.len()).is_err() {
                            return;
                        }
                    }
                    thread::sleep(Duration::from_millis(20));
                }
                return;
            }
        }
    }

    fn follower(&self, mut ws: WebSocket<TcpStream>, topic: &str, since: i64) {
        ws.get_ref()
            .set_read_timeout(Some(Duration::from_millis(20)))
            .unwrap();
        let open = format!(
            "{{\"id\":\"open00000001\",\"time\":{},\"event\":\"open\",\"topic\":\"{topic}\"}}",
            now()
        );
        ws.send(Message::text(open)).unwrap();
        let start = Instant::now();
        let mut sent = 0;
        loop {
            let lines: Vec<String> = {
                let n = self.notes.lock().unwrap();
                n.iter()
                    .filter(|x| x.0 == topic && x.2 >= since)
                    .skip(sent)
                    .map(|(_, id, time, text)| {
                        format!("{{\"id\":\"{id}\",\"time\":{time},\"event\":\"message\",\"message\":\"{text}\"}}")
                    })
                    .collect()
            };
            for l in lines {
                sent += 1;
                if ws.send(Message::text(l)).is_err() {
                    return;
                }
            }
            if let Some((ms, code, reason)) = self.close_after.lock().unwrap().clone()
                && start.elapsed() >= Duration::from_millis(ms)
            {
                let _ = ws.close(Some(tungstenite::protocol::CloseFrame {
                    code: code.into(),
                    reason: reason.into(),
                }));
                let _ = ws.flush();
                return;
            }
            if self.deaf.load(Ordering::Relaxed) {
                thread::sleep(Duration::from_millis(20));
                continue;
            }
            match ws.read() {
                Ok(Message::Close(_)) | Err(tungstenite::Error::ConnectionClosed) => return,
                Ok(_) => {
                    let _ = ws.flush();
                }
                Err(tungstenite::Error::Io(e))
                    if matches!(
                        e.kind(),
                        std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                    ) => {}
                Err(_) => return,
            }
        }
    }
}

fn client(port: u16) -> (RelayClient, Arc<AtomicU64>, Arc<Mutex<Vec<String>>>) {
    let dev = format!("http://127.0.0.1:{port}");
    let d = Dialler::new(Parts {
        proxy: Arc::new(|_| ProxyAnswer::Direct),
        interfaces: Arc::new(|| {
            vec![(
                IpAddr::V4(Ipv4Addr::LOCALHOST),
                IpAddr::V4(Ipv4Addr::new(255, 0, 0, 0)),
            )]
        }),
        wire: Arc::new(SystemWire),
        test_roots: vec![],
        build: Build::Dev,
        dev: vec![(Service::Relay, dev.clone()), (Service::Ntfy, dev)],
    })
    .unwrap();
    d.set_settings(NetSettings {
        allow_legacy_ntfy: true,
        air_drop: true,
        ..Default::default()
    });
    let mono = Arc::new(AtomicU64::new(1_000));
    let m = mono.clone();
    let log = Arc::new(Mutex::new(vec![]));
    let l = log.clone();
    let c = RelayClient::new(
        Arc::new(d),
        "3.0.0-beta.2",
        Arc::new(move || m.load(Ordering::SeqCst)),
        Arc::new(now),
        Arc::new(move |s| l.lock().unwrap().push(s.to_string())),
    );
    (c, mono, log)
}

fn go() -> Arc<AtomicBool> {
    Arc::new(AtomicBool::new(false))
}

fn quick() -> FollowTimes {
    FollowTimes {
        open: Duration::from_secs(5),
        ping_after: Duration::from_millis(300),
        pong: Duration::from_millis(300),
        quiet: Duration::from_millis(200),
        quiet_most: Duration::from_secs(3),
        own_dead: Duration::from_secs(3),
        tick: Duration::from_millis(20),
    }
}

/// Runs a follower on its own thread; gives the events and the close.
fn follow_for(
    c: Arc<RelayClient>,
    base: Base,
    since: i64,
    times: FollowTimes,
    stop_after: Duration,
) -> (Vec<FollowEvent>, Closed) {
    let stop = go();
    let s = stop.clone();
    let h = thread::spawn(move || {
        let mut ev = vec![];
        let token = (base == Base::Relay).then_some(TOKEN);
        let closed = c.follow(&base, INBOX, token, Some(since), &s, &times, &mut |e| {
            ev.push(e)
        });
        (ev, closed)
    });
    let start = Instant::now();
    while !h.is_finished() && start.elapsed() < stop_after {
        thread::sleep(Duration::from_millis(10));
    }
    stop.store(true, Ordering::SeqCst);
    h.join().unwrap()
}

fn notes(ev: &[FollowEvent]) -> Vec<String> {
    ev.iter()
        .filter_map(|e| match e {
            FollowEvent::Note { note, .. } => Some(note.text.clone()),
            _ => None,
        })
        .collect()
}

/// T1, T2 (the part of this crate): every request has both headers in the exact form, no forbidden path, the read
/// token only on `/ws`, `Cache: no` only on live-only notes.
#[test]
fn every_request_has_the_exact_headers() {
    let (r, port) = Relay::start();
    let (c, _, _) = client(port);
    let c = Arc::new(c);
    assert_eq!(
        c.post(&Base::Relay, INBOX, &note(1), false, Class::Chat, &go()),
        Answer::Done(())
    );
    assert_eq!(
        c.post(&Base::Relay, INBOX, &note(2), true, Class::Presence, &go()),
        Answer::Done(())
    );
    let card = format!("hinv1 {}", "B".repeat(60));
    let _ = c.post(&Base::Relay, INVITE, &card, false, Class::Profile, &go());
    let _ = c.poll(INVITE, &go());
    follow_for(
        c.clone(),
        Base::Relay,
        now() - 60,
        quick(),
        Duration::from_millis(400),
    );
    let seen = r.seen.lock().unwrap().clone();
    assert!(seen.len() >= 4);
    for (method, path, headers) in &seen {
        for banned in ["/", "/robots.txt", "/.well-known/security.txt", "/admin"] {
            assert_ne!(path, banned);
        }
        let get = |n: &str| {
            headers
                .iter()
                .filter(|(k, _)| k.eq_ignore_ascii_case(n))
                .map(|(_, v)| v.as_str())
                .collect::<Vec<_>>()
        };
        assert_eq!(get("User-Agent"), ["Holm-Friends/1"], "{path}");
        assert_eq!(
            get("X-Holm-Client"),
            [holm_wire::relay::client_version("3.0.0-beta.2").as_str()],
            "{path}"
        );
        let ws = path.contains("/ws?");
        assert_eq!(!get("X-Holm-Read-Token").is_empty(), ws, "{path}");
        for forbidden in ["Cookie", "Authorization", "Origin", "Referer"] {
            assert!(get(forbidden).is_empty());
        }
        if method == "POST" {
            let live = headers.iter().any(|(k, v)| k == "Cache" && v == "no");
            let body_two = r.notes.lock().unwrap().iter().any(|n| n.3 == note(2));
            assert!(body_two);
            let _ = live;
        }
    }
    let caches = seen
        .iter()
        .filter(|(_, _, h)| h.iter().any(|(k, v)| k == "Cache" && v == "no"))
        .count();
    assert_eq!(caches, 1, "only the live-only note");
}

/// T3: requests that fail the form checks never leave (nothing reaches the relay) and count as `Bug`.
#[test]
fn malformed_requests_are_refused_before_sending() {
    let (r, port) = Relay::start();
    let (c, _, log) = client(port);
    let bad = [
        ("wnf-SHOUTING0000000000000000", note(1)),
        (INBOX, "hello".to_string()),
        (INBOX, format!(" {}", note(1))),
        (INBOX, format!("{}\n", note(1))),
        (INBOX, format!("wnf1 {}", "A".repeat(5000))),
        ("robots.txt", note(1)),
        (INVITE, note(1)),
        (INBOX, format!("hinv1 {}", "B".repeat(60))),
    ];
    for (topic, n) in bad {
        assert_eq!(
            c.post(&Base::Relay, topic, &n, false, Class::Chat, &go()),
            Answer::Failed(PostError::Bug),
            "{topic} {n:.20}"
        );
    }
    assert_eq!(
        c.poll(INBOX, &go()),
        Answer::Failed(PostError::Bug),
        "the own inbox is never polled"
    );
    let closed = c.follow(
        &Base::Relay,
        INVITE,
        Some(TOKEN),
        Some(1),
        &go(),
        &quick(),
        &mut |_| {},
    );
    assert_eq!(closed.code, CloseCode::Bug, "invites are never followed");
    let closed = c.follow(
        &Base::Relay,
        INBOX,
        Some("short"),
        Some(1),
        &go(),
        &quick(),
        &mut |_| {},
    );
    assert_eq!(closed.code, CloseCode::Bug);
    assert!(r.seen.lock().unwrap().is_empty());
    assert!(!log.lock().unwrap().is_empty(), "an error.log line each");
}

/// T4 on the wire: 25 notes in one minute, 16 reach the relay, the rest get `Later` and none is lost.
#[test]
fn twenty_five_notes_sixteen_leave() {
    let (r, port) = Relay::start();
    let (c, mono, _) = client(port);
    let mut waiting = vec![];
    for i in 0..25 {
        match c.post(&Base::Relay, INBOX, &note(i), false, Class::Chat, &go()) {
            Answer::Done(()) => {}
            Answer::Later {
                at,
                scope: None,
                status: None,
            } => waiting.push((i, at)),
            a => panic!("{a:?}"),
        }
    }
    assert_eq!(r.notes.lock().unwrap().len(), 16);
    assert_eq!(waiting.len(), 9);
    mono.store(
        waiting.iter().map(|w| w.1).max().unwrap() + 60_000,
        Ordering::SeqCst,
    );
    for (i, _) in waiting {
        assert_eq!(
            c.post(&Base::Relay, INBOX, &note(i), false, Class::Chat, &go()),
            Answer::Done(())
        );
    }
    assert_eq!(r.notes.lock().unwrap().len(), 25);
}

/// G3 on the wire: a 429 pauses its scope and tells the status; a malformed-request refusal stops posting; 5xx
/// pauses nothing.
#[test]
fn answers_of_the_relay() {
    let (r, port) = Relay::start();
    let (c, _, _) = client(port);
    r.answers.lock().unwrap().push(refusal(
        429,
        "too many kept notes from this address to this inbox",
    ));
    let a = c.post(&Base::Relay, INBOX, &note(1), false, Class::Chat, &go());
    assert!(
        matches!(
            a,
            Answer::Later {
                scope: Some(Scope::Topic(_)),
                status: Some(429),
                ..
            }
        ),
        "{a:?}"
    );
    assert_eq!(c.pauses().len(), 1);
    // held by the pause: nothing sent
    let before = r.seen.lock().unwrap().len();
    assert!(matches!(
        c.post(&Base::Relay, INBOX, &note(2), false, Class::Chat, &go()),
        Answer::Later { status: None, .. }
    ));
    assert_eq!(r.seen.lock().unwrap().len(), before);
    // 5xx
    r.answers
        .lock()
        .unwrap()
        .push(refusal(500, "internal error"));
    assert_eq!(
        c.poll(INVITE, &go()),
        Answer::Failed(PostError::Status(500))
    );
    assert!(matches!(c.poll(INVITE, &go()), Answer::Done(_)));
    // malformed
    let other = "wnf-bbcdefghijklmnopqrstuvwxyz";
    r.answers
        .lock()
        .unwrap()
        .push(refusal(400, "not a Holm note"));
    assert_eq!(
        c.post(&Base::Relay, other, &note(3), false, Class::Chat, &go()),
        Answer::Failed(PostError::Stopped)
    );
    assert_eq!(
        c.post(&Base::Relay, other, &note(4), false, Class::Chat, &go()),
        Answer::Failed(PostError::Stopped)
    );
    assert!(
        matches!(c.poll(INVITE, &go()), Answer::Done(_)),
        "polls go on"
    );
}

/// V2, V3: invite cards come back newest first, and only `hinv1` lines.
#[test]
fn invite_cards_newest_first() {
    let (r, port) = Relay::start();
    let (c, _, _) = client(port);
    for i in 0..3 {
        r.leave(INVITE, &format!("hinv1 card{i}{}", "C".repeat(30)));
    }
    r.leave(INVITE, "wnf1 not a card");
    assert_eq!(
        c.poll(INVITE, &go()),
        Answer::Done(
            (0..3)
                .rev()
                .map(|i| format!("hinv1 card{i}{}", "C".repeat(30)))
                .collect()
        )
    );
}

/// T6, T14: a kept note, then connect, then a note left afterwards: each comes once, `Opened` first, `Quiet` once
/// after the burst; a quiet line with pings answered stays the same connection.
#[test]
fn follower_catch_up_and_live() {
    let (r, port) = Relay::start();
    let (c, _, _) = client(port);
    let c = Arc::new(c);
    r.leave(INBOX, &note(1));
    let r2 = r.clone();
    thread::spawn(move || {
        thread::sleep(Duration::from_millis(900));
        r2.leave(INBOX, &note(2));
    });
    let (ev, closed) = follow_for(
        c.clone(),
        Base::Relay,
        now() - 60,
        quick(),
        Duration::from_millis(1800),
    );
    assert!(matches!(ev[0], FollowEvent::Opened { .. }), "{ev:?}");
    assert_eq!(notes(&ev), [note(1), note(2)]);
    assert_eq!(ev.iter().filter(|e| **e == FollowEvent::Quiet).count(), 1);
    // quiet for several ping rounds and still the same connection: closed by our own stop
    assert_eq!(closed.code, CloseCode::Code(1000, String::new()));
    assert!(closed.held_ms >= 1500);
    assert!(closed.relay_now > 0);
    // the next connection from the position: the relay sends the same-second note again (skipped by id in core)
    let (ev, _) = follow_for(
        c,
        Base::Relay,
        now() + 10_000,
        quick(),
        Duration::from_millis(300),
    );
    assert!(notes(&ev).is_empty());
}

/// R3: no pong within the wait ends the connection as a network timeout.
#[test]
fn no_pong_ends_the_connection() {
    let (r, port) = Relay::start();
    let (c, _, _) = client(port);
    r.deaf.store(true, Ordering::SeqCst);
    let (_, closed) = follow_for(
        Arc::new(c),
        Base::Relay,
        now(),
        quick(),
        Duration::from_secs(4),
    );
    assert_eq!(
        closed.code,
        CloseCode::Network(std::io::ErrorKind::TimedOut)
    );
}

/// R7, C1: the relay's close frames reach the core with code, reason and how long the connection held; 1008 stops.
#[test]
fn close_frames_are_reported() {
    let (r, port) = Relay::start();
    let (c, _, _) = client(port);
    let c = Arc::new(c);
    *r.close_after.lock().unwrap() = Some((300, 4001, "rebound".into()));
    let (_, closed) = follow_for(
        c.clone(),
        Base::Relay,
        now(),
        quick(),
        Duration::from_secs(3),
    );
    assert_eq!(closed.code, CloseCode::Code(4001, "rebound".into()));
    assert!(!closed.stopped);
    *r.close_after.lock().unwrap() = Some((100, 1008, "listen only".into()));
    let (_, closed) = follow_for(c, Base::Relay, now(), quick(), Duration::from_secs(3));
    assert!(closed.stopped);
}

/// T5 (this crate's part), G3: a refused opening reports status and text; 401 starts no pause; 429 "too many
/// followers" pauses only the follower, so the next opening is `NotYet`.
#[test]
fn refused_openings() {
    let (r, port) = Relay::start();
    let (c, _, _) = client(port);
    let c = Arc::new(c);
    r.answers.lock().unwrap().push(refusal(401, "unauthorized"));
    let (_, closed) = follow_for(
        c.clone(),
        Base::Relay,
        now(),
        quick(),
        Duration::from_secs(3),
    );
    assert_eq!(
        closed.code,
        CloseCode::Refused(401, Some("unauthorized".into()))
    );
    assert_eq!(closed.pause, None);
    r.answers
        .lock()
        .unwrap()
        .push(refusal(429, "too many followers"));
    let (_, closed) = follow_for(
        c.clone(),
        Base::Relay,
        now(),
        quick(),
        Duration::from_secs(3),
    );
    assert!(matches!(closed.pause, Some((Scope::Follow, _))));
    let (_, closed) = follow_for(
        c.clone(),
        Base::Relay,
        now(),
        quick(),
        Duration::from_secs(3),
    );
    assert!(matches!(closed.code, CloseCode::NotYet(_)));
    // posts go on
    assert_eq!(
        c.post(&Base::Relay, INBOX, &note(1), false, Class::Chat, &go()),
        Answer::Done(())
    );
}

/// C2: while cut off, posts and polls fail as offline without a byte sent, one opening an hour passes.
#[test]
fn cut_off_on_the_wire() {
    let (r, port) = Relay::start();
    let (c, _, _) = client(port);
    let c = Arc::new(c);
    c.set_cut_off(true);
    assert_eq!(
        c.post(&Base::Relay, INBOX, &note(1), false, Class::Chat, &go()),
        Answer::Failed(PostError::Network)
    );
    assert_eq!(c.poll(INVITE, &go()), Answer::Failed(PostError::Network));
    assert!(r.seen.lock().unwrap().is_empty());
    let (ev, _) = follow_for(
        c.clone(),
        Base::Relay,
        now(),
        quick(),
        Duration::from_millis(300),
    );
    assert!(matches!(ev[0], FollowEvent::Opened { .. }));
    let (_, closed) = follow_for(c, Base::Relay, now(), quick(), Duration::from_millis(300));
    assert!(matches!(closed.code, CloseCode::NotYet(_)));
}

/// T16 (this crate's part): O1, O2 against a local ntfy-style server: no read token, no relay pause, notes come
/// as lines; a 429 is a plain failure.
#[test]
fn own_server_post_and_follow() {
    let (r, port) = Relay::start();
    let (c, _, _) = client(port);
    let c = Arc::new(c);
    assert_eq!(
        c.post(&Base::Ntfy, INBOX, &note(1), false, Class::Chat, &go()),
        Answer::Done(())
    );
    r.answers
        .lock()
        .unwrap()
        .push(refusal(429, "too many notes, wait a minute"));
    assert_eq!(
        c.post(&Base::Ntfy, INBOX, &note(2), false, Class::Chat, &go()),
        Answer::Failed(PostError::Status(429))
    );
    assert!(c.pauses().is_empty(), "no relay pause");
    let (ev, closed) = follow_for(c, Base::Ntfy, 0, quick(), Duration::from_millis(800));
    assert!(matches!(ev[0], FollowEvent::Opened { .. }));
    assert_eq!(notes(&ev), [note(1)]);
    assert_eq!(ev.iter().filter(|e| **e == FollowEvent::Quiet).count(), 1);
    assert!(closed.relay_now > 0, "the open line's time counts");
    let seen = r.seen.lock().unwrap();
    assert!(
        seen.iter()
            .all(|(_, _, h)| !h.iter().any(|(k, _)| k == "X-Holm-Read-Token"))
    );
}

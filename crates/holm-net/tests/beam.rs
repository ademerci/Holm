//! `transfer.md` Tests: two Sessions through a local test relay that pairs by token (architecture 8.1), never the
//! public relay; `formats-transfer.md` 4.6 on a real channel.

use holm_net::beam::{End, Target, clean_partial, meet, receive, send};
use holm_wire::transfer::{Channel, Offer, OfferFile, Role, ShareSecret, channel_keys};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::thread;
use std::time::Duration;

/// Pairs the first two connections whose greetings name the same token and copies bytes between them.
fn test_relay() -> u16 {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    thread::spawn(move || {
        let mut waiting: Vec<(String, TcpStream)> = Vec::new();
        for s in l.incoming().flatten() {
            let mut line = String::new();
            BufReader::new(s.try_clone().unwrap())
                .read_line(&mut line)
                .unwrap();
            let token = line.split(' ').nth(2).unwrap_or("").to_string();
            if let Some(i) = waiting.iter().position(|(t, _)| *t == token) {
                let (_, mut a) = waiting.remove(i);
                let mut b = s;
                a.write_all(b"ok\n").unwrap();
                b.write_all(b"ok\n").unwrap();
                let (mut a2, mut b2) = (a.try_clone().unwrap(), b.try_clone().unwrap());
                thread::spawn(move || {
                    let _ = std::io::copy(&mut a, &mut b2);
                    let _ = b2.shutdown(std::net::Shutdown::Write);
                });
                thread::spawn(move || {
                    let _ = std::io::copy(&mut b, &mut a2);
                    let _ = a2.shutdown(std::net::Shutdown::Write);
                });
            } else {
                waiting.push((token, s));
            }
        }
    });
    port
}

fn channel(port: u16, secret: [u8; 16], role: Role) -> Channel<TcpStream, TcpStream> {
    let keys = channel_keys(ShareSecret::from_bytes(secret).channel()).unwrap();
    let token = *keys.meeting_token().unwrap();
    let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(30))).unwrap();
    let side = [role as u8; 8];
    assert!(meet(&mut s, &token, &side));
    Channel::new(keys, role, s.try_clone().unwrap(), s)
}

fn folder(name: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!("holm-beam-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&p);
    std::fs::create_dir_all(&p).unwrap();
    p
}

fn files_offer(files: &[(&str, &[u8])], text: bool) -> Offer {
    Offer {
        sender: Some("Lena".into()),
        files: files
            .iter()
            .map(|(n, b)| OfferFile {
                name: Some(n.to_string()),
                size: b.len() as i64,
            })
            .collect(),
        text,
    }
}

/// Runs a sender and a receiver; `data` is what the sender's files really hold (may differ from the offer).
fn run(offer: Offer, data: Vec<Vec<u8>>, dir: PathBuf, yes: bool, memory: bool) -> (End, End) {
    let port = test_relay();
    let secret = *ShareSecret::random().unwrap().expose();
    let rx = thread::spawn(move || {
        let ch = channel(port, secret, Role::Responder);
        let t = Target {
            folder: &dir,
            token: "0123456789ab",
            text_to_memory: memory,
            linux: cfg!(target_os = "linux"),
        };
        receive(&ch, &t, |_| yes)
    });
    let ch = channel(port, secret, Role::Initiator);
    let mut readers: Vec<std::io::Cursor<Vec<u8>>> =
        data.into_iter().map(std::io::Cursor::new).collect();
    let mut refs: Vec<&mut dyn Read> = readers.iter_mut().map(|r| r as &mut dyn Read).collect();
    let s = send(&ch, &offer, &mut refs);
    drop(ch);
    (s, rx.join().unwrap())
}

#[test]
fn friend_path_accept_identical_bytes() {
    let dir = folder("accept");
    std::fs::write(dir.join("a.txt"), b"old").unwrap();
    let big: Vec<u8> = (0..200_000u32).map(|i| (i % 251) as u8).collect();
    let offer = files_offer(
        &[
            ("a.txt", b"hello"),
            ("b c.pdf", b""),
            ("..\\x\\big.bin", &big),
        ],
        false,
    );
    let (s, r) = run(
        offer,
        vec![b"hello".to_vec(), vec![], big.clone()],
        dir.clone(),
        true,
        false,
    );
    assert_eq!(s, End::Sent);
    let End::Received { saved, text: None } = r else {
        panic!("{r:?}")
    };
    let names: Vec<_> = saved
        .iter()
        .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
        .collect();
    assert_eq!(names, ["a (1).txt", "b c.pdf", "big.bin"]);
    assert_eq!(std::fs::read(dir.join("a.txt")).unwrap(), b"old");
    assert_eq!(std::fs::read(&saved[0]).unwrap(), b"hello");
    assert_eq!(std::fs::read(&saved[1]).unwrap(), b"");
    assert_eq!(std::fs::read(&saved[2]).unwrap(), big);
    assert!(
        !std::fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .any(|e| e.file_name().to_string_lossy().ends_with(".tmp"))
    );
}

#[test]
fn decline_leaves_downloads_unchanged() {
    let dir = folder("decline");
    let (s, r) = run(
        files_offer(&[("a.txt", b"hello")], false),
        vec![b"hello".to_vec()],
        dir.clone(),
        false,
        false,
    );
    assert_eq!((s, r), (End::Declined, End::Declined));
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);
}

#[test]
fn file_ending_early_leaves_nothing() {
    let dir = folder("short");
    let offer = files_offer(&[("a.txt", b"12345"), ("b.txt", b"1234567890")], false);
    let (s, r) = run(
        offer,
        vec![b"12345".to_vec(), b"123".to_vec()],
        dir.clone(),
        true,
        false,
    );
    assert_eq!((s, r), (End::FileShort(1), End::Failed));
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);
}

#[test]
fn growing_file_sends_offered_size() {
    let dir = folder("grow");
    let (s, r) = run(
        files_offer(&[("log.txt", b"12345")], false),
        vec![b"1234567".to_vec()],
        dir.clone(),
        true,
        false,
    );
    assert_eq!(s, End::Sent);
    let End::Received { saved, .. } = r else {
        panic!()
    };
    assert_eq!(std::fs::read(&saved[0]).unwrap(), b"12345");
}

#[test]
fn text_to_memory_and_as_file() {
    let t = "hällo 😀\r\nzwei\n".as_bytes().to_vec();
    let offer = files_offer(&[("beam-k3j2x0a1b2c.txt", &t)], true);
    let (s, r) = run(offer.clone(), vec![t.clone()], folder("text-m"), true, true);
    assert_eq!(
        (s, r),
        (
            End::Sent,
            End::Received {
                saved: vec![],
                text: Some(t.clone())
            }
        )
    );
    let dir = folder("text-f");
    let (_, r) = run(offer, vec![t.clone()], dir, true, false);
    let End::Received { saved, .. } = r else {
        panic!()
    };
    assert_eq!(saved[0].file_name().unwrap(), "beam-k3j2x0a1b2c.txt");
    assert_eq!(std::fs::read(&saved[0]).unwrap(), t);
}

#[test]
fn wrong_messages_on_a_raw_channel() {
    // receiver side: data beyond the offered size, then a Cancelled; each leaves nothing
    for (msgs, want) in [
        (
            vec![vec![3u8, b'a', b'b', b'c', b'd', b'e', b'f']],
            End::Failed,
        ),
        (vec![vec![3u8]], End::Failed),
        (vec![vec![5u8]], End::Failed),
        (vec![b"\x03hello".to_vec(), vec![4, 0]], End::Failed),
        (vec![vec![6u8]], End::SenderCancelled),
        (vec![b"\x03hello".to_vec(), vec![6]], End::SenderCancelled),
    ] {
        let dir = folder("raw");
        let port = test_relay();
        let secret = *ShareSecret::random().unwrap().expose();
        let d2 = dir.clone();
        let rx = thread::spawn(move || {
            let ch = channel(port, secret, Role::Responder);
            let t = Target {
                folder: &d2,
                token: "0123456789ab",
                text_to_memory: false,
                linux: false,
            };
            receive(&ch, &t, |_| true)
        });
        let ch = channel(port, secret, Role::Initiator);
        let mut m = vec![1u8];
        m.extend(br#"{"Files":[{"Name":"a.txt","Size":5}]}"#);
        ch.send(&m).unwrap();
        assert_eq!(ch.receive().unwrap(), [2, 1]);
        for m in msgs {
            ch.send(&m).unwrap();
        }
        assert_eq!(rx.join().unwrap(), want);
        drop(ch);
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);
    }
    // a first message that is not an Offer (R9): no Answer
    let port = test_relay();
    let secret = *ShareSecret::random().unwrap().expose();
    let dir = folder("r9");
    let rx = thread::spawn(move || {
        let ch = channel(port, secret, Role::Responder);
        let t = Target {
            folder: &dir,
            token: "0123456789ab",
            text_to_memory: false,
            linux: false,
        };
        receive(&ch, &t, |_| panic!("asked"))
    });
    let ch = channel(port, secret, Role::Initiator);
    ch.send(&[6]).unwrap();
    assert_eq!(rx.join().unwrap(), End::BadOffer);
}

#[test]
fn meet_refuses_other_answers() {
    for answer in [&b"ok\r\n"[..], b"impatient\n", &[0x41; 200], b"o"] {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        let a = answer.to_vec();
        let h = thread::spawn(move || {
            let (mut s, _) = l.accept().unwrap();
            let mut line = [0u8; 104];
            s.read_exact(&mut line).unwrap();
            s.write_all(&a).unwrap();
        });
        let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
        assert!(!meet(&mut s, &[0; 32], &[0; 8]));
        h.join().unwrap();
    }
}

#[test]
fn kill_during_receive_cleans_only_token_files() {
    let dir = folder("r9clean");
    std::fs::write(dir.join("0-a.txt.0123456789ab.tmp"), b"x").unwrap();
    std::fs::write(dir.join("keep.tmp"), b"x").unwrap();
    std::fs::write(dir.join("0-a.txt.ffffffffffff.tmp"), b"x").unwrap();
    clean_partial(&dir, "0123456789ab");
    let mut left: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .flatten()
        .map(|e| e.file_name())
        .collect();
    left.sort();
    assert_eq!(left, ["0-a.txt.ffffffffffff.tmp", "keep.tmp"]);
}

fn relay_connect(port: u16) -> impl FnMut(std::time::Instant) -> std::io::Result<TcpStream> {
    move |end| {
        let s = TcpStream::connect(("127.0.0.1", port))?;
        s.set_read_timeout(Some(
            end.saturating_duration_since(std::time::Instant::now())
                .max(Duration::from_millis(10)),
        ))?;
        Ok(s)
    }
}

#[test]
fn wait_loop_meets_after_a_dropped_first_connection() {
    use holm_net::beam::meet_within;
    use std::sync::atomic::AtomicBool;
    // Drops the first connection, then pairs like the test relay.
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    let relay = test_relay();
    thread::spawn(move || {
        let mut first = true;
        for s in l.incoming().flatten() {
            if std::mem::take(&mut first) {
                drop(s);
                continue;
            }
            let mut r = TcpStream::connect(("127.0.0.1", relay)).unwrap();
            let (mut a, mut b) = (s.try_clone().unwrap(), r.try_clone().unwrap());
            thread::spawn(move || {
                let _ = std::io::copy(&mut a, &mut b);
            });
            let mut s2 = s;
            thread::spawn(move || {
                let _ = std::io::copy(&mut r, &mut s2);
            });
        }
    });
    let other = thread::spawn(move || {
        let mut s = TcpStream::connect(("127.0.0.1", relay)).unwrap();
        thread::sleep(Duration::from_millis(500));
        assert!(meet(&mut s, &[7; 32], &[2; 8]));
    });
    let (n, c) = (AtomicBool::new(false), AtomicBool::new(false));
    let t = std::time::Instant::now();
    let r = meet_within(
        &mut relay_connect(port),
        &[7; 32],
        &[1; 8],
        Duration::from_secs(10),
        false,
        &n,
        &c,
    );
    assert!(r.is_ok());
    assert!(
        t.elapsed() >= Duration::from_millis(2900),
        "retry waits 3 s"
    );
    other.join().unwrap();
}

#[test]
fn wait_loop_ends_as_nobody_came() {
    use holm_net::beam::{NotMet, meet_within};
    use std::sync::atomic::AtomicBool;
    let (n, c) = (AtomicBool::new(false), AtomicBool::new(false));
    // Port closed: never reached the relay.
    let closed = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let r = meet_within(
        &mut relay_connect(closed),
        &[1; 32],
        &[1; 8],
        Duration::from_secs(1),
        false,
        &n,
        &c,
    );
    assert_eq!(
        r.err(),
        Some(NotMet::NobodyCame {
            reached_relay: false
        })
    );
    // Relay answers but nobody pairs: reached.
    let relay = test_relay();
    let r = meet_within(
        &mut relay_connect(relay),
        &[2; 32],
        &[1; 8],
        Duration::from_secs(1),
        false,
        &n,
        &c,
    );
    assert_eq!(
        r.err(),
        Some(NotMet::NobodyCame {
            reached_relay: true
        })
    );
    // M.10: a used secret dials nothing.
    let mut dialled = false;
    let mut connect = |_| -> std::io::Result<TcpStream> {
        dialled = true;
        Err(std::io::ErrorKind::Other.into())
    };
    let r = meet_within(
        &mut connect,
        &[3; 32],
        &[1; 8],
        Duration::from_secs(1),
        true,
        &n,
        &c,
    );
    assert_eq!(
        r.err(),
        Some(NotMet::NobodyCame {
            reached_relay: true
        })
    );
    assert!(!dialled);
    // M.1: a refused address is not retried.
    let mut tries = 0;
    let mut connect = |_| -> std::io::Result<TcpStream> {
        tries += 1;
        Err(std::io::ErrorKind::PermissionDenied.into())
    };
    let r = meet_within(
        &mut connect,
        &[4; 32],
        &[1; 8],
        Duration::from_secs(10),
        false,
        &n,
        &c,
    );
    assert_eq!(r.err(), Some(NotMet::NotAllowed));
    assert_eq!(tries, 1);
}

#[test]
fn wait_loop_nudge_tries_again_at_once() {
    use holm_net::beam::meet_within;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    let (n, c) = (Arc::new(AtomicBool::new(false)), AtomicBool::new(false));
    let mut tries = 0;
    let n2 = n.clone();
    let mut connect = |_| -> std::io::Result<TcpStream> {
        tries += 1;
        let n3 = n2.clone();
        thread::spawn(move || {
            thread::sleep(Duration::from_millis(200));
            n3.store(true, Ordering::SeqCst);
        });
        Err(std::io::ErrorKind::Other.into())
    };
    let t = std::time::Instant::now();
    let _ = meet_within(
        &mut connect,
        &[5; 32],
        &[1; 8],
        Duration::from_millis(1500),
        false,
        &n,
        &c,
    );
    assert!(
        tries >= 3,
        "nudges cut the 3 s pause: {tries} tries in {:?}",
        t.elapsed()
    );
}

#[test]
fn receiver_retries_when_no_first_message_within_10_s() {
    use holm_net::beam::{Used, meet_as_receiver};
    use std::sync::atomic::AtomicBool;
    let relay = test_relay();
    // A silent partner meets first and says nothing; a second one meets later and writes.
    let silent = thread::spawn(move || {
        let mut s = TcpStream::connect(("127.0.0.1", relay)).unwrap();
        assert!(meet(&mut s, &[9; 32], &[2; 8]));
        thread::sleep(Duration::from_secs(12));
    });
    let talker = thread::spawn(move || {
        thread::sleep(Duration::from_secs(2));
        let mut s = TcpStream::connect(("127.0.0.1", relay)).unwrap();
        assert!(meet(&mut s, &[9; 32], &[3; 8]));
        s.write_all(b"x").unwrap();
        thread::sleep(Duration::from_secs(1));
    });
    thread::sleep(Duration::from_millis(300));
    let (n, c) = (AtomicBool::new(false), AtomicBool::new(false));
    let t = std::time::Instant::now();
    let mut tries = 0;
    let r = meet_as_receiver(
        &mut relay_connect(relay),
        &[9; 32],
        &[1; 8],
        Duration::from_secs(25),
        false,
        &n,
        &c,
        &mut |s: &mut TcpStream, until| {
            tries += 1;
            s.set_read_timeout(Some(
                until.saturating_duration_since(std::time::Instant::now()),
            ))
            .unwrap();
            matches!(s.peek(&mut [0u8]), Ok(1))
        },
    );
    assert!(r.is_ok());
    assert_eq!(tries, 2);
    assert!(
        t.elapsed() >= Duration::from_secs(9),
        "the first try got its full 10 s"
    );
    silent.join().unwrap();
    talker.join().unwrap();

    // M.7 past the wait: nobody came, relay reached.
    let relay2 = test_relay();
    let silent = thread::spawn(move || {
        let mut s = TcpStream::connect(("127.0.0.1", relay2)).unwrap();
        assert!(meet(&mut s, &[8; 32], &[2; 8]));
        thread::sleep(Duration::from_secs(11));
    });
    thread::sleep(Duration::from_millis(300));
    let r = meet_as_receiver(
        &mut relay_connect(relay2),
        &[8; 32],
        &[1; 8],
        Duration::from_secs(2),
        false,
        &n,
        &c,
        &mut |s: &mut TcpStream, until| {
            s.set_read_timeout(Some(
                until.saturating_duration_since(std::time::Instant::now()),
            ))
            .unwrap();
            matches!(s.peek(&mut [0u8]), Ok(1))
        },
    );
    assert_eq!(
        r.err(),
        Some(holm_net::beam::NotMet::NobodyCame {
            reached_relay: true
        })
    );
    silent.join().unwrap();

    // M.10: a used secret dials nothing.
    let used = Used::default();
    assert!(!used.contains(&[1; 16]));
    used.add(&[1; 16]);
    assert!(used.contains(&[1; 16]));
    let r = meet_as_receiver(
        &mut |_| -> std::io::Result<TcpStream> { panic!("dialled") },
        &[8; 32],
        &[1; 8],
        Duration::from_secs(2),
        used.contains(&[1; 16]),
        &n,
        &c,
        &mut |_, _| true,
    );
    assert_eq!(
        r.err(),
        Some(holm_net::beam::NotMet::NobodyCame {
            reached_relay: true
        })
    );
}

/// M.5: a nudge while a try is open (the relay holds it without an answer) shuts that try and dials again at once.
#[test]
fn nudge_shuts_the_open_try() {
    use holm_net::beam::{NotMet, meet_within};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    let seen = Arc::new(AtomicUsize::new(0));
    let s2 = seen.clone();
    thread::spawn(move || {
        let mut held = vec![];
        for s in l.incoming().flatten() {
            s2.fetch_add(1, Ordering::SeqCst);
            held.push(s); // never answers
        }
    });
    let (n, c) = (
        Arc::new(AtomicBool::new(false)),
        Arc::new(AtomicBool::new(false)),
    );
    let (n2, c2, s3) = (n.clone(), c.clone(), seen.clone());
    thread::spawn(move || {
        while s3.load(Ordering::SeqCst) < 1 {
            thread::sleep(Duration::from_millis(10));
        }
        thread::sleep(Duration::from_millis(300));
        n2.store(true, Ordering::SeqCst);
        while s3.load(Ordering::SeqCst) < 2 {
            thread::sleep(Duration::from_millis(10));
        }
        thread::sleep(Duration::from_millis(300));
        c2.store(true, Ordering::SeqCst);
    });
    let t = std::time::Instant::now();
    let r = meet_within(
        &mut relay_connect(port),
        &[9; 32],
        &[1; 8],
        Duration::from_secs(20),
        false,
        &n,
        &c,
    );
    assert_eq!(r.err(), Some(NotMet::Cancelled));
    assert_eq!(seen.load(Ordering::SeqCst), 2);
    assert!(t.elapsed() < Duration::from_secs(3), "{:?}", t.elapsed());
}

fn transit_dialler(port: u16) -> holm_net::dialler::Dialler {
    use holm_net::dialler::{Build, Dialler, Parts, ProxyAnswer, Service, SystemWire};
    use std::net::{IpAddr, Ipv4Addr};
    use std::sync::Arc;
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
        dev: vec![(Service::Transit, format!("127.0.0.1:{port}"))],
    })
    .unwrap();
    d.set_settings(holm_net::dialler::NetSettings {
        air_drop: true,
        ..Default::default()
    });
    d
}

/// M.1 to M.3 through the dialler: the dev transit relay meets; a private address is refused once, not retried.
#[test]
fn transit_connect_meets_through_the_dialler() {
    use holm_net::beam::{NotMet, meet_within, transit_connect};
    use holm_net::dialler::{Service, Target};
    use std::sync::atomic::AtomicBool;
    let relay = test_relay();
    let d = transit_dialler(relay);
    let other = thread::spawn(move || {
        let mut s = TcpStream::connect(("127.0.0.1", relay)).unwrap();
        assert!(meet(&mut s, &[4; 32], &[2; 8]));
    });
    let (n, c) = (AtomicBool::new(false), AtomicBool::new(false));
    let target = Target::Host {
        host: "transit.magic-wormhole.io".into(),
        port: 4001,
    };
    let mut connect = transit_connect(&d, Service::Transit, target, &n, &c);
    let r = meet_within(
        &mut connect,
        &[4; 32],
        &[1; 8],
        Duration::from_secs(10),
        false,
        &n,
        &c,
    );
    assert!(r.is_ok());
    other.join().unwrap();

    let target = Target::Host {
        host: "10.1.2.3".into(),
        port: 4001,
    };
    let mut connect = transit_connect(&d, Service::OwnTransit, target, &n, &c);
    let t = std::time::Instant::now();
    let r = meet_within(
        &mut connect,
        &[4; 32],
        &[1; 8],
        Duration::from_secs(10),
        false,
        &n,
        &c,
    );
    assert_eq!(r.err(), Some(NotMet::NotAllowed));
    assert!(t.elapsed() < Duration::from_secs(2));
}

/// S.7 write stall: after the yes the receiver stops reading; the sender's write timeout (90 s in the app,
/// `WRITE_STALL`; short here) ends the send as failed (`HM-R03`) instead of hanging.
#[test]
fn a_write_that_moves_nothing_ends_the_send() {
    use holm_net::beam::WRITE_STALL;
    use holm_wire::transfer::{ANSWER, read_offer};
    assert_eq!(WRITE_STALL, Duration::from_secs(90));
    let port = test_relay();
    let secret = *ShareSecret::random().unwrap().expose();
    let rx = thread::spawn(move || {
        let ch = channel(port, secret, Role::Responder);
        let m = ch.receive().unwrap();
        assert!(read_offer(&m).is_some());
        ch.send(&[ANSWER, 1]).unwrap();
        thread::sleep(Duration::from_secs(8)); // reads nothing more
        drop(ch);
    });
    let keys = channel_keys(ShareSecret::from_bytes(secret).channel()).unwrap();
    let token = *keys.meeting_token().unwrap();
    let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(30))).unwrap();
    assert!(meet(&mut s, &token, &[Role::Initiator as u8; 8]));
    s.set_write_timeout(Some(Duration::from_millis(500)))
        .unwrap();
    let ch = Channel::new(keys, Role::Initiator, s.try_clone().unwrap(), s);
    let big = 256 * 1024 * 1024;
    let offer = files_offer(&[("big.bin", &[])], false);
    let offer = Offer {
        files: vec![OfferFile {
            name: offer.files[0].name.clone(),
            size: big,
        }],
        ..offer
    };
    let mut zeros = std::io::repeat(0).take(big as u64);
    let t = std::time::Instant::now();
    let mut refs: Vec<&mut dyn Read> = vec![&mut zeros];
    assert_eq!(send(&ch, &offer, &mut refs), End::Failed);
    assert!(t.elapsed() < Duration::from_secs(7), "{:?}", t.elapsed());
    rx.join().unwrap();
}

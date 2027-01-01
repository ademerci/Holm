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

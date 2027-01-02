//! Nearby threads on loopback only (`transfer.md` N, `formats-transfer.md` 2, 2.6, `formats-channel.md` 6).

use holm_net::nearby::{Config, Event, Nearby};
use holm_wire::transfer::{
    Channel, CheckCode, NearbyExchange, Offer, OfferFile, Role, write_offer,
};
use std::io::{Read, Write};
use std::net::{Ipv4Addr, SocketAddrV4, TcpStream, UdpSocket};
use std::sync::mpsc;
use std::time::{Duration, Instant};

/// The sender's side of channel 6.2, by hand (for connections the tests shape themselves; `lan_dial` is the real one).
fn dial(to: SocketAddrV4) -> Result<(Channel<TcpStream, TcpStream>, CheckCode, TcpStream), ()> {
    let mut s = TcpStream::connect_timeout(&to.into(), Duration::from_secs(8)).map_err(|_| ())?;
    s.set_read_timeout(Some(Duration::from_secs(8))).unwrap();
    let (ex, own) = NearbyExchange::start(Role::Initiator).unwrap();
    s.write_all(&own).map_err(|_| ())?;
    let mut l = [0u8; 2];
    s.read_exact(&mut l).map_err(|_| ())?;
    let mut key = vec![0u8; NearbyExchange::peer_length(l).map_err(|_| ())?];
    s.read_exact(&mut key).map_err(|_| ())?;
    let (keys, check) = ex.finish(&key).map_err(|_| ())?;
    let ch = Channel::new(
        keys,
        Role::Initiator,
        s.try_clone().unwrap(),
        s.try_clone().unwrap(),
    );
    Ok((ch, check, s))
}

fn free_udp() -> (UdpSocket, u16) {
    let s = UdpSocket::bind("127.0.0.1:0").unwrap();
    s.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
    let p = s.local_addr().unwrap().port();
    (s, p)
}

fn start(name: Option<&str>) -> (Nearby, UdpSocket, u16, mpsc::Receiver<Event>) {
    let (peer, peer_port) = free_udp();
    let own_port = UdpSocket::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let (tx, rx) = mpsc::channel();
    let n = Nearby::start(
        Config {
            udp_port: own_port,
            to_port: peer_port,
            targets: vec![Ipv4Addr::LOCALHOST],
            name: name.map(Into::into),
        },
        tx,
    )
    .unwrap();
    (n, peer, own_port, rx)
}

fn text(s: &UdpSocket) -> String {
    let mut b = [0u8; 4096];
    let (n, _) = s.recv_from(&mut b).unwrap();
    String::from_utf8(b[..n].to_vec()).unwrap()
}

fn member<'a>(p: &'a str, m: &str) -> &'a str {
    let i = p.find(&format!("\"{m}\":")).unwrap() + m.len() + 3;
    let rest = &p[i..];
    let end = rest.find([',', '}']).unwrap();
    rest[..end].trim_matches('"')
}

#[test]
fn schedule_rename_and_bye() {
    let (n, peer, _, _rx) = start(Some("Zoë"));
    let t0 = Instant::now();
    let q1 = text(&peer);
    assert_eq!(member(&q1, "T"), "query");
    assert_eq!(member(&q1, "Name"), "Zo\\u00EB");
    assert_eq!(member(&q1, "Port"), n.tcp_port().to_string());
    let q2 = text(&peer);
    assert_eq!(member(&q2, "T"), "query");
    let gap = t0.elapsed();
    assert!(
        gap >= Duration::from_millis(800) && gap < Duration::from_secs(3),
        "{gap:?}"
    );
    let id = member(&q1, "Id").to_owned();
    assert_eq!(member(&q2, "Id"), id);

    n.query();
    assert_eq!(member(&text(&peer), "T"), "query");

    n.rename(Some("  Zoë ".into())); // the same cleaned name: nothing
    n.rename(Some("Lena".into()));
    let bye = text(&peer);
    assert_eq!(
        (member(&bye, "T"), member(&bye, "Id")),
        ("bye", id.as_str())
    );
    let q = text(&peer);
    assert_eq!((member(&q, "T"), member(&q, "Name")), ("query", "Lena"));
    let new_id = member(&q, "Id").to_owned();
    assert_ne!(new_id, id);
    n.stop();
    loop {
        let p = text(&peer);
        if member(&p, "T") == "bye" {
            assert_eq!(member(&p, "Id"), new_id);
            break;
        }
    }
}

#[test]
fn answers_and_table() {
    let (n, peer, own_port, rx) = start(None);
    let n1 = r#"{"App":"WinNotch","V":1,"T":"query","Id":"6f9619ff-8b86-d011-b42d-00c04fc964ff","Name":"Zo\u00EB","Port":50123}"#;
    peer.send_to(n1.as_bytes(), ("127.0.0.1", own_port))
        .unwrap();
    let mut hello = None;
    for _ in 0..5 {
        let p = text(&peer);
        if member(&p, "T") == "hello" {
            hello = Some(p);
            break;
        }
    }
    let hello = hello.expect("a hello");
    assert_eq!(member(&hello, "Name"), "Holm");
    let peers = loop {
        match rx.recv_timeout(Duration::from_secs(3)).unwrap() {
            Event::Peers(p) if !p.is_empty() => break p,
            _ => {}
        }
    };
    assert_eq!(peers[0].name, "Zoë");
    assert_eq!(peers[0].port, 50123);
    assert_eq!(peers[0].address, Ipv4Addr::LOCALHOST);
    let bye = n1.replace("\"query\"", "\"bye\"").replace("50123", "0");
    peer.send_to(bye.as_bytes(), ("127.0.0.1", own_port))
        .unwrap();
    loop {
        if let Event::Peers(p) = rx.recv_timeout(Duration::from_secs(3)).unwrap() {
            assert!(p.is_empty());
            break;
        }
    }
    n.stop();
}

fn offer() -> Offer {
    Offer {
        sender: Some("Lena".into()),
        files: vec![OfferFile {
            name: Some("a.txt".into()),
            size: 3,
        }],
        text: false,
    }
}

fn closed_without_byte(mut s: TcpStream) -> bool {
    s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    let mut b = [0u8; 1];
    matches!(s.read(&mut b), Ok(0) | Err(_))
}

fn next_offer(rx: &mpsc::Receiver<Event>) -> (u64, Offer, CheckCode) {
    loop {
        if let Event::Offer {
            conn,
            offer,
            check,
            address,
        } = rx.recv_timeout(Duration::from_secs(10)).unwrap()
        {
            assert_eq!(address, Ipv4Addr::LOCALHOST);
            return (conn, offer, check);
        }
    }
}

#[test]
fn lan_offer_take_drop_and_decline() {
    let (n, _peer, _, rx) = start(None);
    let to = SocketAddrV4::new(Ipv4Addr::LOCALHOST, n.tcp_port());

    let (ch, check, _s) = dial(to).unwrap();
    ch.send(&write_offer(&offer()).unwrap()).unwrap();
    let (conn, got, their) = next_offer(&rx);
    assert_eq!(got, offer());
    assert_eq!(check.text(), their.text(), "both sides show one check code");
    let lan = n.take(conn).expect("taken once");
    assert!(n.take(conn).is_none());
    lan.channel.send(&[2, 1]).unwrap();
    assert_eq!(ch.receive().unwrap(), vec![2, 1]);

    let (ch2, _, s2) = dial(to).unwrap();
    ch2.send(&write_offer(&offer()).unwrap()).unwrap();
    let (conn2, _, _) = next_offer(&rx);
    n.drop_conn(conn2);
    assert!(closed_without_byte(s2), "Drop closes without an Answer");

    // An invalid first frame: closed, no event.
    let (ch3, _, s3) = dial(to).unwrap();
    ch3.send(&[9, 9]).unwrap();
    assert!(closed_without_byte(s3));

    n.declined(Ipv4Addr::LOCALHOST);
    let s4 = TcpStream::connect(to).unwrap();
    assert!(closed_without_byte(s4), "60 s after a no");
    assert!(rx.try_iter().all(|e| !matches!(e, Event::Offer { .. })));
    n.stop();
}

#[test]
fn silent_connections_fill_four_places_for_20_s() {
    let (n, _peer, _, rx) = start(None);
    let to = SocketAddrV4::new(Ipv4Addr::LOCALHOST, n.tcp_port());
    let t0 = Instant::now();
    let silent: Vec<TcpStream> = (0..4).map(|_| TcpStream::connect(to).unwrap()).collect();
    std::thread::sleep(Duration::from_millis(300));
    assert!(
        closed_without_byte(TcpStream::connect(to).unwrap()),
        "a fifth is closed"
    );
    assert!(dial(to).is_err(), "no place for a real sender yet");
    for mut s in silent {
        s.set_read_timeout(Some(Duration::from_secs(25))).unwrap();
        let mut b = vec![0u8; 93];
        s.read_exact(&mut b).unwrap(); // the receiver's key, then nothing
        let mut one = [0u8; 1];
        assert!(matches!(s.read(&mut one), Ok(0) | Err(_)));
    }
    let waited = t0.elapsed();
    assert!(waited >= Duration::from_secs(19), "{waited:?}");
    let (ch, _, _s) = dial(to).expect("a place after 20 s");
    ch.send(&write_offer(&offer()).unwrap()).unwrap();
    next_offer(&rx);
    n.stop();
}

fn nearby_dialler(air_drop: bool) -> holm_net::dialler::Dialler {
    use holm_net::dialler::{Build, Dialler, NetSettings, Parts, ProxyAnswer, SystemWire};
    use std::net::IpAddr;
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
        dev: vec![],
    })
    .unwrap();
    d.set_settings(NetSettings {
        air_drop,
        ..Default::default()
    });
    d
}

/// `LanDial` (S.4, planner finding 11): through the dialler's `Nearby` row, split into halves, same check code both
/// sides; with AirDrop off the dialler refuses and nothing connects.
#[test]
fn lan_dial_goes_through_the_dialler() {
    use holm_net::nearby::lan_dial;
    use std::sync::Arc;
    use std::sync::atomic::AtomicBool;
    let (n, _peer, _, rx) = start(None);
    let cancel = Arc::new(AtomicBool::new(false));
    let d = nearby_dialler(true);
    let (ch, check) = lan_dial(&d, Ipv4Addr::LOCALHOST, n.tcp_port(), &cancel).expect("met");
    ch.send(&write_offer(&offer()).unwrap()).unwrap();
    let (conn, got, their) = next_offer(&rx);
    assert_eq!(got, offer());
    assert_eq!(check.text(), their.text());
    let lan = n.take(conn).unwrap();
    lan.channel.send(&[7]).unwrap();
    assert_eq!(ch.receive().unwrap(), vec![7]);

    let off = nearby_dialler(false);
    assert!(lan_dial(&off, Ipv4Addr::LOCALHOST, n.tcp_port(), &cancel).is_none());
    n.stop();
}

/// formats-transfer 6 (planner, 2.5 finding 10): on Linux another program with address and port reuse (as the
/// runtime of 2.10.1 sets them) and Holm both bind UDP 47811, in both start orders.
#[cfg(target_os = "linux")]
#[test]
fn port_47811_is_shared_in_both_orders() {
    use holm_wire::transfer::NEARBY_PORT;
    use socket2::{Domain, Protocol, Socket, Type};
    use std::net::SocketAddr;
    let other = || {
        let s = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP)).unwrap();
        s.set_reuse_address(true).unwrap();
        s.set_reuse_port(true).unwrap();
        s.bind(&SocketAddr::from((Ipv4Addr::UNSPECIFIED, NEARBY_PORT)).into())
            .map(|_| s)
    };
    let holm = || {
        Nearby::start(
            Config {
                udp_port: NEARBY_PORT,
                to_port: 9,
                targets: vec![],
                name: None,
            },
            mpsc::channel().0,
        )
    };
    let o = other().expect("other first");
    let n = holm().expect("Holm second");
    n.stop();
    drop(o);
    let n = holm().expect("Holm first");
    let o = other().expect("other second");
    drop(o);
    n.stop();
}

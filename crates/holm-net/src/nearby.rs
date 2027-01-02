//! Nearby (`transfer.md` N, `formats-transfer.md` 2, `formats-channel.md` 6): the UDP thread, the accept thread with
//! the gate of 2.6, and one thread per gated connection (key exchange and Offer within 20 s).

use holm_base::json::Guid;
use holm_wire::transfer::{
    Channel, ChannelKeys, CheckCode, NEARBY_PORT, NearbyExchange, NearbyTable, Offer, PacketKind,
    Peer, Role, is_local_source, random_bytes, read_offer, write_packet,
};
use std::collections::HashMap;
use std::io::{self, Read, Write};
use std::net::{Ipv4Addr, Shutdown, SocketAddr, SocketAddrV4, TcpListener, TcpStream, UdpSocket};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

const SECOND_QUERY: Duration = Duration::from_millis(900);
const EVERY: Duration = Duration::from_secs(30);
const TICK: Duration = Duration::from_millis(100);
const RECEIVER_WAIT: Duration = Duration::from_secs(20);
const PAUSE: Duration = Duration::from_secs(60);
const PENDING_MAX: usize = 4;

/// What Nearby tells the Desk.
#[derive(Debug)]
pub enum Event {
    /// The table changed (N.5).
    Peers(Vec<Peer>),
    /// A gated connection agreed a key and sent a valid Offer (N.7); `conn` is for `take` or `drop_conn`.
    Offer {
        conn: u64,
        address: Ipv4Addr,
        offer: Offer,
        check: CheckCode,
    },
}

/// Sockets and targets. `Config::new` is the real one; tests give another UDP port and loopback targets.
pub struct Config {
    pub udp_port: u16,
    /// The port `query` and `bye` go to.
    pub to_port: u16,
    /// Where `query` and `bye` go, each on `to_port`: `broadcast_targets` of the adapters (2.3).
    pub targets: Vec<Ipv4Addr>,
    pub name: Option<String>,
}

impl Config {
    pub fn new(targets: Vec<Ipv4Addr>, name: Option<String>) -> Config {
        Config {
            udp_port: NEARBY_PORT,
            to_port: NEARBY_PORT,
            targets,
            name,
        }
    }
}

/// The reader of a gated connection: each read must end before `until` (20 s from the accept, until `take`).
pub struct LanRead {
    s: TcpStream,
    until: Arc<Mutex<Option<Instant>>>,
}

impl Read for LanRead {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let until = *self.until.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(u) = until {
            let left = u.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(io::ErrorKind::TimedOut.into());
            }
            self.s.set_read_timeout(Some(left))?;
        }
        self.s.read(buf)
    }
}

pub type LanChannel = Channel<LanRead, TcpStream>;

/// A connection after its Offer: the Session begins by sending the Answer.
pub struct LanConn {
    pub channel: LanChannel,
    pub check: CheckCode,
    pub stream: TcpStream,
}

#[derive(Default)]
struct Gate {
    pending: Vec<Ipv4Addr>,
    paused: Vec<(Ipv4Addr, Instant)>,
}

impl Gate {
    /// 2.6: local, not paused, at most 4 before their Offer, 1 per address (4 from loopback).
    fn admit(&mut self, from: SocketAddr, now: Instant) -> Option<Ipv4Addr> {
        let a = is_local_source(from.ip())?;
        self.paused.retain(|(_, t)| now.duration_since(*t) < PAUSE);
        let same = self.pending.iter().filter(|&&p| p == a).count();
        let per = if a.is_loopback() { PENDING_MAX } else { 1 };
        if self.paused.iter().any(|(p, _)| *p == a)
            || self.pending.len() >= PENDING_MAX
            || same >= per
        {
            return None;
        }
        self.pending.push(a);
        Some(a)
    }

    fn leave(&mut self, a: Ipv4Addr) {
        if let Some(i) = self.pending.iter().position(|&p| p == a) {
            self.pending.swap_remove(i);
        }
    }
}

type Until = Arc<Mutex<Option<Instant>>>;

struct Shared {
    gate: Mutex<Gate>,
    conns: Mutex<HashMap<u64, (LanConn, Until)>>,
    next: AtomicU64,
    stop: AtomicBool,
    events: Mutex<mpsc::Sender<Event>>,
}

impl Shared {
    fn emit(&self, e: Event) {
        let _ = self
            .events
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .send(e);
    }
}

enum Cmd {
    Query,
    Rename(Option<String>),
    Stop,
}

/// Running nearby. `stop` sends `bye`, closes the sockets and the waiting connections.
pub struct Nearby {
    cmd: mpsc::Sender<Cmd>,
    shared: Arc<Shared>,
    tcp_port: u16,
    threads: Vec<JoinHandle<()>>,
}

fn new_id() -> Option<Guid> {
    let mut b = random_bytes::<16>().ok()?;
    b[6] = (b[6] & 0x0F) | 0x40;
    b[8] = (b[8] & 0x3F) | 0x80;
    Some(Guid(b))
}

fn udp_socket(port: u16) -> io::Result<UdpSocket> {
    use socket2::{Domain, Protocol, Socket, Type};
    let s = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP))?;
    s.set_reuse_address(true)?;
    // formats-transfer 2.1: a second program may share 47811 on Linux (socket2 `all`, crates.md O1).
    #[cfg(target_os = "linux")]
    s.set_reuse_port(true)?;
    s.set_broadcast(true)?;
    s.bind(&SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, port).into())?;
    let u: UdpSocket = s.into();
    u.set_read_timeout(Some(TICK))?;
    Ok(u)
}

impl Nearby {
    /// N.1, N.2: `Err` is `NearbyDown` (UDP port taken, no TCP listener, or no random id).
    pub fn start(config: Config, events: mpsc::Sender<Event>) -> io::Result<Nearby> {
        let udp = udp_socket(config.udp_port)?;
        let listener = {
            use socket2::{Domain, Protocol, Socket, Type};
            let s = Socket::new(Domain::IPV4, Type::STREAM, Some(Protocol::TCP))?;
            s.bind(&SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, 0).into())?;
            s.listen(4)?;
            TcpListener::from(s)
        };
        listener.set_nonblocking(true)?; // polled every 100 ms, so `stop` needs no connection of its own
        let tcp_port = listener.local_addr()?.port();
        let id = new_id().ok_or_else(|| io::Error::other("random"))?;
        let shared = Arc::new(Shared {
            gate: Mutex::default(),
            conns: Mutex::default(),
            next: AtomicU64::new(1),
            stop: AtomicBool::new(false),
            events: Mutex::new(events),
        });
        let (cmd, rx) = mpsc::channel();
        let sh = shared.clone();
        let u = std::thread::spawn(move || udp_loop(udp, config, tcp_port, id, rx, &sh));
        let sh = shared.clone();
        let a = std::thread::spawn(move || accept_loop(listener, &sh));
        Ok(Nearby {
            cmd,
            shared,
            tcp_port,
            threads: vec![u, a],
        })
    }

    pub fn tcp_port(&self) -> u16 {
        self.tcp_port
    }

    /// N.3: addresses changed or the share view opened.
    pub fn query(&self) {
        let _ = self.cmd.send(Cmd::Query);
    }

    /// N.4: the profile name changed.
    pub fn rename(&self, name: Option<String>) {
        let _ = self.cmd.send(Cmd::Rename(name));
    }

    /// N.7 `Declined { address }`: 60 s of closed connections for that address.
    pub fn declined(&self, address: Ipv4Addr) {
        self.shared
            .gate
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .paused
            .push((address, Instant::now()));
    }

    /// `Start { meeter: LanAccepted { conn } }`: the connection leaves Nearby, without its 20 s limit.
    pub fn take(&self, conn: u64) -> Option<LanConn> {
        let (c, until) = self
            .shared
            .conns
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&conn)?;
        *until.lock().unwrap_or_else(|e| e.into_inner()) = None;
        let _ = c.stream.set_read_timeout(None);
        Some(c)
    }

    /// `Drop { conn }`: closed without an Answer.
    pub fn drop_conn(&self, conn: u64) {
        if let Some(c) = self.take(conn) {
            let _ = c.stream.shutdown(Shutdown::Both);
        }
    }

    /// Beam off or `Ending`: `bye`, Off.
    pub fn stop(mut self) {
        self.shared.stop.store(true, Ordering::SeqCst);
        let _ = self.cmd.send(Cmd::Stop);
        for t in self.threads.drain(..) {
            let _ = t.join();
        }
        for (_, (c, _)) in self
            .shared
            .conns
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .drain()
        {
            let _ = c.stream.shutdown(Shutdown::Both);
        }
    }
}

fn udp_loop(
    udp: UdpSocket,
    config: Config,
    port: u16,
    mut id: Guid,
    rx: mpsc::Receiver<Cmd>,
    sh: &Shared,
) {
    let base = Instant::now();
    let now_ms = || base.elapsed().as_millis() as i64;
    let mut name = config.name;
    let mut table = NearbyTable::new(id);
    let send_all = |kind, id: &Guid, name: &Option<String>| {
        let p = write_packet(kind, id, name.as_deref(), port);
        for t in &config.targets {
            let _ = udp.send_to(&p, (*t, config.to_port)); // a failed target is skipped (2.3)
        }
    };
    let mut second = Some(Instant::now() + SECOND_QUERY);
    let mut next = Instant::now() + SECOND_QUERY + EVERY;
    send_all(PacketKind::Query, &id, &name);
    let mut shown: Vec<Peer> = Vec::new();
    let mut buf = [0u8; 2049];
    loop {
        while let Ok(c) = rx.try_recv() {
            match c {
                Cmd::Query => send_all(PacketKind::Query, &id, &name),
                Cmd::Rename(n) => {
                    if write_packet(PacketKind::Query, &id, n.as_deref(), port)
                        != write_packet(PacketKind::Query, &id, name.as_deref(), port)
                    {
                        send_all(PacketKind::Bye, &id, &name);
                        let Some(fresh) = new_id() else { continue };
                        id = fresh;
                        name = n;
                        table.set_own(id);
                        send_all(PacketKind::Query, &id, &name);
                        second = Some(Instant::now() + SECOND_QUERY);
                        next = Instant::now() + SECOND_QUERY + EVERY;
                    } else {
                        name = n;
                    }
                }
                Cmd::Stop => {
                    send_all(PacketKind::Bye, &id, &name);
                    return;
                }
            }
        }
        let now = Instant::now();
        if second.is_some_and(|s| now >= s) {
            second = None;
            send_all(PacketKind::Query, &id, &name);
        }
        if now >= next {
            next += EVERY;
            table.drop_old(now_ms());
            send_all(PacketKind::Query, &id, &name);
        }
        match udp.recv_from(&mut buf) {
            Ok((n, from)) if n <= 2048 => {
                if let Some(to) = table.receive(&buf[..n], from, now_ms()) {
                    let _ = udp.send_to(
                        &write_packet(PacketKind::Hello, &id, name.as_deref(), port),
                        to,
                    );
                }
            }
            Ok(_) => {}
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                ) => {}
            Err(_) => std::thread::sleep(TICK), // 2.1: made again after 100 ms
        }
        table.drop_old(now_ms());
        if table.peers() != shown.as_slice() {
            shown = table.peers().to_vec();
            sh.emit(Event::Peers(shown.clone()));
        }
    }
}

fn accept_loop(listener: TcpListener, sh: &Arc<Shared>) {
    while !sh.stop.load(Ordering::SeqCst) {
        let Ok((s, from)) = listener.accept() else {
            std::thread::sleep(TICK);
            continue;
        };
        if s.set_nonblocking(false).is_err() {
            continue;
        }
        let accepted = Instant::now();
        let admitted = sh
            .gate
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .admit(from, accepted);
        let Some(addr) = admitted else {
            drop(s); // closed without a byte
            continue;
        };
        let sh = sh.clone();
        std::thread::spawn(move || {
            let got = greet(s, accepted + RECEIVER_WAIT);
            sh.gate
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .leave(addr);
            if let Some((conn, until, offer)) = got {
                if sh.stop.load(Ordering::SeqCst) {
                    return;
                }
                let n = sh.next.fetch_add(1, Ordering::SeqCst);
                let check = conn.check;
                sh.conns
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .insert(n, (conn, until));
                sh.emit(Event::Offer {
                    conn: n,
                    address: addr,
                    offer,
                    check,
                });
            }
        });
    }
}

type Greeted = (LanConn, Arc<Mutex<Option<Instant>>>, Offer);

/// Receiver side: key exchange (channel 6.2), then the first frame must be a valid Offer, all before `until`.
fn greet(s: TcpStream, until: Instant) -> Option<Greeted> {
    let _ = socket2::SockRef::from(&s).set_keepalive(true);
    let _ = s.set_write_timeout(Some(RECEIVER_WAIT));
    let deadline = Arc::new(Mutex::new(Some(until)));
    let mut r = LanRead {
        s: s.try_clone().ok()?,
        until: deadline.clone(),
    };
    let mut w = s.try_clone().ok()?;
    let (keys, check) = exchange(&mut r, &mut w)?;
    let channel = Channel::new(keys, Role::Responder, r, w);
    let offer = read_offer(&channel.receive().ok()?)?;
    Some((
        LanConn {
            channel,
            check,
            stream: s,
        },
        deadline,
        offer,
    ))
}

/// The sender's channel of a nearby send (`LanDial`).
pub type DialChannel = Channel<crate::dialler::Connection, crate::dialler::Connection>;

/// S.4 *LAN*, `Start { meeter: LanDial }`: connects through the dialler (service `Nearby`) and runs the key exchange of
/// channel 6.2 as the initiator, all within 8 s. `None` on any failure (the Desk falls back as S.4 says).
pub fn lan_dial(
    dialler: &crate::dialler::Dialler,
    address: Ipv4Addr,
    port: u16,
    cancel: &Arc<AtomicBool>,
) -> Option<(DialChannel, CheckCode)> {
    let end = Instant::now() + LAN_DIAL;
    let target = crate::dialler::Target::Host {
        host: address.to_string(),
        port,
    };
    let c = dialler
        .dial(crate::dialler::Service::Nearby, &target, Some(end), cancel)
        .ok()?;
    c.set_read_timeout(Some(
        end.saturating_duration_since(Instant::now())
            .max(Duration::from_millis(10)),
    ))
    .ok()?;
    c.set_write_timeout(Some(LAN_DIAL)).ok()?;
    let (mut r, mut w) = c.split().ok()?;
    let (ex, own) = NearbyExchange::start(Role::Initiator).ok()?;
    w.write_all(&own).ok()?;
    let mut l = [0u8; 2];
    r.read_exact(&mut l).ok()?;
    let mut key = vec![0u8; NearbyExchange::peer_length(l).ok()?];
    r.read_exact(&mut key).ok()?;
    let (keys, check) = ex.finish(&key).ok()?;
    // the 8 s cover the meeting only; the Session sets its own timeouts for the transfer.
    r.set_read_timeout(None).ok()?;
    Some((Channel::new(keys, Role::Initiator, r, w), check))
}

const LAN_DIAL: Duration = Duration::from_secs(8);

/// Steps 1 to 8 of channel 6.2 as the responder; every failure ends this connection only.
fn exchange<R: Read, W: Write>(r: &mut R, w: &mut W) -> Option<(ChannelKeys, CheckCode)> {
    let (ex, own) = NearbyExchange::start(Role::Responder).ok()?;
    w.write_all(&own).ok()?;
    let mut l = [0u8; 2];
    r.read_exact(&mut l).ok()?;
    let mut key = vec![0u8; NearbyExchange::peer_length(l).ok()?];
    r.read_exact(&mut key).ok()?;
    ex.finish(&key).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(a: [u8; 4]) -> SocketAddr {
        (Ipv4Addr::from(a), 5000).into()
    }

    #[test]
    fn gate_of_2_6() {
        let now = Instant::now();
        let mut g = Gate::default();
        assert_eq!(g.admit(at([8, 8, 8, 8]), now), None);
        assert!(g.admit(at([192, 168, 1, 2]), now).is_some());
        assert_eq!(g.admit(at([192, 168, 1, 2]), now), None, "one per address");
        assert!(g.admit(at([10, 0, 0, 1]), now).is_some());
        assert!(g.admit(at([127, 0, 0, 1]), now).is_some());
        assert!(g.admit(at([127, 0, 0, 1]), now).is_some());
        assert_eq!(
            g.admit(at([10, 0, 0, 2]), now),
            None,
            "a fifth while 4 wait"
        );
        g.leave(Ipv4Addr::new(192, 168, 1, 2));
        assert!(g.admit(at([10, 0, 0, 2]), now).is_some());
        let mut g = Gate::default();
        for _ in 0..4 {
            assert!(
                g.admit(at([127, 0, 0, 1]), now).is_some(),
                "four from loopback"
            );
        }
        assert_eq!(g.admit(at([127, 0, 0, 1]), now), None);
        let mut g = Gate::default();
        g.paused.push((Ipv4Addr::new(192, 168, 1, 9), now));
        assert_eq!(
            g.admit(at([192, 168, 1, 9]), now + Duration::from_secs(30)),
            None
        );
        assert!(
            g.admit(at([192, 168, 1, 9]), now + PAUSE).is_some(),
            "60 s later"
        );
    }
}

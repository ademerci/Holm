use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, SocketAddrV4};
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};

use aws_lc_rs::digest;
use serde::{Deserialize, Serialize};
use socket2::{Domain, Protocol, SockAddr, Socket, Type};
use thiserror::Error;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream, UdpSocket};
use tokio::sync::{OwnedSemaphorePermit, Semaphore};
use zeroize::Zeroizing;

use crate::diag::Diag;

use super::crypto::{
    CryptoError, derive_key_from_hash, derive_key_from_hash_ephemeral,
    export_p256_ephemeral_spki_der, generate_p256_ephemeral, is_guid_d, is_guid_n, new_guid_d,
};
use super::file_transfer::FileTransfer;
use super::peer_guard::SharingGuards;
use super::secure_channel::{ChannelError, SecureChannel};
use super::{CancelToken, SharingSystem};

#[derive(Debug, Error)]
pub enum NearbyError {
    #[error("already running")]
    AlreadyRunning,
    #[error("bad key")]
    BadKey,
    #[error("unexpected end of stream")]
    UnexpectedEof,
    #[error("handshake timed out")]
    Timeout,
    #[error("operation cancelled")]
    Cancelled,
    #[error("crypto error: {0}")]
    Crypto(#[from] CryptoError),
    #[error("channel error: {0}")]
    Channel(#[from] ChannelError),
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
}

pub type PeersChangedCallback = Arc<dyn Fn() + Send + Sync>;
pub type IncomingTransferCallback =
    Arc<dyn Fn(SecureChannel, String) -> Pin<Box<dyn Future<Output = ()> + Send>> + Send + Sync>;

/// Another Holm on the same network (unauthenticated LAN announcement unless verified via SAS).
#[derive(Debug, Clone)]
pub struct NearbyPeer {
    pub id: String,
    pub name: String,
    pub endpoint: SocketAddr,
    pub last_seen: Instant,
    pub authenticated: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Packet {
    app: String,
    v: i32,
    t: String,
    id: String,
    name: String,
    port: i32,
}

struct RunningState {
    cancel: CancelToken,
    udp: Arc<UdpSocket>,
    tcp_port: u16,
}

/// Per-address bookkeeping: open handshakes, decline cooldowns and the query-reply throttle.
#[derive(Default)]
struct IpGuard {
    handshakes_by_ip: HashMap<IpAddr, usize>,
    declined_until: HashMap<IpAddr, Instant>,
    last_query_reply_by_ip: HashMap<IpAddr, Instant>,
    query_window_start: Option<Instant>,
    query_replies_in_window: usize,
}

fn normalize_ip(ip: IpAddr) -> IpAddr {
    match ip {
        IpAddr::V6(v6) => v6.to_ipv4_mapped().map_or(ip, IpAddr::V4),
        IpAddr::V4(_) => ip,
    }
}

/// Returns the per-address handshake slot when the incoming connection is done with its key exchange.
struct HandshakeIpSlot {
    service: Arc<NearbyService>,
    ip: IpAddr,
}

impl Drop for HandshakeIpSlot {
    fn drop(&mut self) {
        self.service.release_handshake_ip(self.ip);
    }
}

/// Finds other Holm apps on the local network (UDP broadcast) and accepts their transfers (TCP).
pub struct NearbyService {
    id: String,
    name: RwLock<String>,
    discovery_port: u16,
    handshake_timeout: Duration,
    extra_targets: Vec<SocketAddr>,
    system: Arc<dyn SharingSystem>,
    peers: Arc<RwLock<HashMap<String, NearbyPeer>>>,
    incoming_slot: Arc<Semaphore>,
    handshakes: Arc<Semaphore>,
    ip_guard: Mutex<IpGuard>,
    enforce_per_ip_on_loopback: AtomicBool,
    state: Mutex<Option<RunningState>>,
    on_peers_changed: RwLock<Option<PeersChangedCallback>>,
    incoming: RwLock<Option<IncomingTransferCallback>>,
}

impl NearbyService {
    pub const DEFAULT_DISCOVERY_PORT: u16 = 47811;
    pub const APP_NAME: &'static str = "WinNotch";
    pub const PEER_LIFETIME: Duration = Duration::from_secs(180);
    pub const MAX_PACKET_BYTES: usize = 2048;
    pub const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(20);
    pub const MAX_CONCURRENT_HANDSHAKES: usize = 4;
    /// Hard cap on discovered peers in memory and per source IP.
    pub const MAX_PEERS: usize = 64;
    pub const MAX_PEERS_PER_IP: usize = 2;
    /// Maximum simultaneous TCP handshakes allowed from a single LAN IP.
    pub const MAX_HANDSHAKES_PER_IP: usize = 1;
    /// Cooldown applied to a remote IP after a transfer is declined.
    pub const DECLINE_COOLDOWN: Duration = Duration::from_secs(60);
    const QUERY_REPLY_PER_IP_INTERVAL: Duration = Duration::from_secs(2);
    const MAX_QUERY_REPLIES_PER_SECOND: usize = 10;
    const MAX_TRACKED_ADDRESSES: usize = 256;

    pub fn new(
        name: impl Into<String>,
        discovery_port: u16,
        extra_targets: Vec<SocketAddr>,
        system: Arc<dyn SharingSystem>,
    ) -> Self {
        Self::new_with_handshake_timeout(
            name,
            discovery_port,
            extra_targets,
            system,
            Self::HANDSHAKE_TIMEOUT,
        )
    }

    pub fn new_with_handshake_timeout(
        name: impl Into<String>,
        discovery_port: u16,
        extra_targets: Vec<SocketAddr>,
        system: Arc<dyn SharingSystem>,
        handshake_timeout: Duration,
    ) -> Self {
        let timeout = if handshake_timeout > Duration::ZERO {
            handshake_timeout
        } else {
            Self::HANDSHAKE_TIMEOUT
        };
        Self {
            id: new_guid_d(),
            name: RwLock::new(name.into()),
            discovery_port,
            handshake_timeout: timeout,
            extra_targets,
            system,
            peers: Arc::new(RwLock::new(HashMap::new())),
            incoming_slot: Arc::new(Semaphore::new(1)),
            handshakes: Arc::new(Semaphore::new(Self::MAX_CONCURRENT_HANDSHAKES)),
            ip_guard: Mutex::new(IpGuard::default()),
            enforce_per_ip_on_loopback: AtomicBool::new(false),
            state: Mutex::new(None),
            on_peers_changed: RwLock::new(None),
            incoming: RwLock::new(None),
        }
    }

    pub fn id(&self) -> &str {
        &self.id
    }

    pub fn is_running(&self) -> bool {
        self.state.lock().unwrap_or_else(|p| p.into_inner()).is_some()
    }

    pub fn tcp_port(&self) -> Option<u16> {
        self.state
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .as_ref()
            .map(|s| s.tcp_port)
    }

    pub fn set_on_peers_changed(&self, cb: Option<PeersChangedCallback>) {
        *self
            .on_peers_changed
            .write()
            .unwrap_or_else(|p| p.into_inner()) = cb;
    }

    pub fn set_incoming(&self, cb: Option<IncomingTransferCallback>) {
        *self.incoming.write().unwrap_or_else(|p| p.into_inner()) = cb;
    }

    pub fn peers(&self) -> Vec<NearbyPeer> {
        let now = Instant::now();
        let guard = self.peers.read().unwrap_or_else(|p| p.into_inner());
        let mut list: Vec<NearbyPeer> = guard
            .values()
            .filter(|p| now.saturating_duration_since(p.last_seen) < Self::PEER_LIFETIME)
            .cloned()
            .collect();
        list.sort_by(|a, b| {
            a.name
                .to_lowercase()
                .cmp(&b.name.to_lowercase())
                .then_with(|| a.id.cmp(&b.id))
        });
        list
    }

    /// The name other Holms see; takes effect with the next announcement.
    pub fn set_name(&self, name: impl Into<String>) {
        *self.name.write().unwrap_or_else(|p| p.into_inner()) = name.into();
    }

    pub fn start(self: &Arc<Self>) -> Result<(), NearbyError> {
        let mut guard = self.state.lock().unwrap_or_else(|p| p.into_inner());
        if guard.is_some() {
            return Ok(());
        }

        // TCP listener on 0.0.0.0:0 with backlog 4
        let tcp_sock = Socket::new(Domain::IPV4, Type::STREAM, Some(Protocol::TCP))?;
        tcp_sock.set_reuse_address(true)?;
        tcp_sock.set_nonblocking(true)?;
        tcp_sock.bind(&SockAddr::from(SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, 0)))?;
        tcp_sock.listen(4)?;
        let tcp_listener = TcpListener::from_std(tcp_sock.into())?;
        let tcp_port = tcp_listener.local_addr()?.port();

        // UDP discovery socket on 0.0.0.0:discovery_port with SO_REUSEADDR & SO_BROADCAST
        let udp_sock = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP))?;
        udp_sock.set_reuse_address(true)?;
        udp_sock.set_broadcast(true)?;
        udp_sock.set_nonblocking(true)?;
        udp_sock.bind(&SockAddr::from(SocketAddrV4::new(
            Ipv4Addr::UNSPECIFIED,
            self.discovery_port,
        )))?;
        let udp = Arc::new(UdpSocket::from_std(udp_sock.into())?);

        let cancel = CancelToken::new();
        *guard = Some(RunningState {
            cancel: cancel.clone(),
            udp: Arc::clone(&udp),
            tcp_port,
        });
        drop(guard);

        let svc_listen = Arc::clone(self);
        let udp_listen = Arc::clone(&udp);
        let c_listen = cancel.clone();
        tokio::spawn(async move {
            svc_listen.listen_loop(udp_listen, c_listen).await;
        });

        let svc_accept = Arc::clone(self);
        let c_accept = cancel.clone();
        tokio::spawn(async move {
            svc_accept.accept_loop(tcp_listener, c_accept).await;
        });

        let svc_announce = Arc::clone(self);
        let c_announce = cancel;
        tokio::spawn(async move {
            svc_announce.announce_loop(c_announce).await;
        });

        Ok(())
    }

    pub fn stop(&self) {
        let running = {
            let mut guard = self.state.lock().unwrap_or_else(|p| p.into_inner());
            guard.take()
        };
        let Some(running) = running else {
            return;
        };

        self.broadcast_with(&running.udp, running.tcp_port, "bye");
        running.cancel.cancel();

        let had_peers = {
            let mut peers = self.peers.write().unwrap_or_else(|p| p.into_inner());
            let was_non_empty = !peers.is_empty();
            peers.clear();
            was_non_empty
        };
        if had_peers {
            self.notify_peers_changed();
        }
    }

    /// Broadcasts a query immediately when the host's network interfaces change.
    pub fn notify_network_changed(&self) {
        let maybe = {
            let guard = self.state.lock().unwrap_or_else(|p| p.into_inner());
            guard
                .as_ref()
                .map(|s| (Arc::clone(&s.udp), s.tcp_port))
        };
        if let Some((udp, tcp_port)) = maybe {
            self.broadcast_with(&udp, tcp_port, "query");
        }
    }

    pub async fn refresh(&self, cancel: &CancelToken) {
        let maybe = {
            let guard = self.state.lock().unwrap_or_else(|p| p.into_inner());
            guard
                .as_ref()
                .map(|s| (Arc::clone(&s.udp), s.tcp_port))
        };
        let Some((udp, tcp_port)) = maybe else {
            return;
        };
        self.broadcast_with(&udp, tcp_port, "query");
        tokio::select! {
            _ = cancel.cancelled() => {}
            _ = tokio::time::sleep(Duration::from_millis(700)) => {}
        }
    }

    /// Test hook: enforce [`Self::MAX_HANDSHAKES_PER_IP`] on loopback connections too.
    pub fn set_enforce_per_ip_on_loopback(&self, enforce: bool) {
        self.enforce_per_ip_on_loopback.store(enforce, Ordering::Release);
    }

    /// Records a declined transfer from `ip`, silencing follow-up handshakes during cooldown.
    pub fn record_declined(&self, ip: IpAddr) {
        let normalized = normalize_ip(ip);
        let now = Instant::now();
        let mut guard = self.ip_guard.lock().unwrap_or_else(|p| p.into_inner());
        Self::prune_ip_map(&mut guard.declined_until, now);
        guard.declined_until.insert(normalized, now + Self::DECLINE_COOLDOWN);
    }

    /// [`Self::record_declined`] for the address text an incoming transfer was announced with.
    pub fn record_declined_text(&self, ip_text: &str) {
        if let Ok(ip) = ip_text.trim().parse::<IpAddr>() {
            self.record_declined(ip);
        }
    }

    pub fn is_in_decline_cooldown(&self, ip: IpAddr) -> bool {
        self.is_in_decline_cooldown_at(ip, Instant::now())
    }

    pub fn is_in_decline_cooldown_at(&self, ip: IpAddr, now: Instant) -> bool {
        let normalized = normalize_ip(ip);
        let mut guard = self.ip_guard.lock().unwrap_or_else(|p| p.into_inner());
        match guard.declined_until.get(&normalized) {
            None => false,
            Some(until) if now < *until => true,
            Some(_) => {
                guard.declined_until.remove(&normalized);
                false
            }
        }
    }

    pub fn try_acquire_handshake_ip(&self, ip: IpAddr) -> bool {
        let normalized = normalize_ip(ip);
        let cap = if normalized.is_loopback()
            && !self.enforce_per_ip_on_loopback.load(Ordering::Acquire)
        {
            Self::MAX_CONCURRENT_HANDSHAKES
        } else {
            Self::MAX_HANDSHAKES_PER_IP
        };
        let mut guard = self.ip_guard.lock().unwrap_or_else(|p| p.into_inner());
        let current = guard.handshakes_by_ip.get(&normalized).copied().unwrap_or(0);
        if current >= cap {
            return false;
        }
        guard.handshakes_by_ip.insert(normalized, current + 1);
        true
    }

    pub fn release_handshake_ip(&self, ip: IpAddr) {
        let normalized = normalize_ip(ip);
        let mut guard = self.ip_guard.lock().unwrap_or_else(|p| p.into_inner());
        match guard.handshakes_by_ip.get(&normalized).copied() {
            None => {}
            Some(current) if current <= 1 => {
                guard.handshakes_by_ip.remove(&normalized);
            }
            Some(current) => {
                guard.handshakes_by_ip.insert(normalized, current - 1);
            }
        }
    }

    pub fn allow_query_reply(&self, ip: IpAddr, now: Instant) -> bool {
        let normalized = normalize_ip(ip);
        let mut guard = self.ip_guard.lock().unwrap_or_else(|p| p.into_inner());
        if guard
            .query_window_start
            .is_none_or(|start| now.saturating_duration_since(start) >= Duration::from_secs(1))
        {
            guard.query_window_start = Some(now);
            guard.query_replies_in_window = 0;
        }
        if guard.query_replies_in_window >= Self::MAX_QUERY_REPLIES_PER_SECOND {
            return false;
        }
        let recent = |last: Instant| {
            now.saturating_duration_since(last) < Self::QUERY_REPLY_PER_IP_INTERVAL
        };
        if guard.last_query_reply_by_ip.get(&normalized).is_some_and(|last| recent(*last)) {
            return false;
        }
        if guard.last_query_reply_by_ip.len() >= Self::MAX_TRACKED_ADDRESSES {
            guard.last_query_reply_by_ip.retain(|_, last| recent(*last));
            if guard.last_query_reply_by_ip.len() >= Self::MAX_TRACKED_ADDRESSES {
                guard.last_query_reply_by_ip.clear();
            }
        }
        guard.last_query_reply_by_ip.insert(normalized, now);
        guard.query_replies_in_window += 1;
        true
    }

    fn prune_ip_map(map: &mut HashMap<IpAddr, Instant>, now: Instant) {
        map.retain(|_, until| *until > now);
        while map.len() >= Self::MAX_TRACKED_ADDRESSES {
            let Some(oldest) = map.iter().min_by_key(|(_, until)| **until).map(|(ip, _)| *ip)
            else {
                break;
            };
            map.remove(&oldest);
        }
    }

    /// Connects to a peer for sending; returns an encrypted `SecureChannel` with a 6-digit SAS.
    pub async fn connect(
        peer: &NearbyPeer,
        cancel: &CancelToken,
    ) -> Result<SecureChannel, NearbyError> {
        if cancel.is_cancelled() {
            return Err(NearbyError::Cancelled);
        }
        let endpoint = peer.endpoint;
        let timeout_fut = tokio::time::timeout(Duration::from_secs(8), async move {
            let mut stream = TcpStream::connect(endpoint).await?;
            let _ = stream.set_nodelay(true);
            let (key, sas) = agree_key_with_sas(&mut stream, true).await?;
            let ch = SecureChannel::new(stream, key.as_ref(), true, Some(sas), false)?;
            Ok::<SecureChannel, NearbyError>(ch)
        });

        tokio::select! {
            _ = cancel.cancelled() => Err(NearbyError::Cancelled),
            res = timeout_fut => match res {
                Ok(inner) => inner,
                Err(_) => Err(NearbyError::Timeout),
            },
        }
    }

    fn notify_peers_changed(&self) {
        let cb = self
            .on_peers_changed
            .read()
            .unwrap_or_else(|p| p.into_inner())
            .clone();
        if let Some(cb) = cb {
            cb();
        }
    }

    fn serialize_packet(&self, kind: &str, tcp_port: u16) -> Vec<u8> {
        let pkt = Packet {
            app: Self::APP_NAME.to_string(),
            v: 1,
            t: kind.to_string(),
            id: self.id.clone(),
            name: self.name.read().unwrap_or_else(|p| p.into_inner()).clone(),
            port: i32::from(tcp_port),
        };
        serde_json::to_vec(&pkt).unwrap_or_default()
    }

    fn targets(&self) -> Vec<SocketAddr> {
        let mut seen = HashSet::new();
        let mut out = Vec::new();
        let global = SocketAddr::V4(SocketAddrV4::new(
            Ipv4Addr::BROADCAST,
            self.discovery_port,
        ));
        seen.insert(global);
        out.push(global);

        for target in self.system.ipv4_broadcast_targets(self.discovery_port) {
            let sa = SocketAddr::V4(target);
            if seen.insert(sa) {
                out.push(sa);
            }
        }
        for &extra in &self.extra_targets {
            if seen.insert(extra) {
                out.push(extra);
            }
        }
        out
    }

    fn broadcast_with(&self, udp: &UdpSocket, tcp_port: u16, kind: &str) {
        let bytes = self.serialize_packet(kind, tcp_port);
        for target in self.targets() {
            let _ = udp.try_send_to(&bytes, target);
        }
    }

    async fn announce_loop(&self, cancel: CancelToken) {
        let broadcast_query = || {
            if let Some((udp, tcp_port)) = {
                let g = self.state.lock().unwrap_or_else(|p| p.into_inner());
                g.as_ref().map(|s| (Arc::clone(&s.udp), s.tcp_port))
            } {
                self.broadcast_with(&udp, tcp_port, "query");
            }
        };

        broadcast_query();
        tokio::select! {
            _ = cancel.cancelled() => return,
            _ = tokio::time::sleep(Duration::from_millis(900)) => {}
        }
        broadcast_query();

        loop {
            tokio::select! {
                _ = cancel.cancelled() => return,
                _ = tokio::time::sleep(Duration::from_secs(30)) => {
                    broadcast_query();
                }
            }
        }
    }

    async fn listen_loop(&self, udp: Arc<UdpSocket>, cancel: CancelToken) {
        let mut buf = vec![0u8; Self::MAX_PACKET_BYTES + 1];
        loop {
            let (len, remote) = tokio::select! {
                _ = cancel.cancelled() => return,
                res = udp.recv_from(&mut buf) => match res {
                    Ok(v) => v,
                    Err(_) => continue,
                },
            };

            if len > Self::MAX_PACKET_BYTES {
                continue;
            }
            let Ok(pkt) = serde_json::from_slice::<Packet>(&buf[..len]) else {
                continue;
            };
            if pkt.app != Self::APP_NAME || pkt.v != 1 {
                continue;
            }
            let Some(peer_id) = canonicalize_guid(&pkt.id) else {
                continue;
            };
            if peer_id == self.id {
                continue;
            }

            let sender_ip: IpAddr = remote.ip();
            if remote.port() == 0 || !SharingGuards::is_local_lan_address(Some(sender_ip)) {
                continue;
            }
            let now = Instant::now();
            self.prune_expired_peers(now);
            if pkt.t == "bye" {
                let removed = {
                    let mut peers = self.peers.write().unwrap_or_else(|p| p.into_inner());
                    if peers
                        .get(&peer_id)
                        .is_some_and(|existing| existing.endpoint.ip() == sender_ip)
                    {
                        peers.remove(&peer_id).is_some()
                    } else {
                        false
                    }
                };
                if removed {
                    self.notify_peers_changed();
                }
                continue;
            }

            if !(1..=65535).contains(&pkt.port) {
                continue;
            }

            let clean_name = FileTransfer::clean_display_name(Some(&pkt.name), 40);
            let display_name = if clean_name.is_empty() {
                "Holm".to_string()
            } else {
                clean_name
            };

            let (pinned_reject, is_new) = {
                let mut peers = self.peers.write().unwrap_or_else(|p| p.into_inner());
                if let Some(existing) = peers.get(&peer_id)
                    && now.saturating_duration_since(existing.last_seen) < Self::PEER_LIFETIME
                    && existing.endpoint.ip() != sender_ip
                {
                    (true, false)
                } else {
                    let is_new = !peers.contains_key(&peer_id);
                    let peer = NearbyPeer {
                        id: peer_id.clone(),
                        name: display_name,
                        endpoint: SocketAddr::new(sender_ip, pkt.port as u16),
                        last_seen: now,
                        authenticated: false,
                    };
                    let mut refused = false;
                    if is_new {
                        // Remove restarted duplicate (same name + same IP) before checking per-IP & global caps.
                        Self::remove_restarted_duplicates(&mut peers, &peer);
                        let from_ip = peers
                            .values()
                            .filter(|p| {
                                p.id != peer.id
                                    && now.saturating_duration_since(p.last_seen) < Self::PEER_LIFETIME
                                    && p.endpoint.ip() == sender_ip
                            })
                            .count();
                        refused = from_ip >= Self::MAX_PEERS_PER_IP || peers.len() >= Self::MAX_PEERS;
                    }
                    if !refused {
                        peers.insert(peer_id, peer);
                    }
                    (refused, is_new)
                }
            };

            if pinned_reject {
                continue;
            }
            if is_new {
                self.notify_peers_changed();
            }

            if pkt.t == "query" && self.allow_query_reply(sender_ip, now) {
                let tcp_port = self.tcp_port().unwrap_or(0);
                if tcp_port > 0 {
                    let reply = self.serialize_packet("hello", tcp_port);
                    let _ = udp.send_to(&reply, remote).await;
                }
            }
        }
    }

    fn prune_expired_peers(&self, now: Instant) {
        let removed = {
            let mut peers = self.peers.write().unwrap_or_else(|p| p.into_inner());
            let before = peers.len();
            peers.retain(|_, p| now.saturating_duration_since(p.last_seen) < Self::PEER_LIFETIME);
            peers.len() != before
        };
        if removed {
            self.notify_peers_changed();
        }
    }

    /// Drops older entries with the same name and IP address as `peer` but a different id.
    pub fn remove_restarted_duplicates(peers: &mut HashMap<String, NearbyPeer>, peer: &NearbyPeer) {
        peers.retain(|id, existing| {
            id == &peer.id
                || !(existing.name == peer.name && existing.endpoint.ip() == peer.endpoint.ip())
        });
    }

    async fn accept_loop(self: &Arc<Self>, listener: TcpListener, cancel: CancelToken) {
        loop {
            let (stream, remote) = tokio::select! {
                _ = cancel.cancelled() => return,
                res = listener.accept() => match res {
                    Ok(v) => v,
                    Err(_) => continue,
                },
            };
            let remote_ip = remote.ip();
            if !SharingGuards::is_local_lan_address(Some(remote_ip))
                || self.is_in_decline_cooldown(remote_ip)
            {
                drop(stream);
                continue;
            }
            // Too many half-open connections at once.
            let Ok(hs_permit) = Arc::clone(&self.handshakes).try_acquire_owned() else {
                drop(stream);
                continue;
            };
            if !self.try_acquire_handshake_ip(remote_ip) {
                drop(hs_permit);
                drop(stream);
                continue;
            }
            let ip_slot = HandshakeIpSlot {
                service: Arc::clone(self),
                ip: remote_ip,
            };
            let svc = Arc::clone(self);
            let c = cancel.clone();
            tokio::spawn(async move {
                svc.handle_incoming(stream, remote, (hs_permit, ip_slot), c).await;
            });
        }
    }

    async fn handle_incoming(
        self: &Arc<Self>,
        mut stream: TcpStream,
        remote: SocketAddr,
        hs_permit: (OwnedSemaphorePermit, HandshakeIpSlot),
        cancel: CancelToken,
    ) {
        let Some(handler) = self.incoming.read().unwrap_or_else(|p| p.into_inner()).clone() else {
            return;
        };
        let _ = stream.set_nodelay(true);

        let hs_timeout = self.handshake_timeout;
        let hs = tokio::time::timeout(hs_timeout, async {
            let (key, sas) = agree_key_with_sas(&mut stream, false).await?;
            let channel = SecureChannel::new(stream, key.as_ref(), false, Some(sas), false)?;
            let first = channel.receive_and_buffer().await?;
            FileTransfer::parse_offer_frame(&first).map_err(|e| {
                NearbyError::Io(std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    e.to_string(),
                ))
            })?;
            Ok::<SecureChannel, NearbyError>(channel)
        });

        let channel = tokio::select! {
            _ = cancel.cancelled() => return,
            res = hs => match res {
                Ok(Ok(ch)) => ch,
                Ok(Err(e)) => {
                    Diag::log(&format!("Incoming transfer failed: {e}"));
                    return;
                }
                Err(_) => {
                    Diag::log("Incoming transfer failed: handshake timed out");
                    return;
                }
            }
        };

        drop(hs_permit);
        let Ok(_slot_permit) = self.incoming_slot.clone().try_acquire_owned() else {
            return;
        };
        handler(channel, remote.ip().to_string()).await;
    }
}

impl Drop for NearbyService {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Ephemeral P-256 ECDH over `stream` returning `(32-byte key, 6-digit SAS)`.
pub async fn agree_key_with_sas<S>(
    stream: &mut S,
    initiator: bool,
) -> Result<(Zeroizing<[u8; 32]>, String), NearbyError>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let ecdh = generate_p256_ephemeral()?;
    let mine = export_p256_ephemeral_spki_der(&ecdh)?;
    let len_prefix = [(mine.len() >> 8) as u8, (mine.len() & 0xff) as u8];
    stream.write_all(&len_prefix).await?;
    stream.write_all(&mine).await?;
    stream.flush().await?;

    let mut header = [0u8; 2];
    match stream.read_exact(&mut header).await {
        Ok(_) => {}
        Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => {
            return Err(NearbyError::UnexpectedEof);
        }
        Err(e) => return Err(NearbyError::Io(e)),
    }
    let length = ((header[0] as usize) << 8) | (header[1] as usize);
    if !(32..=512).contains(&length) {
        return Err(NearbyError::BadKey);
    }
    let mut theirs = vec![0u8; length];
    match stream.read_exact(&mut theirs).await {
        Ok(_) => {}
        Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => {
            return Err(NearbyError::UnexpectedEof);
        }
        Err(e) => return Err(NearbyError::Io(e)),
    }

    let mut t_ctx = digest::Context::new(&digest::SHA256);
    if initiator {
        t_ctx.update(&mine);
        t_ctx.update(&theirs);
    } else {
        t_ctx.update(&theirs);
        t_ctx.update(&mine);
    }
    let transcript_digest = t_ctx.finish();
    let transcript = transcript_digest.as_ref();

    let key = derive_key_from_hash_ephemeral(ecdh, &theirs, b"WinNotch LAN v1", transcript)
        .map_err(|_| NearbyError::BadKey)?;
    let sas = compute_sas(transcript);
    Ok((key, sas))
}

pub type LanKeyAndSas = (Zeroizing<[u8; 32]>, Vec<u8>, String);

/// Deterministic helper for deriving the Nearby LAN shared key & 6-digit SAS from static keys.
pub fn derive_lan_key_and_sas(
    my_key: &aws_lc_rs::agreement::PrivateKey,
    mine_spki: &[u8],
    their_spki: &[u8],
    initiator: bool,
) -> Result<LanKeyAndSas, NearbyError> {
    let mut t_ctx = digest::Context::new(&digest::SHA256);
    if initiator {
        t_ctx.update(mine_spki);
        t_ctx.update(their_spki);
    } else {
        t_ctx.update(their_spki);
        t_ctx.update(mine_spki);
    }
    let transcript = t_ctx.finish().as_ref().to_vec();
    let key = derive_key_from_hash(my_key, their_spki, b"WinNotch LAN v1", &transcript)
        .map_err(|_| NearbyError::BadKey)?;
    let sas = compute_sas(&transcript);
    Ok((key, transcript, sas))
}

pub fn compute_sas(transcript: &[u8]) -> String {
    let mut ctx = digest::Context::new(&digest::SHA256);
    ctx.update(transcript);
    ctx.update(b"Holm LAN SAS v1");
    let hash = ctx.finish();
    let bytes = hash.as_ref();
    let code = u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) % 1_000_000;
    format!("{code:06}")
}

fn canonicalize_guid(raw: &str) -> Option<String> {
    let trimmed = raw
        .trim()
        .strip_prefix('{')
        .and_then(|s| s.strip_suffix('}'))
        .unwrap_or_else(|| raw.trim());
    if is_guid_d(trimmed) {
        Some(trimmed.to_ascii_lowercase())
    } else if is_guid_n(trimmed) {
        let lower = trimmed.to_ascii_lowercase();
        Some(format!(
            "{}-{}-{}-{}-{}",
            &lower[0..8],
            &lower[8..12],
            &lower[12..16],
            &lower[16..20],
            &lower[20..32]
        ))
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sharing::NoopSharingSystem;
    use tokio::io::duplex;

    fn pick_two_free_udp_ports() -> (u16, u16) {
        let sa = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
        let sb = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
        (sa.local_addr().unwrap().port(), sb.local_addr().unwrap().port())
    }

    // C# SharingSecurityHardeningTests.NearbyService_enforces_decline_cooldown_per_ip_handshake_cap_and_query_throttle
    #[tokio::test]
    async fn enforces_decline_cooldown_per_ip_handshake_cap_and_query_throttle() {
        let (port, _) = pick_two_free_udp_ports();
        let service = Arc::new(NearbyService::new_with_handshake_timeout(
            "Lena",
            port,
            Vec::new(),
            Arc::new(NoopSharingSystem),
            Duration::from_secs(10),
        ));
        service.set_enforce_per_ip_on_loopback(true);
        service.set_incoming(Some(Arc::new(|_, _| Box::pin(async {}))));
        service.start().unwrap();

        // Local LAN address filter rejects public/multicast/broadcast.
        let ip = |text: &str| text.parse::<IpAddr>().unwrap();
        let loopback = IpAddr::V4(Ipv4Addr::LOCALHOST);
        assert!(SharingGuards::is_local_lan_address(Some(ip("192.168.1.5"))));
        assert!(SharingGuards::is_local_lan_address(Some(ip("10.1.2.3"))));
        assert!(SharingGuards::is_local_lan_address(Some(loopback)));
        assert!(SharingGuards::is_local_lan_address(Some(ip("::ffff:192.168.1.5"))));
        assert!(SharingGuards::is_local_lan_address(Some(ip("fe80::1"))));
        assert!(SharingGuards::is_local_lan_address(Some(ip("fd00::1"))));
        assert!(!SharingGuards::is_local_lan_address(Some(ip("8.8.8.8"))));
        assert!(!SharingGuards::is_local_lan_address(Some(ip("255.255.255.255"))));
        assert!(!SharingGuards::is_local_lan_address(Some(ip("224.0.0.1"))));
        assert!(!SharingGuards::is_local_lan_address(Some(ip("::"))));
        assert!(!SharingGuards::is_local_lan_address(Some(ip("2001:4860:4860::8888"))));

        // Query reply throttle allows 1 per IP per 2s.
        let now = Instant::now();
        let lan_ip = ip("192.168.1.44");
        assert!(service.allow_query_reply(lan_ip, now));
        assert!(!service.allow_query_reply(lan_ip, now + Duration::from_millis(500)));
        assert!(service.allow_query_reply(lan_ip, now + Duration::from_secs(3)));

        // Per-IP handshake cap (1): holding 1 handshake slot on loopback blocks a 2nd from loopback.
        assert!(service.try_acquire_handshake_ip(loopback));
        assert!(!service.try_acquire_handshake_ip(loopback));
        service.release_handshake_ip(loopback);
        assert!(service.try_acquire_handshake_ip(loopback));
        service.release_handshake_ip(loopback);

        // Decline cooldown blocks incoming connections from declined IP, and runs out.
        service.record_declined(loopback);
        assert!(service.is_in_decline_cooldown(loopback));
        assert!(!service.is_in_decline_cooldown_at(
            loopback,
            Instant::now() + NearbyService::DECLINE_COOLDOWN + Duration::from_secs(1)
        ));
        service.record_declined_text("not an address");
        service.record_declined_text("10.0.0.9");
        assert!(service.is_in_decline_cooldown(ip("10.0.0.9")));
        service.stop();
    }

    #[tokio::test]
    async fn agree_key_with_sas_matches_both_sides_and_rejects_bad_spki() {
        let (mut a, mut b) = duplex(4096);
        let h1 = tokio::spawn(async move { agree_key_with_sas(&mut a, true).await });
        let h2 = tokio::spawn(async move { agree_key_with_sas(&mut b, false).await });
        let (k1, sas1) = h1.await.unwrap().unwrap();
        let (k2, sas2) = h2.await.unwrap().unwrap();
        assert_eq!(*k1, *k2);
        assert_eq!(sas1, sas2);
        assert_eq!(sas1.len(), 6);
        assert!(sas1.bytes().all(|c| c.is_ascii_digit()));

        // Reject length < 32
        let (mut bad_w, mut bad_r) = duplex(1024);
        bad_w.write_all(&[0, 10]).await.unwrap();
        assert!(matches!(
            agree_key_with_sas(&mut bad_r, false).await,
            Err(NearbyError::BadKey)
        ));
    }

    #[tokio::test]
    async fn udp_discovery_ip_pinning_bye_and_single_slot() {
        let (port_a, port_b) = pick_two_free_udp_ports();
        let target_a: SocketAddr = SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::LOCALHOST, port_a));
        let target_b: SocketAddr = SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::LOCALHOST, port_b));
        let sys: Arc<dyn SharingSystem> = Arc::new(NoopSharingSystem);

        let a = Arc::new(NearbyService::new(
            "Alice",
            port_a,
            vec![target_b],
            Arc::clone(&sys),
        ));
        let b = Arc::new(NearbyService::new(
            "Bob",
            port_b,
            vec![target_a],
            Arc::clone(&sys),
        ));

        a.start().unwrap();
        b.start().unwrap();

        let cancel = CancelToken::new();
        for _ in 0..10 {
            a.refresh(&cancel).await;
            if !a.peers().is_empty() && !b.peers().is_empty() {
                break;
            }
        }
        assert!(a.peers().iter().any(|p| p.name == "Bob"));
        assert!(b.peers().iter().any(|p| p.name == "Alice"));
        assert!(!a.peers().iter().any(|p| p.id == a.id()));

        // Inject a forged packet from 127.0.0.2 for Bob's id (both exact and uppercase) — must NOT overwrite active peer
        let bob_id = b.id().to_string();
        for spoof_id in [bob_id.clone(), bob_id.to_ascii_uppercase()] {
            let forged_pkt = serde_json::to_vec(&Packet {
                app: NearbyService::APP_NAME.to_string(),
                v: 1,
                t: "hello".to_string(),
                id: spoof_id.clone(),
                name: "EvilBob".to_string(),
                port: 55555,
            })
            .unwrap();
            // Also test direct packet validation & IP pinning via a second socket bound to 127.0.0.2
            let spoof_sock = UdpSocket::bind("127.0.0.2:0").await.unwrap();
            spoof_sock.send_to(&forged_pkt, target_a).await.unwrap();
            let forged_bye = serde_json::to_vec(&Packet {
                app: NearbyService::APP_NAME.to_string(),
                v: 1,
                t: "bye".to_string(),
                id: spoof_id,
                name: "Bob".to_string(),
                port: 0,
            })
            .unwrap();
            spoof_sock.send_to(&forged_bye, target_a).await.unwrap();
        }
        tokio::time::sleep(Duration::from_millis(80)).await;

        let peers = a.peers();
        let bob_peer = peers.iter().find(|p| p.id == bob_id).expect("Bob pinned");
        assert_eq!(bob_peer.name, "Bob");
        assert_eq!(bob_peer.endpoint.ip(), IpAddr::V4(Ipv4Addr::LOCALHOST));

        // Connect over TCP and verify SAS matches on both sides (must send valid Offer frame first)
        let received_sas = Arc::new(Mutex::new(None));
        let rs_clone = Arc::clone(&received_sas);
        let notify = Arc::new(tokio::sync::Notify::new());
        let notify_cl = Arc::clone(&notify);
        b.set_incoming(Some(Arc::new(move |ch, _ip| {
            let rs = Arc::clone(&rs_clone);
            let n = Arc::clone(&notify_cl);
            Box::pin(async move {
                *rs.lock().unwrap() = ch.verification_code().map(str::to_string);
                let _ = ch.receive().await.unwrap();
                ch.send(b"pong").await.unwrap();
                n.notify_one();
            })
        })));

        let offer = br#"{"Sender":"Alice","Files":[{"Name":"Lena.txt","Size":1}]}"#;
        let mut offer_frame = vec![FileTransfer::OFFER];
        offer_frame.extend_from_slice(offer);

        let ch_a = NearbyService::connect(bob_peer, &cancel).await.unwrap();
        ch_a.send(&offer_frame).await.unwrap();
        notify.notified().await;
        assert_eq!(
            ch_a.verification_code(),
            received_sas.lock().unwrap().as_deref()
        );
        assert_eq!(ch_a.receive().await.unwrap(), b"pong");

        b.stop();
        tokio::time::sleep(Duration::from_millis(80)).await;
        assert!(!a.peers().iter().any(|p| p.id == bob_id));
        a.stop();
    }

    #[tokio::test]
    async fn silent_connections_do_not_block_real_transfer_and_handshake_permits_recover() {
        let (port_a, port_b) = pick_two_free_udp_ports();
        let target_a: SocketAddr = SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::LOCALHOST, port_a));
        let target_b: SocketAddr = SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::LOCALHOST, port_b));
        let sys: Arc<dyn SharingSystem> = Arc::new(NoopSharingSystem);

        let a = Arc::new(NearbyService::new("Noah", port_a, vec![target_b], Arc::clone(&sys)));
        let b = Arc::new(NearbyService::new_with_handshake_timeout(
            "Lena",
            port_b,
            vec![target_a],
            Arc::clone(&sys),
            Duration::from_millis(300),
        ));

        let dst_dir = std::env::temp_dir().join(format!("holm-nearby-silent-{}", rand::random::<u64>()));
        let src_dir = std::env::temp_dir().join(format!("holm-nearby-src-{}", rand::random::<u64>()));
        std::fs::create_dir_all(&dst_dir).unwrap();
        std::fs::create_dir_all(&src_dir).unwrap();
        let src_file = src_dir.join("hello.txt");
        std::fs::write(&src_file, b"hello").unwrap();

        let (done_tx, done_rx) = tokio::sync::oneshot::channel();
        let tx_cell = Mutex::new(Some(done_tx));
        let dst_cl = dst_dir.clone();
        b.set_incoming(Some(Arc::new(move |ch, _| {
            let d = dst_cl.clone();
            let c = tx_cell.lock().unwrap().take();
            Box::pin(async move {
                let res = FileTransfer::receive_async(
                    &ch,
                    Box::new(|_, _| Box::pin(async { true })),
                    &d,
                    None,
                    &CancelToken::new(),
                )
                .await;
                if let Some(tx) = c {
                    let _ = tx.send(res);
                }
            })
        })));

        a.start().unwrap();
        b.start().unwrap();
        let cancel = CancelToken::new();
        for _ in 0..10 {
            a.refresh(&cancel).await;
            if !a.peers().is_empty() {
                break;
            }
        }
        let lena = a.peers().into_iter().find(|p| p.name == "Lena").unwrap();

        // Fewer than MaxConcurrentHandshakes silent connections leave real transfer unblocked
        let mut silent = Vec::new();
        for _ in 0..(NearbyService::MAX_CONCURRENT_HANDSHAKES - 1) {
            silent.push(TcpStream::connect(lena.endpoint).await.unwrap());
        }
        tokio::time::sleep(Duration::from_millis(50)).await;

        let ch = NearbyService::connect(&lena, &cancel).await.unwrap();
        assert!(
            FileTransfer::send_async(&ch, "Noah", &[src_file], None, &cancel, false)
                .await
                .unwrap()
        );
        let saved = tokio::time::timeout(Duration::from_secs(5), done_rx)
            .await
            .unwrap()
            .unwrap()
            .unwrap()
            .unwrap();
        assert_eq!(std::fs::read_to_string(&saved[0]).unwrap(), "hello");
        drop(silent);

        // Saturate all handshake permits -> extra connection closed without key -> after timeout permits recover
        let mut flood = Vec::new();
        for _ in 0..NearbyService::MAX_CONCURRENT_HANDSHAKES {
            flood.push(TcpStream::connect(lena.endpoint).await.unwrap());
        }
        tokio::time::sleep(Duration::from_millis(60)).await;
        let mut extra = TcpStream::connect(lena.endpoint).await.unwrap();
        let mut one = [0u8; 1];
        let n = tokio::time::timeout(Duration::from_secs(2), extra.read(&mut one))
            .await
            .unwrap()
            .unwrap_or(0);
        assert_eq!(n, 0);
        drop(flood);

        tokio::time::sleep(Duration::from_millis(450)).await;
        let mut probe = TcpStream::connect(lena.endpoint).await.unwrap();
        let mut hdr = [0u8; 2];
        tokio::time::timeout(Duration::from_secs(2), probe.read_exact(&mut hdr))
            .await
            .unwrap()
            .unwrap();
        let key_len = ((hdr[0] as usize) << 8) | (hdr[1] as usize);
        assert!((32..=512).contains(&key_len));

        a.stop();
        b.stop();
        let _ = std::fs::remove_dir_all(&dst_dir);
        let _ = std::fs::remove_dir_all(&src_dir);
    }

    #[test]
    fn restarted_device_replaces_old_entry_while_namesakes_elsewhere_stay() {
        let now = Instant::now();
        let old = NearbyPeer {
            id: new_guid_d(),
            name: "Lena".into(),
            endpoint: SocketAddr::new(IpAddr::V4(Ipv4Addr::new(192, 168, 1, 20)), 4000),
            last_seen: now,
            authenticated: false,
        };
        let namesake = NearbyPeer {
            id: new_guid_d(),
            name: "Lena".into(),
            endpoint: SocketAddr::new(IpAddr::V4(Ipv4Addr::new(192, 168, 1, 21)), 4000),
            last_seen: now,
            authenticated: false,
        };
        let other = NearbyPeer {
            id: new_guid_d(),
            name: "Noah".into(),
            endpoint: SocketAddr::new(IpAddr::V4(Ipv4Addr::new(192, 168, 1, 20)), 4001),
            last_seen: now,
            authenticated: false,
        };
        let restarted = NearbyPeer {
            id: new_guid_d(),
            name: "Lena".into(),
            endpoint: SocketAddr::new(IpAddr::V4(Ipv4Addr::new(192, 168, 1, 20)), 4100),
            last_seen: now,
            authenticated: false,
        };

        let mut peers = HashMap::new();
        for p in [&old, &namesake, &other, &restarted] {
            peers.insert(p.id.clone(), p.clone());
        }
        NearbyService::remove_restarted_duplicates(&mut peers, &restarted);

        assert!(!peers.contains_key(&old.id));
        assert!(peers.contains_key(&namesake.id));
        assert!(peers.contains_key(&other.id));
        assert!(peers.contains_key(&restarted.id));
    }
}

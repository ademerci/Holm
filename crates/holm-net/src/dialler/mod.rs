//! The dialler (`docs/design/dialler.md`): every connection Holm opens to another computer goes through `Dialler::dial`.
//! It finds the proxy, checks the address against the kind of host, connects and checks the server's certificate
//! against the system's trust store.
mod addr;
mod proxy;
mod table;
mod wire;

use std::{
    collections::HashMap,
    io::{self, ErrorKind, Read, Write},
    net::{IpAddr, Ipv6Addr, Shutdown, SocketAddr, TcpStream},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};

pub use addr::{
    check_server, is_local, is_public, is_public_name, read_relay_setting, server_host_port,
};
use addr::{loose_host_port, norm_host};
pub use proxy::{Proxy, ProxyAnswer, env_proxy, no_proxy_matches, parse_proxy_value};
use rustls::{
    ClientConfig, ClientConnection, StreamOwned, pki_types::CertificateDer, pki_types::ServerName,
};
pub use table::{Hosts, Kind, LIVE_HOSTS, Row, Service, Switch, TABLE, row_of};
use table::{NTFY_HOST, RELAY_HOST, list_matches};
pub use wire::{SystemWire, Wire};

/// One `dial`, counted once the proxy answer is there (*Limits*).
const DIAL_LIMIT: Duration = Duration::from_secs(15);
const TRANSIT_PER_ADDRESS: Duration = Duration::from_secs(5);
const PROXY_QUESTION: Duration = Duration::from_secs(5);
const PROXY_KEPT: Duration = Duration::from_secs(5 * 60);
const POLL: Duration = Duration::from_millis(100);
const CONNECT_HEAD_MAX: usize = 16 * 1024;

/// The settings the dialler reads (effect `Net(NetSettings)`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NetSettings {
    pub friends_server: Option<String>,
    pub relay: Option<String>,
    pub allow_legacy_ntfy: bool,
    pub air_drop: bool,
    pub ai_usage: bool,
    pub weather: bool,
    pub lyrics: bool,
    pub media_controls: bool,
    pub focumon: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Build {
    Release,
    Dev,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    Host {
        host: String,
        port: u16,
    },
    /// The server text of a card (`Relay`, `OwnInbox` or `Ntfy`; step 3 picks the row).
    Inbox(String),
}

impl Target {
    pub fn host(host: &str, port: u16) -> Self {
        Target::Host {
            host: host.to_string(),
            port,
        }
    }
}

/// The codes of *When something goes wrong*.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DialError {
    NotListed,
    Cancelled,
    SwitchedOff,
    LiveInDevBuild,
    Untrusted,
    ProxyNoCheck,
    NoAddress(ErrorKind),
    PrivateAddress,
    NotLocal,
    Connect(ErrorKind),
    Timeout,
    ProxyRefused,
    ProxySignIn,
    Certificate,
}

impl DialError {
    /// The `io::ErrorKind` for the reason text of `storage.md` S10.
    pub fn kind(self) -> Option<ErrorKind> {
        match self {
            DialError::NoAddress(k) | DialError::Connect(k) => Some(k),
            DialError::Timeout => Some(ErrorKind::TimedOut),
            _ => None,
        }
    }
}

/// The parts the program builds the dialler with (`dialler.md` *Inputs and outputs*).
pub struct Parts {
    /// Blocking question to the backend's `Proxy` trait for `https://host:port/`.
    pub proxy: Arc<dyn Fn(&str) -> ProxyAnswer + Send + Sync>,
    /// The adapters of this computer: (address, mask).
    pub interfaces: Arc<dyn Fn() -> Vec<(IpAddr, IpAddr)> + Send + Sync>,
    pub wire: Arc<dyn Wire>,
    /// Empty in the program; only a test in the source code adds one.
    pub test_roots: Vec<CertificateDer<'static>>,
    pub build: Build,
    /// Dev addresses by service; read only in a `dev` build.
    pub dev: Vec<(Service, String)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct DevAddress {
    text: String,
    tls: bool,
    host: String,
    port: u16,
}

/// A byte stream, TLS or plain as the row says.
pub struct Connection {
    stream: Stream,
}

enum Stream {
    Plain(TcpStream),
    Tls(Box<StreamOwned<ClientConnection, TcpStream>>),
}

/// Shuts the socket of a connection from any thread.
pub struct Closer(TcpStream);

impl Closer {
    pub fn close(&self) {
        let _ = self.0.shutdown(Shutdown::Both);
    }
}

impl Connection {
    fn tcp(&self) -> &TcpStream {
        match &self.stream {
            Stream::Plain(t) => t,
            Stream::Tls(s) => &s.sock,
        }
    }
    pub fn is_tls(&self) -> bool {
        matches!(self.stream, Stream::Tls(_))
    }
    pub fn closer(&self) -> io::Result<Closer> {
        self.tcp().try_clone().map(Closer)
    }
    pub fn set_read_timeout(&self, t: Option<Duration>) -> io::Result<()> {
        self.tcp().set_read_timeout(t)
    }
    pub fn set_write_timeout(&self, t: Option<Duration>) -> io::Result<()> {
        self.tcp().set_write_timeout(t)
    }
    /// A reader and a writer half over the same socket (planner, finding 11 of 2.5), for the channel of a nearby
    /// send. Plain connections only: a TLS stream has one state for both directions (`Unsupported`).
    pub fn split(self) -> io::Result<(Connection, Connection)> {
        match self.stream {
            Stream::Plain(t) => {
                let w = t.try_clone()?;
                Ok((
                    Connection {
                        stream: Stream::Plain(t),
                    },
                    Connection {
                        stream: Stream::Plain(w),
                    },
                ))
            }
            Stream::Tls(_) => Err(io::ErrorKind::Unsupported.into()),
        }
    }
}

impl Read for Connection {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        match &mut self.stream {
            Stream::Plain(t) => t.read(buf),
            Stream::Tls(s) => s.read(buf),
        }
    }
}

impl Write for Connection {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        match &mut self.stream {
            Stream::Plain(t) => t.write(buf),
            Stream::Tls(s) => s.write(buf),
        }
    }
    fn flush(&mut self) -> io::Result<()> {
        match &mut self.stream {
            Stream::Plain(t) => t.flush(),
            Stream::Tls(s) => s.flush(),
        }
    }
}

pub struct Dialler {
    proxy: Arc<dyn Fn(&str) -> ProxyAnswer + Send + Sync>,
    interfaces: Arc<dyn Fn() -> Vec<(IpAddr, IpAddr)> + Send + Sync>,
    wire: Arc<dyn Wire>,
    build: Build,
    dev: HashMap<Service, DevAddress>,
    tls: Arc<ClientConfig>,
    settings: Mutex<Option<NetSettings>>,
    proxies: Mutex<HashMap<(String, u16), (Instant, ProxyAnswer)>>,
}

enum ProxyReply {
    Ok(TcpStream),
    SignIn,
    Otherwise,
    Io(ErrorKind),
}

impl Dialler {
    pub fn new(parts: Parts) -> Result<Self, rustls::Error> {
        let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
        let verifier = if parts.test_roots.is_empty() {
            rustls_platform_verifier::Verifier::new(provider.clone())?
        } else {
            rustls_platform_verifier::Verifier::new_with_extra_roots(
                parts.test_roots,
                provider.clone(),
            )?
        };
        let tls = ClientConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()?
            .dangerous()
            .with_custom_certificate_verifier(Arc::new(verifier))
            .with_no_client_auth();
        let dev = if parts.build == Build::Dev {
            parts
                .dev
                .into_iter()
                .filter_map(|(s, t)| dev_address(s, &t).map(|d| (s, d)))
                .collect()
        } else {
            HashMap::new() // a release build has no dev path
        };
        Ok(Dialler {
            proxy: parts.proxy,
            interfaces: parts.interfaces,
            wire: parts.wire,
            build: parts.build,
            dev,
            tls: Arc::new(tls),
            settings: Mutex::new(None),
            proxies: Mutex::new(HashMap::new()),
        })
    }

    /// Effect `Net(NetSettings)`: acts on the next `dial`.
    pub fn set_settings(&self, s: NetSettings) {
        *self.settings.lock().unwrap_or_else(|e| e.into_inner()) = Some(s);
    }

    /// The network changed: drop the proxy answers.
    pub fn network_changed(&self) {
        self.proxies
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
    }

    /// Open one connection (`dialler.md` *Steps*).
    pub fn dial(
        &self,
        service: Service,
        target: &Target,
        deadline: Option<Instant>,
        cancel: &Arc<AtomicBool>,
    ) -> Result<Connection, DialError> {
        let settings = self
            .settings
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        let s = settings.as_ref();
        let (service, host, port) = match target {
            Target::Inbox(text) => {
                if !matches!(service, Service::Relay | Service::OwnInbox | Service::Ntfy) {
                    return Err(DialError::NotListed);
                }
                self.inbox(text, s)?
            }
            Target::Host { host, port } => (service, norm_host(host), *port),
        };
        let row = row_of(service);
        // step 1, dev path
        if let Some(dev) = self.dev_for(service)
            && (names_live(row, &host, port)
                || (host.as_str(), port) == (dev.host.as_str(), dev.port))
        {
            if !switched_on(row.switch, s) {
                return Err(DialError::SwitchedOff);
            }
            return self.dial_dev(row, dev, deadline, cancel);
        }
        self.check_row(row, &host, port, s)?;
        if !switched_on(row.switch, s) {
            return Err(DialError::SwitchedOff);
        }
        if self.build == Build::Dev && LIVE_HOSTS.contains(&host.as_str()) {
            return Err(DialError::LiveInDevBuild);
        }
        let tcp = match row.kind {
            Kind::Local => {
                let ip: IpAddr = host.parse().map_err(|_| DialError::NotLocal)?;
                if !is_local(ip, &(self.interfaces)()) {
                    return Err(DialError::NotLocal);
                }
                let until = limit(deadline, Instant::now() + DIAL_LIMIT);
                self.connect_addrs(&[SocketAddr::new(ip, port)], Some(until), None, cancel)?
            }
            Kind::AddressesOnly => self.dial_transit(&host, port, deadline, cancel)?,
            Kind::Fixed if service == Service::Transit => {
                self.dial_transit(&host, port, deadline, cancel)?
            }
            Kind::Named => {
                let public = match host.parse::<IpAddr>() {
                    Ok(ip) => is_public(ip),
                    Err(_) => is_public_name(&host),
                };
                if !public {
                    return Err(DialError::PrivateAddress);
                }
                if self.proxy_answer(&host, port, cancel)? != ProxyAnswer::Direct {
                    return Err(DialError::ProxyNoCheck);
                }
                let until = limit(deadline, Instant::now() + DIAL_LIMIT);
                let addrs = self.lookup(&host, port, Some(until), cancel)?;
                if !addrs.iter().all(|a| is_public(a.ip())) {
                    return Err(DialError::PrivateAddress);
                }
                self.connect_addrs(&addrs, Some(until), None, cancel)?
            }
            Kind::Fixed => {
                let answer = self.proxy_answer(&host, port, cancel)?;
                let until = limit(deadline, Instant::now() + DIAL_LIMIT);
                match answer {
                    ProxyAnswer::Proxies(list) if list.is_empty() => {
                        return Err(DialError::ProxyRefused);
                    }
                    ProxyAnswer::Proxies(list) => {
                        self.via_proxies(&list, &host, port, until, cancel)?
                    }
                    ProxyAnswer::Direct => {
                        let addrs = self.lookup(&host, port, Some(until), cancel)?;
                        if row.public_only && !addrs.iter().all(|a| is_public(a.ip())) {
                            return Err(DialError::PrivateAddress);
                        }
                        self.connect_addrs(&addrs, Some(until), None, cancel)?
                    }
                }
            }
        };
        if matches!(
            service,
            Service::Transit | Service::OwnTransit | Service::Nearby
        ) {
            keep_alive(&tcp);
        }
        if row.tls {
            let until = limit(deadline, Instant::now() + DIAL_LIMIT);
            self.handshake(tcp, &host, until, cancel)
        } else {
            Ok(Connection {
                stream: Stream::Plain(tcp),
            })
        }
    }

    fn dev_for(&self, service: Service) -> Option<&DevAddress> {
        self.dev.get(&service)
    }

    /// Step 3 (CRY-026).
    fn inbox(
        &self,
        text: &str,
        s: Option<&NetSettings>,
    ) -> Result<(Service, String, u16), DialError> {
        let t = text.trim().trim_end_matches('/');
        let dev_relay = self.dev_for(Service::Relay);
        let (h, p) =
            server_host_port(t, dev_relay.map(|d| d.text.as_str())).ok_or(DialError::Untrusted)?;
        if (h == RELAY_HOST && p == 443) || dev_relay.is_some_and(|d| d.host == h && d.port == p) {
            return Ok((Service::Relay, h, p));
        }
        if h == NTFY_HOST && p == 443 {
            return match s.is_some_and(|s| s.allow_legacy_ntfy) {
                true => Ok((Service::Ntfy, h, p)),
                false => Err(DialError::Untrusted),
            };
        }
        if self.own_inbox(s).is_some_and(|(oh, op)| oh == h && op == p) {
            return Ok((Service::OwnInbox, h, p));
        }
        Err(DialError::Untrusted)
    }

    /// The `OwnInbox` row: host and port of `FriendsServer`, `None` when it counts as not set.
    fn own_inbox(&self, s: Option<&NetSettings>) -> Option<(String, u16)> {
        let text = s?.friends_server.as_deref()?.trim().trim_end_matches('/');
        let dev_relay = self.dev_for(Service::Relay);
        let (h, p) = server_host_port(text, dev_relay.map(|d| d.text.as_str()))?;
        let relay =
            (h == RELAY_HOST && p == 443) || dev_relay.is_some_and(|d| d.host == h && d.port == p);
        let ntfy_off = h == NTFY_HOST && p == 443 && !s?.allow_legacy_ntfy;
        (!relay && !ntfy_off).then_some((h, p))
    }

    fn check_row(
        &self,
        row: &Row,
        host: &str,
        port: u16,
        s: Option<&NetSettings>,
    ) -> Result<(), DialError> {
        let ok = match row.hosts {
            Hosts::List(list) => list_matches(list, host) && row.port.is_none_or(|p| p == port),
            Hosts::FromSettings if row.service == Service::OwnInbox => self
                .own_inbox(s)
                .is_some_and(|(h, p)| h == host && p == port),
            Hosts::FromSettings => read_relay_setting(s.and_then(|s| s.relay.as_deref()))
                .is_some_and(|(h, p)| norm_host(&h) == host && p == port),
            // the Cover row is used on Linux only (*Windows and Linux*)
            Hosts::Any => cfg!(not(windows)),
            Hosts::Ip(fixed) => {
                host.parse::<IpAddr>().map_err(|_| DialError::NotLocal)?;
                fixed.is_none_or(|f| f == host)
            }
        };
        if ok {
            Ok(())
        } else {
            Err(DialError::NotListed)
        }
    }

    fn dial_dev(
        &self,
        row: &Row,
        dev: &DevAddress,
        deadline: Option<Instant>,
        cancel: &Arc<AtomicBool>,
    ) -> Result<Connection, DialError> {
        let until = limit(deadline, Instant::now() + DIAL_LIMIT);
        let addrs = self.lookup(&dev.host, dev.port, Some(until), cancel)?;
        let ifs = (self.interfaces)();
        if !addrs.iter().all(|a| is_local(a.ip(), &ifs)) {
            return Err(DialError::NotLocal);
        }
        let tcp = self.connect_addrs(&addrs, Some(until), None, cancel)?;
        if row.service == Service::Transit {
            keep_alive(&tcp);
        }
        if dev.tls {
            self.handshake(tcp, &dev.host, until, cancel)
        } else {
            Ok(Connection {
                stream: Stream::Plain(tcp),
            })
        }
    }

    /// `Transit` and `OwnTransit` (step 5, `formats-channel.md` 5.1): all addresses public, IPv4 first, 5 s each.
    fn dial_transit(
        &self,
        host: &str,
        port: u16,
        deadline: Option<Instant>,
        cancel: &Arc<AtomicBool>,
    ) -> Result<TcpStream, DialError> {
        let mut addrs = self.lookup(host, port, deadline, cancel)?;
        if !addrs.iter().all(|a| is_public(a.ip())) {
            return Err(DialError::PrivateAddress);
        }
        addrs.sort_by_key(|a| a.is_ipv6()); // stable: system order inside each family
        self.connect_addrs(&addrs, deadline, Some(TRANSIT_PER_ADDRESS), cancel)
    }

    /// Run `f` on a helper thread; look at `cancel` and `until` at least every 100 ms; a late answer is dropped.
    fn wait<T: Send + 'static>(
        &self,
        cancel: &AtomicBool,
        until: Option<Instant>,
        f: impl FnOnce() -> T + Send + 'static,
    ) -> Result<T, DialError> {
        let (tx, rx) = mpsc::channel();
        // shortcut: std::thread::spawn, not the program's spawn of crates.md; switch when holm wires it in.
        thread::spawn(move || {
            let _ = tx.send(f());
        });
        loop {
            if cancel.load(Ordering::SeqCst) {
                return Err(DialError::Cancelled);
            }
            let step = match until {
                Some(u) => {
                    let now = Instant::now();
                    if now >= u {
                        return Err(DialError::Timeout);
                    }
                    (u - now).min(POLL)
                }
                None => POLL,
            };
            match rx.recv_timeout(step) {
                Ok(v) => return Ok(v),
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    return Err(DialError::Connect(ErrorKind::Other));
                }
            }
        }
    }

    fn lookup(
        &self,
        host: &str,
        port: u16,
        until: Option<Instant>,
        cancel: &AtomicBool,
    ) -> Result<Vec<SocketAddr>, DialError> {
        let (wire, h) = (self.wire.clone(), host.to_string());
        match self.wait(cancel, until, move || wire.lookup(&h, port))? {
            Ok(v) if v.is_empty() => Err(DialError::NoAddress(ErrorKind::NotFound)),
            Ok(v) => Ok(v),
            Err(e) => Err(DialError::NoAddress(e.kind())),
        }
    }

    /// Tries the addresses in turn, each with an equal share of the time left (or `per` each).
    fn connect_addrs(
        &self,
        addrs: &[SocketAddr],
        until: Option<Instant>,
        per: Option<Duration>,
        cancel: &AtomicBool,
    ) -> Result<TcpStream, DialError> {
        let mut last = ErrorKind::NotConnected;
        for (i, &a) in addrs.iter().enumerate() {
            let now = Instant::now();
            let share = match until {
                Some(u) if now >= u => return Err(DialError::Timeout),
                Some(u) => Some((u - now) / (addrs.len() - i) as u32),
                None => None,
            };
            let t = match (share, per) {
                (Some(s), Some(p)) => s.min(p),
                (Some(s), None) => s,
                (None, Some(p)) => p,
                (None, None) => DIAL_LIMIT,
            };
            let wire = self.wire.clone();
            match self.wait(cancel, Some(now + t), move || wire.connect(a, t)) {
                Ok(Ok(s)) => return Ok(s),
                Ok(Err(e)) => last = e.kind(),
                Err(DialError::Timeout) => last = ErrorKind::TimedOut,
                Err(e) => return Err(e),
            }
        }
        if until.is_some_and(|u| Instant::now() >= u) {
            Err(DialError::Timeout)
        } else {
            Err(DialError::Connect(last))
        }
    }

    /// Step 2, asked on a helper thread; kept 5 minutes; not answered within 5 s: `Direct`, not kept.
    fn proxy_answer(
        &self,
        host: &str,
        port: u16,
        cancel: &AtomicBool,
    ) -> Result<ProxyAnswer, DialError> {
        let key = (host.to_string(), port);
        if let Some((at, a)) = self
            .proxies
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(&key)
            && at.elapsed() < PROXY_KEPT
        {
            return Ok(a.clone());
        }
        let shown = if host.parse::<Ipv6Addr>().is_ok() {
            format!("[{host}]")
        } else {
            host.to_string()
        };
        let url = format!("https://{shown}:{port}/");
        let proxy = self.proxy.clone();
        match self.wait(cancel, Some(Instant::now() + PROXY_QUESTION), move || {
            proxy(&url)
        }) {
            Ok(a) => {
                self.proxies
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .insert(key, (Instant::now(), a.clone()));
                Ok(a)
            }
            Err(DialError::Timeout) => Ok(ProxyAnswer::Direct),
            Err(e) => Err(e),
        }
    }

    /// Step 5 with a proxy: `CONNECT` through the proxies in turn.
    fn via_proxies(
        &self,
        list: &[Proxy],
        host: &str,
        port: u16,
        until: Instant,
        cancel: &AtomicBool,
    ) -> Result<TcpStream, DialError> {
        let mut answered = false;
        let mut last = ErrorKind::NotConnected;
        let shown = if host.parse::<Ipv6Addr>().is_ok() {
            format!("[{host}]:{port}")
        } else {
            format!("{host}:{port}")
        };
        for (i, p) in list.iter().enumerate() {
            let now = Instant::now();
            if now >= until {
                return Err(DialError::Timeout);
            }
            let pu = now + (until - now) / (list.len() - i) as u32;
            let mut req = format!("CONNECT {shown} HTTP/1.1\r\nHost: {shown}\r\n");
            if let Some(user) = &p.user {
                let cred = format!("{user}:{}", p.password.as_deref().unwrap_or(""));
                req += &format!("Proxy-Authorization: Basic {}\r\n", base64(cred.as_bytes()));
            }
            req += "\r\n";
            let reply = self
                .lookup(&p.host, p.port, Some(pu), cancel)
                .and_then(|addrs| {
                    let tcp = self.connect_addrs(&addrs, Some(pu), None, cancel)?;
                    let closer = tcp.try_clone().map_err(|e| DialError::Connect(e.kind()))?;
                    self.wait(cancel, Some(pu), move || connect_exchange(tcp, &req, pu))
                        .inspect_err(|_| {
                            let _ = closer.shutdown(Shutdown::Both);
                        })
                });
            match reply {
                Ok(ProxyReply::Ok(tcp)) => return Ok(tcp),
                Ok(ProxyReply::SignIn) => return Err(DialError::ProxySignIn),
                Ok(ProxyReply::Otherwise) => answered = true,
                Ok(ProxyReply::Io(k)) | Err(DialError::NoAddress(k) | DialError::Connect(k)) => {
                    last = k
                }
                Err(DialError::Timeout) => last = ErrorKind::TimedOut,
                Err(e) => return Err(e),
            }
        }
        if answered {
            Err(DialError::ProxyRefused)
        } else if last == ErrorKind::TimedOut || Instant::now() >= until {
            Err(DialError::Timeout)
        } else {
            Err(DialError::Connect(last))
        }
    }

    /// Step 7: TLS with the host as server name, checked by `rustls-platform-verifier`; no way to skip it.
    fn handshake(
        &self,
        tcp: TcpStream,
        host: &str,
        until: Instant,
        cancel: &AtomicBool,
    ) -> Result<Connection, DialError> {
        let name = ServerName::try_from(host.to_string())
            .map_err(|_| DialError::Connect(ErrorKind::InvalidInput))?;
        let mut conn = ClientConnection::new(self.tls.clone(), name)
            .map_err(|_| DialError::Connect(ErrorKind::Other))?;
        let closer = tcp.try_clone().map_err(|e| DialError::Connect(e.kind()))?;
        let left = until
            .saturating_duration_since(Instant::now())
            .max(Duration::from_millis(1));
        let _ = tcp.set_read_timeout(Some(left));
        let _ = tcp.set_write_timeout(Some(left));
        let r = self.wait(cancel, Some(until), move || {
            let mut tcp = tcp;
            while conn.is_handshaking() {
                conn.complete_io(&mut tcp)?;
            }
            Ok::<_, io::Error>((conn, tcp))
        });
        match r {
            Ok(Ok((conn, tcp))) => {
                let _ = tcp.set_read_timeout(None);
                let _ = tcp.set_write_timeout(None);
                Ok(Connection {
                    stream: Stream::Tls(Box::new(StreamOwned::new(conn, tcp))),
                })
            }
            Ok(Err(e)) => Err(if is_certificate(&e) {
                DialError::Certificate
            } else if Instant::now() >= until {
                DialError::Timeout
            } else {
                DialError::Connect(e.kind())
            }),
            Err(e) => {
                let _ = closer.shutdown(Shutdown::Both);
                Err(e)
            }
        }
    }
}

fn limit(deadline: Option<Instant>, own: Instant) -> Instant {
    deadline.map_or(own, |d| d.min(own))
}

fn names_live(row: &Row, host: &str, port: u16) -> bool {
    matches!(row.hosts, Hosts::List(l) if list_matches(l, host)) && row.port == Some(port)
}

fn switched_on(switch: Switch, s: Option<&NetSettings>) -> bool {
    let Some(s) = s else {
        return switch == Switch::Never;
    };
    match switch {
        Switch::Never => true,
        Switch::AirDrop => s.air_drop,
        Switch::AirDropAndNtfy => s.air_drop && s.allow_legacy_ntfy,
        Switch::AiUsage => s.ai_usage,
        Switch::Weather => s.weather,
        Switch::Lyrics => s.lyrics,
        Switch::MediaControls => s.media_controls,
        Switch::Focumon => s.focumon,
    }
}

fn dev_address(service: Service, text: &str) -> Option<DevAddress> {
    if !matches!(
        service,
        Service::Relay
            | Service::Ntfy
            | Service::Account
            | Service::Transit
            | Service::Anthropic
            | Service::Copilot
            | Service::Cursor
    ) {
        return None;
    }
    let (tls, (host, port)) = if service == Service::Transit {
        let (h, p) = text.rsplit_once(':')?;
        (false, (norm_host(h), p.parse().ok()?))
    } else {
        (
            text.get(..8)
                .is_some_and(|s| s.eq_ignore_ascii_case("https://")),
            loose_host_port(text)?,
        )
    };
    Some(DevAddress {
        text: text.to_string(),
        tls,
        host,
        port,
    })
}

fn keep_alive(tcp: &TcpStream) {
    let ka = socket2::TcpKeepalive::new().with_time(Duration::from_secs(60));
    let _ = socket2::SockRef::from(tcp).set_tcp_keepalive(&ka);
}

fn is_certificate(e: &io::Error) -> bool {
    matches!(
        e.get_ref().and_then(|i| i.downcast_ref::<rustls::Error>()),
        Some(rustls::Error::InvalidCertificate(_))
    )
}

fn connect_exchange(mut tcp: TcpStream, req: &str, until: Instant) -> ProxyReply {
    let left = until
        .saturating_duration_since(Instant::now())
        .max(Duration::from_millis(1));
    let _ = tcp.set_read_timeout(Some(left));
    let _ = tcp.set_write_timeout(Some(left));
    if let Err(e) = tcp.write_all(req.as_bytes()) {
        return ProxyReply::Io(e.kind());
    }
    // byte by byte, so nothing after the head is taken from the tunnel
    let mut head = Vec::new();
    let mut b = [0u8; 1];
    while !head.ends_with(b"\r\n\r\n") {
        if head.len() >= CONNECT_HEAD_MAX {
            return ProxyReply::Otherwise;
        }
        match tcp.read(&mut b) {
            Ok(0) => {
                return if head.is_empty() {
                    ProxyReply::Io(ErrorKind::UnexpectedEof)
                } else {
                    ProxyReply::Otherwise
                };
            }
            Ok(_) => head.push(b[0]),
            Err(e) => return ProxyReply::Io(e.kind()),
        }
    }
    let status = head
        .splitn(3, |&c| c == b' ')
        .nth(1)
        .and_then(|s| std::str::from_utf8(s).ok()?.parse::<u16>().ok());
    match status {
        Some(200..=299) if head.starts_with(b"HTTP/1.") => {
            let _ = tcp.set_read_timeout(None);
            let _ = tcp.set_write_timeout(None);
            ProxyReply::Ok(tcp)
        }
        Some(407) => ProxyReply::SignIn,
        _ => ProxyReply::Otherwise,
    }
}

// shortcut: a local base64 for the one Basic header until holm-base has its base64 kinds (package 0.2).
fn base64(data: &[u8]) -> String {
    const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for c in data.chunks(3) {
        let n = u32::from(c[0]) << 16
            | u32::from(*c.get(1).unwrap_or(&0)) << 8
            | u32::from(*c.get(2).unwrap_or(&0));
        for i in 0..4 {
            out.push(if i <= c.len() {
                A[(n >> (18 - 6 * i) & 63) as usize] as char
            } else {
                '='
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_matches_rfc4648() {
        for (i, o) in [
            ("", ""),
            ("f", "Zg=="),
            ("fo", "Zm8="),
            ("foo", "Zm9v"),
            ("foobar", "Zm9vYmFy"),
        ] {
            assert_eq!(base64(i.as_bytes()), o);
        }
    }
}

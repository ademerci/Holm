//! Tests of `docs/design/dialler.md` (*Tests*). All on loopback with a recording fake `wire`; nothing live.
use std::{
    collections::HashMap,
    io::{self, Read, Write},
    net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener, TcpStream},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use holm_net::dialler::*;
use rustls::{
    ServerConfig, ServerConnection, StreamOwned,
    pki_types::{CertificateDer, PrivateKeyDer, pem::PemObject},
};

// ---------- fakes ----------

#[derive(Default)]
struct FakeWire {
    answers: HashMap<String, Vec<IpAddr>>,
    /// Every connect goes here (a local test server) instead.
    redirect: Option<SocketAddr>,
    /// Connect for real to the address given (loopback servers of the test).
    real: bool,
    hang_lookup: bool,
    hang_connect: bool,
    log: Mutex<Vec<String>>,
}

impl FakeWire {
    fn log(&self) -> Vec<String> {
        self.log.lock().unwrap().clone()
    }
}

fn hang() -> ! {
    loop {
        thread::sleep(Duration::from_secs(3600));
    }
}

impl Wire for FakeWire {
    fn lookup(&self, host: &str, port: u16) -> io::Result<Vec<SocketAddr>> {
        self.log.lock().unwrap().push(format!("lookup {host}"));
        if self.hang_lookup {
            hang();
        }
        if let Ok(ip) = host.parse::<IpAddr>() {
            return Ok(vec![SocketAddr::new(ip, port)]);
        }
        match self.answers.get(host) {
            Some(ips) => Ok(ips.iter().map(|&ip| SocketAddr::new(ip, port)).collect()),
            None => Ok(vec![SocketAddr::new(PUBLIC, port)]),
        }
    }

    fn connect(&self, addr: SocketAddr, timeout: Duration) -> io::Result<TcpStream> {
        self.log.lock().unwrap().push(format!("connect {addr}"));
        if self.hang_connect {
            hang();
        }
        match (self.redirect, self.real) {
            (Some(r), _) => TcpStream::connect_timeout(&r, timeout),
            (None, true) => TcpStream::connect_timeout(&addr, timeout),
            _ => Err(io::ErrorKind::ConnectionRefused.into()),
        }
    }
}

const PUBLIC: IpAddr = IpAddr::V4(Ipv4Addr::new(93, 184, 216, 34));

fn direct() -> Arc<dyn Fn(&str) -> ProxyAnswer + Send + Sync> {
    Arc::new(|_| ProxyAnswer::Direct)
}

fn make(
    build: Build,
    wire: Arc<FakeWire>,
    proxy: Arc<dyn Fn(&str) -> ProxyAnswer + Send + Sync>,
    dev: Vec<(Service, String)>,
) -> Dialler {
    Dialler::new(Parts {
        proxy,
        interfaces: Arc::new(|| {
            vec![(
                IpAddr::V4(Ipv4Addr::new(192, 168, 7, 20)),
                IpAddr::V4(Ipv4Addr::new(255, 255, 255, 0)),
            )]
        }),
        wire,
        test_roots: CertificateDer::pem_slice_iter(include_bytes!("fixtures/test-root.pem"))
            .map(|c| c.unwrap())
            .collect(),
        build,
        dev,
    })
    .unwrap()
}

fn all_on() -> NetSettings {
    NetSettings {
        friends_server: None,
        relay: None,
        allow_legacy_ntfy: true,
        air_drop: true,
        ai_usage: true,
        weather: true,
        lyrics: true,
        media_controls: true,
        focumon: true,
    }
}

fn go() -> Arc<AtomicBool> {
    Arc::new(AtomicBool::new(false))
}

fn dial(d: &Dialler, s: Service, host: &str, port: u16) -> Result<Connection, DialError> {
    d.dial(s, &Target::host(host, port), None, &go())
}

/// A TLS server on loopback for one connection; echoes one byte.
fn tls_server(cert: &'static [u8], key: &'static [u8]) -> SocketAddr {
    let certs: Vec<CertificateDer> = CertificateDer::pem_slice_iter(cert)
        .map(|c| c.unwrap())
        .collect();
    let key = PrivateKeyDer::from_pem_slice(key).unwrap();
    let config = ServerConfig::builder_with_provider(Arc::new(
        rustls::crypto::aws_lc_rs::default_provider(),
    ))
    .with_safe_default_protocol_versions()
    .unwrap()
    .with_no_client_auth()
    .with_single_cert(certs, key)
    .unwrap();
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = l.local_addr().unwrap();
    thread::spawn(move || {
        let (tcp, _) = l.accept().unwrap();
        let mut s = StreamOwned::new(ServerConnection::new(Arc::new(config)).unwrap(), tcp);
        let mut b = [0u8; 1];
        if s.read_exact(&mut b).is_ok() {
            let _ = s.write_all(&b);
            let _ = s.flush();
        }
    });
    addr
}

const GOOD: (&[u8], &[u8]) = (
    include_bytes!("fixtures/good-cert.pem"),
    include_bytes!("fixtures/good-key.pem"),
);
const WRONG: (&[u8], &[u8]) = (
    include_bytes!("fixtures/wrong-cert.pem"),
    include_bytes!("fixtures/wrong-key.pem"),
);

fn echo(mut c: Connection) {
    c.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    c.write_all(b"x").unwrap();
    c.flush().unwrap();
    let mut b = [0u8; 1];
    c.read_exact(&mut b).unwrap();
    assert_eq!(&b, b"x");
}

// ---------- T1 ----------

#[test]
fn t1_table_hosts_match_own_copy() {
    let copy: &[(Service, &[&str])] = &[
        (Service::Relay, &["relay.holmnotch.ch"]),
        (Service::Ntfy, &["ntfy.sh"]),
        (Service::Transit, &["transit.magic-wormhole.io"]),
        (
            Service::Account,
            &[
                "identitytoolkit.googleapis.com",
                "securetoken.googleapis.com",
                "firestore.googleapis.com",
            ],
        ),
        (Service::UpdateCheck, &["api.github.com"]),
        (
            Service::UpdateDownload,
            &[
                "github.com",
                "githubusercontent.com",
                "*.githubusercontent.com",
            ],
        ),
        (Service::Copilot, &["api.github.com"]),
        (Service::Cursor, &["api2.cursor.sh", "cursor.com"]),
        (Service::Anthropic, &["api.anthropic.com"]),
        (
            Service::Weather,
            &["geocoding-api.open-meteo.com", "api.open-meteo.com"],
        ),
        (Service::GifSearch, &["api.giphy.com"]),
        (
            Service::GifPicture,
            &[
                "media.giphy.com",
                "media0.giphy.com",
                "media1.giphy.com",
                "media2.giphy.com",
                "media3.giphy.com",
                "media4.giphy.com",
                "i.giphy.com",
                "media.tenor.com",
                "media1.tenor.com",
                "media2.tenor.com",
                "c.tenor.com",
            ],
        ),
        (Service::Lyrics, &["lrclib.net"]),
        (Service::SpeedTest, &["speed.cloudflare.com"]),
        (Service::FocumonPicture, &["focumon.com", "*.focumon.com"]),
    ];
    let listed: Vec<_> = TABLE
        .iter()
        .filter(|r| matches!(r.hosts, Hosts::List(_)))
        .collect();
    assert_eq!(listed.len(), copy.len());
    for (s, hosts) in copy {
        match row_of(*s).hosts {
            Hosts::List(l) => assert_eq!(l, *hosts, "{s:?}"),
            other => panic!("{s:?}: {other:?}"),
        }
    }
    assert_eq!(TABLE.len(), 20);
}

#[test]
fn t1_no_tcp_connect_outside_the_dialler() {
    let crates = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let allowed = std::path::Path::new("holm-net").join("src").join("dialler");
    let patterns = [
        "TcpStream::connect",
        "connect_timeout(",
        "tungstenite::connect(",
        "tungstenite::client::connect",
        "ureq::get(",
        "ureq::post(",
        "ureq::put(",
        "ureq::delete(",
        "ureq::head(",
        "ureq::run(",
        "ureq::agent(",
    ];
    let mut found = Vec::new();
    let mut stack = vec![crates.clone()];
    while let Some(dir) = stack.pop() {
        for e in std::fs::read_dir(&dir).unwrap() {
            let p = e.unwrap().path();
            let name = p.file_name().unwrap().to_string_lossy().to_string();
            if p.is_dir() {
                if !["tests", "benches", "target"].contains(&name.as_str()) {
                    stack.push(p);
                }
                continue;
            }
            if p.extension().is_none_or(|x| x != "rs")
                || p.strip_prefix(&crates).unwrap().starts_with(&allowed)
            {
                continue;
            }
            let text = std::fs::read_to_string(&p).unwrap();
            // without test code: everything from the first test module on
            let code = text.split("#[cfg(test)]").next().unwrap();
            let socket2_connect = code.contains("socket2") && code.contains(".connect(");
            for pat in patterns {
                if code.contains(pat) {
                    found.push(format!("{}: {pat}", p.display()));
                }
            }
            if socket2_connect {
                found.push(format!("{}: socket2 connect", p.display()));
            }
        }
    }
    assert!(
        found.is_empty(),
        "TCP connect outside the dialler: {found:#?}"
    );
}

#[test]
fn t1_host_outside_the_table_is_not_listed() {
    let w = Arc::new(FakeWire::default());
    let d = make(Build::Release, w.clone(), direct(), vec![]);
    d.set_settings(all_on());
    for (s, h, p) in [
        (Service::UpdateCheck, "evil.example", 443),
        (Service::UpdateCheck, "api.github.com", 80),
        (Service::Weather, "api.github.com", 443),
        (Service::UpdateDownload, "evilgithubusercontent.com", 443),
        (Service::Antigravity, "10.0.0.1", 80),
        (Service::OwnInbox, "inbox.example.org", 443), // FriendsServer unset: empty row
    ] {
        assert_eq!(
            dial(&d, s, h, p).err(),
            Some(DialError::NotListed),
            "{s:?} {h}:{p}"
        );
    }
    assert!(w.log().is_empty());
}

// ---------- T3 ----------

type Row3 = (Service, &'static str, u16);
type Case = (fn(&mut NetSettings), &'static [Row3]);

#[test]
fn t3_each_switch_off_gives_switched_off() {
    let w = Arc::new(FakeWire::default());
    let d = make(Build::Release, w.clone(), direct(), vec![]);
    // before the first settings every row with a switch is off
    assert_eq!(
        dial(&d, Service::Lyrics, "lrclib.net", 443).err(),
        Some(DialError::SwitchedOff)
    );
    let cases: &[Case] = &[
        (
            |s| s.air_drop = false,
            &[
                (Service::Relay, "relay.holmnotch.ch", 443),
                (Service::Ntfy, "ntfy.sh", 443),
                (Service::Transit, "transit.magic-wormhole.io", 4001),
                (Service::GifSearch, "api.giphy.com", 443),
                (Service::GifPicture, "media.giphy.com", 443),
                (Service::Nearby, "192.168.7.30", 5000),
            ],
        ),
        (
            |s| s.allow_legacy_ntfy = false,
            &[(Service::Ntfy, "ntfy.sh", 443)],
        ),
        (
            |s| s.ai_usage = false,
            &[
                (Service::Copilot, "api.github.com", 443),
                (Service::Cursor, "cursor.com", 443),
                (Service::Anthropic, "api.anthropic.com", 443),
                (Service::Antigravity, "127.0.0.1", 9000),
            ],
        ),
        (
            |s| s.weather = false,
            &[(Service::Weather, "api.open-meteo.com", 443)],
        ),
        (
            |s| s.lyrics = false,
            &[(Service::Lyrics, "lrclib.net", 443)],
        ),
        (
            |s| s.focumon = false,
            &[(Service::FocumonPicture, "a.focumon.com", 443)],
        ),
    ];
    for (off, rows) in cases {
        let mut s = all_on();
        off(&mut s);
        d.set_settings(s);
        for (svc, h, p) in *rows {
            assert_eq!(
                dial(&d, *svc, h, *p).err(),
                Some(DialError::SwitchedOff),
                "{svc:?}"
            );
        }
    }
    #[cfg(not(windows))]
    {
        let mut s = all_on();
        s.media_controls = false;
        d.set_settings(s);
        assert_eq!(
            dial(&d, Service::Cover, "covers.example.org", 443).err(),
            Some(DialError::SwitchedOff)
        );
    }
    assert!(w.log().is_empty(), "{:?}", w.log());
    // rows without a switch still dial with everything off
    d.set_settings(NetSettings::default());
    assert_eq!(
        dial(&d, Service::UpdateCheck, "api.github.com", 443).err(),
        Some(DialError::Connect(io::ErrorKind::ConnectionRefused))
    );
}

// ---------- T4, T6 ----------

#[test]
fn t4_untrusted_card_and_relay_with_port() {
    let w = Arc::new(FakeWire::default());
    let d = make(Build::Release, w.clone(), direct(), vec![]);
    d.set_settings(all_on());
    let inbox = |t: &str| {
        d.dial(Service::Relay, &Target::Inbox(t.into()), None, &go())
            .err()
    };
    assert_eq!(inbox("https://evil.example"), Some(DialError::Untrusted));
    assert_eq!(
        inbox("http://relay.holmnotch.ch"),
        Some(DialError::Untrusted)
    );
    assert_eq!(
        inbox("https://relay.holmnotch.ch:8443"),
        Some(DialError::Untrusted)
    );
    assert!(w.log().is_empty());
    // the relay written with :443 is the relay: it goes on to the lookup (the fake refuses the connect)
    assert_eq!(
        inbox(" https://RELAY.holmnotch.ch:443/ "),
        Some(DialError::Connect(io::ErrorKind::ConnectionRefused))
    );
    assert_eq!(w.log()[0], "lookup relay.holmnotch.ch");
    // an inbox target only for the three inbox rows
    assert_eq!(
        d.dial(
            Service::Lyrics,
            &Target::Inbox("https://relay.holmnotch.ch".into()),
            None,
            &go()
        )
        .err(),
        Some(DialError::NotListed)
    );
}

#[test]
fn t6_fresh_install_never_asks_ntfy() {
    let w = Arc::new(FakeWire::default());
    let d = make(Build::Release, w.clone(), direct(), vec![]);
    d.set_settings(NetSettings {
        allow_legacy_ntfy: false,
        ..all_on()
    });
    for t in ["https://ntfy.sh", "https://ntfy.sh/", "https://NTFY.sh:443"] {
        for s in [Service::Relay, Service::OwnInbox, Service::Ntfy] {
            assert_eq!(
                d.dial(s, &Target::Inbox(t.into()), None, &go()).err(),
                Some(DialError::Untrusted)
            );
        }
    }
    // also when FriendsServer names it: the switch alone decides
    d.set_settings(NetSettings {
        allow_legacy_ntfy: false,
        friends_server: Some("https://ntfy.sh".into()),
        ..all_on()
    });
    assert_eq!(
        d.dial(
            Service::OwnInbox,
            &Target::Inbox("https://ntfy.sh".into()),
            None,
            &go()
        )
        .err(),
        Some(DialError::Untrusted)
    );
    assert_eq!(
        dial(&d, Service::Ntfy, "ntfy.sh", 443).err(),
        Some(DialError::SwitchedOff)
    );
    assert!(w.log().iter().all(|l| !l.contains("ntfy")), "{:?}", w.log());
}

// ---------- T5 ----------

#[test]
fn t5_private_addresses_of_named_and_public_only_hosts() {
    for ip in ["192.168.1.5", "127.0.0.1", "169.254.169.254"] {
        let ip: IpAddr = ip.parse().unwrap();
        let w = Arc::new(FakeWire {
            answers: HashMap::from([
                ("inbox.example.org".into(), vec![ip]),
                ("media.giphy.com".into(), vec![PUBLIC, ip]),
            ]),
            ..Default::default()
        });
        let d = make(Build::Release, w.clone(), direct(), vec![]);
        d.set_settings(NetSettings {
            friends_server: Some("https://inbox.example.org/".into()),
            ..all_on()
        });
        assert_eq!(
            d.dial(
                Service::OwnInbox,
                &Target::Inbox("https://inbox.example.org".into()),
                None,
                &go()
            )
            .err(),
            Some(DialError::PrivateAddress)
        );
        assert_eq!(
            dial(&d, Service::GifPicture, "media.giphy.com", 443).err(),
            Some(DialError::PrivateAddress)
        );
        assert!(
            w.log().iter().all(|l| !l.starts_with("connect")),
            "{:?}",
            w.log()
        );
    }
}

#[test]
fn t5_named_host_forms() {
    let w = Arc::new(FakeWire::default());
    let d = make(Build::Release, w.clone(), direct(), vec![]);
    d.set_settings(all_on());
    if cfg!(not(windows)) {
        for h in [
            "localhost",
            "nas",
            "box.local",
            "x.lan",
            "y.internal",
            "z.home",
            "a.test",
            "b.invalid",
            "10.1.2.3",
        ] {
            assert_eq!(
                dial(&d, Service::Cover, h, 443).err(),
                Some(DialError::PrivateAddress),
                "{h}"
            );
        }
    } else {
        assert_eq!(
            dial(&d, Service::Cover, "covers.example.org", 443).err(),
            Some(DialError::NotListed)
        );
    }
    assert!(w.log().is_empty());
}

// ---------- T7 (in part), T8 ----------

fn update_dialler(
    server: SocketAddr,
    proxy: Arc<dyn Fn(&str) -> ProxyAnswer + Send + Sync>,
) -> (Dialler, Arc<FakeWire>) {
    let w = Arc::new(FakeWire {
        answers: HashMap::from([("api.github.com".into(), vec![PUBLIC])]),
        redirect: Some(server),
        ..Default::default()
    });
    (make(Build::Release, w.clone(), proxy, vec![]), w)
}

#[test]
fn t7_certificate_from_the_test_root_is_accepted() {
    let (d, _) = update_dialler(tls_server(GOOD.0, GOOD.1), direct());
    let c = dial(&d, Service::UpdateCheck, "api.github.com", 443).unwrap();
    assert!(c.is_tls());
    echo(c);
}

#[test]
fn t8_certificate_for_another_name_is_refused() {
    let (d, _) = update_dialler(tls_server(WRONG.0, WRONG.1), direct());
    assert_eq!(
        dial(&d, Service::UpdateCheck, "api.github.com", 443).err(),
        Some(DialError::Certificate)
    );
}

#[test]
fn t8_without_the_test_root_the_certificate_is_refused() {
    let server = tls_server(GOOD.0, GOOD.1);
    let w = Arc::new(FakeWire {
        redirect: Some(server),
        ..Default::default()
    });
    let d = Dialler::new(Parts {
        proxy: direct(),
        interfaces: Arc::new(Vec::new),
        wire: w,
        test_roots: Vec::new(),
        build: Build::Release,
        dev: vec![],
    })
    .unwrap();
    assert_eq!(
        dial(&d, Service::UpdateCheck, "api.github.com", 443).err(),
        Some(DialError::Certificate)
    );
}

// ---------- T9 ----------

/// A loopback HTTP proxy for one `CONNECT`: answers with `reply`; on 200 it tunnels to `upstream`.
fn proxy_server(
    reply: &'static str,
    upstream: Option<SocketAddr>,
) -> (SocketAddr, Arc<Mutex<String>>) {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = l.local_addr().unwrap();
    let seen = Arc::new(Mutex::new(String::new()));
    let seen2 = seen.clone();
    thread::spawn(move || {
        let (mut c, _) = l.accept().unwrap();
        let mut head = Vec::new();
        let mut b = [0u8; 1];
        while !head.ends_with(b"\r\n\r\n") && c.read_exact(&mut b).is_ok() {
            head.push(b[0]);
        }
        *seen2.lock().unwrap() = String::from_utf8_lossy(&head).into_owned();
        c.write_all(reply.as_bytes()).unwrap();
        if let Some(up) = upstream {
            let u = TcpStream::connect(up).unwrap();
            let (mut c2, mut u2) = (c.try_clone().unwrap(), u.try_clone().unwrap());
            thread::spawn(move || {
                let _ = io::copy(&mut c2, &mut u2);
            });
            let (mut u, mut c) = (u, c);
            let _ = io::copy(&mut u, &mut c);
        }
    });
    (addr, seen)
}

fn via(p: SocketAddr, user: Option<&str>) -> Arc<dyn Fn(&str) -> ProxyAnswer + Send + Sync> {
    let proxy = Proxy {
        host: p.ip().to_string(),
        port: p.port(),
        user: user.map(str::to_string),
        password: user.map(|_| "secret".to_string()),
    };
    Arc::new(move |_| ProxyAnswer::Proxies(vec![proxy.clone()]))
}

#[test]
fn t9_proxy_with_basic_sign_in_works() {
    let server = tls_server(GOOD.0, GOOD.1);
    let (p, seen) = proxy_server("HTTP/1.1 200 Connection established\r\n\r\n", Some(server));
    let w = Arc::new(FakeWire {
        real: true,
        ..Default::default()
    });
    let d = make(Build::Release, w.clone(), via(p, Some("tester")), vec![]);
    let c = dial(&d, Service::UpdateCheck, "api.github.com", 443).unwrap();
    echo(c);
    let head = seen.lock().unwrap().clone();
    // tester:secret
    assert_eq!(
        head,
        "CONNECT api.github.com:443 HTTP/1.1\r\nHost: api.github.com:443\r\nProxy-Authorization: Basic dGVzdGVyOnNlY3JldA==\r\n\r\n"
    );
    // the target name is never looked up by Holm: the proxy does it
    assert!(
        w.log().iter().all(|l| !l.contains("github")),
        "{:?}",
        w.log()
    );
}

#[test]
fn t9_proxy_407_is_sign_in_and_403_refused() {
    let (p, _) = proxy_server(
        "HTTP/1.1 407 Proxy Authentication Required\r\nProxy-Authenticate: NTLM\r\n\r\n",
        None,
    );
    let w = Arc::new(FakeWire {
        real: true,
        ..Default::default()
    });
    let d = make(Build::Release, w, via(p, None), vec![]);
    assert_eq!(
        dial(&d, Service::UpdateCheck, "api.github.com", 443).err(),
        Some(DialError::ProxySignIn)
    );

    let (p, _) = proxy_server("HTTP/1.1 403 Forbidden\r\n\r\n", None);
    let w = Arc::new(FakeWire {
        real: true,
        ..Default::default()
    });
    let d = make(Build::Release, w, via(p, None), vec![]);
    assert_eq!(
        dial(&d, Service::UpdateCheck, "api.github.com", 443).err(),
        Some(DialError::ProxyRefused)
    );
}

#[test]
fn t9_named_host_behind_a_proxy_and_empty_list() {
    let w = Arc::new(FakeWire {
        real: true,
        ..Default::default()
    });
    let p: SocketAddr = "127.0.0.1:9".parse().unwrap();
    let d = make(Build::Release, w.clone(), via(p, None), vec![]);
    d.set_settings(all_on());
    assert_eq!(
        dial(&d, Service::FocumonPicture, "focumon.com", 443).err(),
        Some(DialError::ProxyNoCheck)
    );
    let d = make(
        Build::Release,
        w,
        Arc::new(|_| ProxyAnswer::Proxies(vec![])),
        vec![],
    );
    assert_eq!(
        dial(&d, Service::UpdateCheck, "api.github.com", 443).err(),
        Some(DialError::ProxyRefused)
    );
}

#[test]
fn proxy_answer_is_kept_and_dropped_on_network_change() {
    let asked = Arc::new(Mutex::new(0));
    let a2 = asked.clone();
    let w = Arc::new(FakeWire::default());
    let d = make(
        Build::Release,
        w,
        Arc::new(move |url| {
            assert_eq!(url, "https://api.github.com:443/");
            *a2.lock().unwrap() += 1;
            ProxyAnswer::Direct
        }),
        vec![],
    );
    let _ = dial(&d, Service::UpdateCheck, "api.github.com", 443);
    let _ = dial(&d, Service::UpdateCheck, "api.github.com", 443);
    assert_eq!(*asked.lock().unwrap(), 1);
    d.network_changed();
    let _ = dial(&d, Service::UpdateCheck, "api.github.com", 443);
    assert_eq!(*asked.lock().unwrap(), 2);
}

// ---------- T10 ----------

#[test]
fn t10_address_table() {
    let not_public = [
        ("0.0.0.0", "1.0.0.0"),
        ("10.0.0.0", "11.0.0.0"),
        ("10.255.255.255", "9.255.255.255"),
        ("100.64.0.0", "100.63.255.255"),
        ("100.127.255.255", "100.128.0.0"),
        ("127.0.0.1", "128.0.0.0"),
        ("169.254.0.1", "169.255.0.0"),
        ("172.16.0.0", "172.15.255.255"),
        ("172.31.255.255", "172.32.0.0"),
        ("192.0.0.255", "192.0.1.0"),
        ("192.0.2.1", "192.0.3.0"),
        ("192.168.0.0", "192.167.255.255"),
        ("192.168.255.255", "192.169.0.0"),
        ("198.18.0.0", "198.17.255.255"),
        ("198.19.255.255", "198.20.0.0"),
        ("198.51.100.1", "198.51.101.0"),
        ("203.0.113.1", "203.0.114.0"),
        ("224.0.0.0", "223.255.255.255"),
        ("255.255.255.255", "8.8.8.8"),
        ("::ffff:10.0.0.1", "::ffff:8.8.8.8"),
        ("1fff:ffff::1", "2000::1"),
        ("4000::", "3fff:ffff::1"),
        ("2001:db8::1", "2001:db9::1"),
        ("2001::1", "2001:1::1"),
        ("2002::1", "2003::1"),
        ("::1", "2a00:1450::1"),
        ("fe80::1", "2606:4700::1"),
    ];
    for (inside, outside) in not_public {
        assert!(
            !is_public(inside.parse().unwrap()),
            "{inside} must not be public"
        );
        assert!(
            is_public(outside.parse().unwrap()),
            "{outside} must be public"
        );
    }
    let ifs = [(
        IpAddr::V4(Ipv4Addr::new(192, 168, 7, 20)),
        IpAddr::V4(Ipv4Addr::new(255, 255, 255, 0)),
    )];
    for ip in [
        "127.0.0.1",
        "::1",
        "169.254.3.4",
        "fe80::1",
        "febf::1",
        "192.168.7.1",
        "192.168.7.255",
        "::ffff:192.168.7.9",
    ] {
        assert!(is_local(ip.parse().unwrap(), &ifs), "{ip}");
    }
    for ip in ["127.0.0.2", "192.168.8.1", "10.0.0.1", "fec0::1", "8.8.8.8"] {
        assert!(!is_local(ip.parse().unwrap(), &ifs), "{ip}");
    }
}

#[test]
fn t10_local_rows() {
    let w = Arc::new(FakeWire::default());
    let d = make(Build::Release, w.clone(), direct(), vec![]);
    d.set_settings(all_on());
    assert_eq!(
        dial(&d, Service::Nearby, "10.9.9.9", 5000).err(),
        Some(DialError::NotLocal)
    );
    assert_eq!(
        dial(&d, Service::Nearby, "pc.local", 5000).err(),
        Some(DialError::NotLocal)
    );
    assert_eq!(
        dial(&d, Service::Antigravity, "localhost", 5000).err(),
        Some(DialError::NotLocal)
    );
    assert!(w.log().is_empty());
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let w = Arc::new(FakeWire {
        real: true,
        ..Default::default()
    });
    let d = make(Build::Release, w, direct(), vec![]);
    d.set_settings(all_on());
    let c = dial(
        &d,
        Service::Antigravity,
        "127.0.0.1",
        l.local_addr().unwrap().port(),
    )
    .unwrap();
    assert!(!c.is_tls());
}

// ---------- T11 ----------

#[test]
fn t11_dev_build_refuses_live_hosts() {
    let w = Arc::new(FakeWire::default());
    let d = make(Build::Dev, w.clone(), direct(), vec![]);
    d.set_settings(NetSettings {
        relay: Some("transit.magic-wormhole.io:4001".into()),
        ..all_on()
    });
    for (s, h, p) in [
        (Service::Relay, "relay.holmnotch.ch", 443),
        (Service::Ntfy, "ntfy.sh", 443),
        (Service::Account, "identitytoolkit.googleapis.com", 443),
        (Service::Account, "securetoken.googleapis.com", 443),
        (Service::Account, "firestore.googleapis.com", 443),
        (Service::Transit, "transit.magic-wormhole.io", 4001),
        (Service::OwnTransit, "transit.magic-wormhole.io", 4001),
    ] {
        assert_eq!(
            dial(&d, s, h, p).err(),
            Some(DialError::LiveInDevBuild),
            "{s:?}"
        );
    }
    assert_eq!(
        d.dial(
            Service::Relay,
            &Target::Inbox("https://relay.holmnotch.ch".into()),
            None,
            &go()
        )
        .err(),
        Some(DialError::LiveInDevBuild)
    );
    assert!(w.log().is_empty(), "{:?}", w.log());
}

#[test]
fn t11_dev_address_on_loopback() {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    let dev = format!("http://127.0.0.1:{port}");
    let w = Arc::new(FakeWire {
        real: true,
        ..Default::default()
    });
    let d = make(
        Build::Dev,
        w.clone(),
        direct(),
        vec![(Service::Relay, dev.clone())],
    );
    d.set_settings(all_on());
    assert!(
        !dial(&d, Service::Relay, "relay.holmnotch.ch", 443)
            .unwrap()
            .is_tls()
    );
    assert!(dial(&d, Service::Relay, "127.0.0.1", port).is_ok());
    // a card of the local test relay
    assert!(
        d.dial(Service::Relay, &Target::Inbox(dev.clone()), None, &go())
            .is_ok()
    );
    // a switched-off row still refuses it
    d.set_settings(NetSettings {
        air_drop: false,
        ..all_on()
    });
    assert_eq!(
        dial(&d, Service::Relay, "relay.holmnotch.ch", 443).err(),
        Some(DialError::SwitchedOff)
    );
    // a release build has no dev path
    let r = make(Build::Release, w, direct(), vec![(Service::Relay, dev)]);
    r.set_settings(all_on());
    assert_eq!(
        dial(&r, Service::Relay, "127.0.0.1", port).err(),
        Some(DialError::NotListed)
    );
}

// ---------- T12 ----------

#[test]
fn t12_linux_environment_proxy_rules() {
    let env = |vars: &'static [(&'static str, &'static str)]| {
        move |n: &str| vars.iter().find(|v| v.0 == n).map(|v| v.1.to_string())
    };
    let p = |host: &str, port: u16, user: Option<&str>, pw: Option<&str>| {
        ProxyAnswer::Proxies(vec![Proxy {
            host: host.into(),
            port,
            user: user.map(Into::into),
            password: pw.map(Into::into),
        }])
    };
    assert_eq!(env_proxy(env(&[]), "api.github.com", 443), None);
    assert_eq!(
        env_proxy(
            env(&[("https_proxy", "proxy.corp:3128")]),
            "api.github.com",
            443
        ),
        Some(p("proxy.corp", 3128, None, None))
    );
    assert_eq!(
        env_proxy(
            env(&[("HTTPS_PROXY", "http://u%40x:p%3Aw@proxy.corp/ignored")]),
            "api.github.com",
            443
        ),
        Some(p("proxy.corp", 80, Some("u@x"), Some("p:w")))
    );
    // empty or unreadable values do not decide
    assert_eq!(
        env_proxy(
            env(&[
                ("https_proxy", ""),
                ("HTTPS_PROXY", "http://:8080"),
                ("all_proxy", "a.b:0"),
                ("ALL_PROXY", "c.d:8080")
            ]),
            "x.y",
            443
        ),
        Some(p("c.d", 8080, None, None))
    );
    assert_eq!(
        env_proxy(env(&[("https_proxy", "p:70000")]), "x.y", 443),
        None
    );
    // SOCKS only: ProxyRefused
    assert_eq!(
        env_proxy(env(&[("all_proxy", "socks5://p:1080")]), "x.y", 443),
        Some(ProxyAnswer::Proxies(vec![]))
    );
    let w = Arc::new(FakeWire::default());
    let socks = env_proxy(
        env(&[("all_proxy", "socks5://p:1080")]),
        "api.github.com",
        443,
    )
    .unwrap();
    let d = make(Build::Release, w, Arc::new(move |_| socks.clone()), vec![]);
    assert_eq!(
        dial(&d, Service::UpdateCheck, "api.github.com", 443).err(),
        Some(DialError::ProxyRefused)
    );
    // no_proxy
    for (list, host, port, excluded) in [
        ("*", "api.github.com", 443, true),
        ("github.com", "api.github.com", 443, true),
        (".github.com", "github.com", 443, true),
        ("github.com", "notgithub.com", 443, false),
        ("github.com:8443", "github.com", 443, false),
        ("github.com:443", "github.com", 443, true),
        ("10.0.0.0/8", "10.1.2.3", 443, false),
        (" a.b , GitHub.com ", "API.github.com", 443, true),
        ("*.corp.example", "x.corp.example", 443, true),
    ] {
        assert_eq!(
            no_proxy_matches(list, host, port),
            excluded,
            "{list} {host}"
        );
    }
    assert_eq!(
        env_proxy(
            env(&[("https_proxy", "p:3128"), ("no_proxy", "github.com")]),
            "api.github.com",
            443
        ),
        Some(ProxyAnswer::Direct)
    );
}

// ---------- T13 ----------

#[test]
fn t13_cancel_and_limits_end_a_hanging_dial() {
    for (hang_lookup, hang_connect) in [(true, false), (false, true)] {
        let w = Arc::new(FakeWire {
            hang_lookup,
            hang_connect,
            ..Default::default()
        });
        let d = make(Build::Release, w, direct(), vec![]);
        // cancel from another thread
        let cancel = go();
        let c2 = cancel.clone();
        thread::spawn(move || {
            thread::sleep(Duration::from_millis(300));
            c2.store(true, Ordering::SeqCst);
        });
        let t = Instant::now();
        assert_eq!(
            d.dial(
                Service::UpdateCheck,
                &Target::host("api.github.com", 443),
                None,
                &cancel
            )
            .err(),
            Some(DialError::Cancelled)
        );
        assert!(t.elapsed() < Duration::from_secs(2));
        // the caller's deadline
        let t = Instant::now();
        let deadline = Some(t + Duration::from_millis(300));
        assert_eq!(
            d.dial(
                Service::UpdateCheck,
                &Target::host("api.github.com", 443),
                deadline,
                &go()
            )
            .err(),
            Some(DialError::Timeout)
        );
        assert!(t.elapsed() < Duration::from_secs(2));
    }
    // a hanging proxy question goes Direct after 5 s
    let w = Arc::new(FakeWire::default());
    let d = make(Build::Release, w, Arc::new(|_| hang()), vec![]);
    let t = Instant::now();
    assert_eq!(
        dial(&d, Service::UpdateCheck, "api.github.com", 443).err(),
        Some(DialError::Connect(io::ErrorKind::ConnectionRefused))
    );
    assert!(t.elapsed() >= Duration::from_secs(5) && t.elapsed() < Duration::from_secs(8));
}

#[test]
fn t13_transit_to_a_private_address() {
    let w = Arc::new(FakeWire {
        answers: HashMap::from([(
            "transit.magic-wormhole.io".into(),
            vec![PUBLIC, "10.0.0.1".parse().unwrap()],
        )]),
        ..Default::default()
    });
    let d = make(Build::Release, w.clone(), direct(), vec![]);
    d.set_settings(all_on());
    assert_eq!(
        dial(&d, Service::Transit, "transit.magic-wormhole.io", 4001).err(),
        Some(DialError::PrivateAddress)
    );
    d.set_settings(NetSettings {
        relay: Some("box.home:4001".into()),
        ..all_on()
    });
    // OwnTransit: the name form is not checked, only the addresses (box.home -> PUBLIC by the fake)
    assert_eq!(
        dial(&d, Service::OwnTransit, "box.home", 4001).err(),
        Some(DialError::Connect(io::ErrorKind::ConnectionRefused))
    );
    d.set_settings(NetSettings {
        relay: Some("127.0.0.1:4001".into()),
        ..all_on()
    });
    assert_eq!(
        dial(&d, Service::OwnTransit, "127.0.0.1", 4001).err(),
        Some(DialError::PrivateAddress)
    );
    assert!(
        w.log()
            .iter()
            .all(|l| !l.starts_with("connect 10.") && !l.starts_with("connect 127."))
    );
}

// ---------- formats-identity.md 6.4 and formats-channel.md 5.1 step 1 ----------

#[test]
fn server_check_rules() {
    for ok in [
        "https://relay.holmnotch.ch",
        "HTTPS://inbox.example.org:443/",
        "https://inbox.example.org.",
        "https://8.8.8.8",
        "https://[2606:4700::1]",
        "https://[::ffff:8.8.8.8]:443",
        "https://xn--bcher-kva.example",
    ] {
        assert!(check_server(ok, None), "{ok}");
    }
    for bad in [
        "http://inbox.example.org",
        "https://a",
        "https://inbox.example.org:8443",
        "https://inbox.example.org:0443",
        "https://inbox.example.org:",
        "https://inbox.example.org/x",
        "https://inbox.example.org/.",
        "https://u@inbox.example.org",
        "https://inbox.example.org?x",
        "https://localhost",
        "https://nas.local",
        "https://10.0.0.1",
        "https://8.8.8.8.",
        "https://010.8.8.8",
        "https://1.2.3",
        "https://a.0x10",
        "https://[fe80::1]",
        "https://[2606:4700::1",
        "https://-a.example.org",
        "https://holynotch.example.org",
        "https://x.elifox.ch",
        "https://62-83-85-236.sslip.io",
        "https://bücher.example",
    ] {
        assert!(!check_server(bad, None), "{bad}");
    }
    // dev relay exception
    assert!(check_server(
        "http://127.0.0.1:8080",
        Some("http://127.0.0.1:8080")
    ));
    assert!(check_server(
        "http://[::1]:8080/",
        Some("http://[::1]:8080")
    ));
    assert!(!check_server(
        "http://127.0.0.1:8081",
        Some("http://127.0.0.1:8080")
    ));
    assert!(!check_server("http://127.0.0.1:8080", None));
}

#[test]
fn relay_setting_reading() {
    let r = |v: &str| read_relay_setting(Some(v));
    for none in [
        "",
        "  ",
        "relay.example.org",
        "relay.example.org:",
        "relay.example.org:0",
        "relay.example.org:65536",
        ":4001",
        "relay.example.org:x",
    ] {
        assert_eq!(r(none), None, "{none:?}");
    }
    assert_eq!(read_relay_setting(None), None);
    let hp = |h: &str, p| Some((h.to_string(), p));
    assert_eq!(r("relay.example.org:4001"), hp("relay.example.org", 4001));
    assert_eq!(
        r("relay.example.org: +4001 "),
        hp("relay.example.org", 4001)
    );
    assert_eq!(r("[2001:db8::1]:4001"), hp("2001:db8::1", 4001));
    assert_eq!(r("2001:db8::1:4001"), hp("2001:db8::1", 4001));
    assert_eq!(
        r("relay.example.org:0004001"),
        hp("relay.example.org", 4001)
    );
    assert_eq!(r("[1.2.3.4]:4001"), hp("[1.2.3.4]", 4001));
    assert_eq!(
        r("[relay.example.org]:4001"),
        hp("[relay.example.org]", 4001)
    );
    assert_eq!(r("[fe80::1%]:4001"), hp("[fe80::1%]", 4001));
    assert_eq!(r("10.0.0.5:4001"), hp("10.0.0.5", 4001));
}

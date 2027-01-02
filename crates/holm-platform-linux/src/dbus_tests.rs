//! Kind-X tests of the D-Bus parts: a private `dbus-daemon` per test with scripted services (platform-linux.md *Tests*).
//! Without `dbus-daemon` they are skipped, except in CI (`CI` set), where that is a failure.

use std::collections::HashMap;
use std::io::{BufRead, BufReader};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use holm_base::msg::OpId;
use holm_platform::*;
use zbus::{Connection, ObjectPath, OwnedObjectPath, OwnedVariant, Variant, block_on, interface};

use crate::dbus::{self as bus, Addresses};
use crate::pure::sys;
use crate::system::LinuxPlatform;

struct Daemon {
    child: Child,
    addr: String,
    dir: PathBuf,
}

impl Drop for Daemon {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn daemon_at(dir: PathBuf, extra_policy: &str) -> Option<Daemon> {
    let sock = dir.join("bus");
    let _ = std::fs::remove_file(&sock);
    let conf = dir.join("bus.conf");
    std::fs::write(
        &conf,
        format!(
            r#"<!DOCTYPE busconfig PUBLIC "-//freedesktop//DTD D-Bus Bus Configuration 1.0//EN"
 "http://www.freedesktop.org/standards/dbus/1.0/busconfig.dtd">
<busconfig><type>session</type><listen>unix:path={}</listen><auth>EXTERNAL</auth>
<policy context="default"><allow send_destination="*" eavesdrop="true"/><allow eavesdrop="true"/><allow own="*"/>{extra_policy}</policy>
</busconfig>"#,
            sock.display()
        ),
    )
    .unwrap();
    let child = Command::new("dbus-daemon")
        .arg(format!("--config-file={}", conf.display()))
        .args(["--nofork", "--print-address=1"])
        .stdout(Stdio::piped())
        .stdin(Stdio::null())
        .spawn();
    let Ok(mut child) = child else {
        assert!(
            std::env::var_os("CI").is_none(),
            "dbus-daemon is needed in CI"
        );
        return None;
    };
    let mut line = String::new();
    BufReader::new(child.stdout.take().unwrap())
        .read_line(&mut line)
        .unwrap();
    assert!(line.starts_with("unix:"), "{line}");
    // Without the guid, so a bus started again at the same path is the same address (LNX-002).
    let addr = format!("unix:path={}", sock.display());
    Some(Daemon { child, addr, dir })
}

fn daemon(name: &str) -> Option<Daemon> {
    daemon_at(sys::temp(name), "")
}

type Got = Arc<Mutex<Vec<PlatformEvent>>>;

fn platform(d: &Daemon) -> (LinuxPlatform, Got) {
    let got: Got = Arc::new(Mutex::new(Vec::new()));
    let g = got.clone();
    let send: EventSender = Arc::new(move |e| g.lock().unwrap().push(e));
    let a = Addresses {
        session: Some(d.addr.clone()),
        system: Some(d.addr.clone()),
    };
    (
        LinuxPlatform::with_autostart(send, d.dir.join("holm.desktop"), None).with_buses(a),
        got,
    )
}

/// Waits up to 10 s for an event the test wants, and gives it.
fn wait(got: &Got, what: &str, f: impl Fn(&PlatformEvent) -> bool) -> PlatformEvent {
    let until = Instant::now() + Duration::from_secs(10);
    loop {
        if let Some(e) = got.lock().unwrap().iter().rev().find(|e| f(e)) {
            return e.clone();
        }
        assert!(
            Instant::now() < until,
            "no {what}; got {:?}",
            got.lock().unwrap()
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn service(d: &Daemon, name: &str) -> zbus::connection::Builder<'static> {
    zbus::connection::Builder::address(d.addr.as_str()).name(name.to_string())
}

fn ov(v: Variant<'_>) -> OwnedVariant {
    OwnedVariant::try_from(v).unwrap()
}

fn emit(c: &Connection, path: &str, iface: &str, changed: HashMap<&str, OwnedVariant>) {
    block_on(c.emit_signal(
        None::<&str>,
        path,
        "org.freedesktop.DBus.Properties",
        "PropertiesChanged",
        &(iface, changed, Vec::<String>::new()),
    ))
    .unwrap();
}

// ---------------------------------------------------------------------------------------------------------------------
// LNX-016, LNX-017, LNX-002: fake MPRIS players

struct Root;
#[interface(name = "org.mpris.MediaPlayer2")]
impl Root {
    fn raise(&self) {}
    #[zbus(property)]
    fn identity(&self) -> String {
        "Fake Player".into()
    }
    #[zbus(property)]
    fn can_raise(&self) -> bool {
        true
    }
}

#[derive(Clone, Default)]
struct PlayerState {
    title: String,
    art: String,
    calls: Vec<String>,
    shuffle: bool,
}

struct Player(Arc<Mutex<PlayerState>>);
#[interface(name = "org.mpris.MediaPlayer2.Player")]
impl Player {
    fn play(&self) {
        self.0.lock().unwrap().calls.push("Play".into());
    }
    fn next(&self) {
        self.0.lock().unwrap().calls.push("Next".into());
    }
    fn set_position(&self, track: ObjectPath<'_>, at: i64) {
        self.0
            .lock()
            .unwrap()
            .calls
            .push(format!("SetPosition {} {at}", track.as_str()));
    }
    #[zbus(property)]
    fn playback_status(&self) -> String {
        "Playing".into()
    }
    #[zbus(property)]
    fn metadata(&self) -> HashMap<String, OwnedVariant> {
        let s = self.0.lock().unwrap();
        HashMap::from([
            ("xesam:title".into(), ov(Variant::from(s.title.as_str()))),
            ("xesam:artist".into(), ov(Variant::from(vec!["A", "", "B"]))),
            ("mpris:length".into(), ov(Variant::I64(180_000_000))),
            (
                "mpris:trackid".into(),
                ov(Variant::ObjectPath(
                    ObjectPath::try_from("/track/1").unwrap(),
                )),
            ),
            ("mpris:artUrl".into(), ov(Variant::from(s.art.as_str()))),
        ])
    }
    #[zbus(property)]
    fn position(&self) -> i64 {
        5_000_000
    }
    #[zbus(property)]
    fn rate(&self) -> f64 {
        0.0
    }
    #[zbus(property)]
    fn can_play(&self) -> bool {
        true
    }
    #[zbus(property)]
    fn can_go_next(&self) -> bool {
        true
    }
    #[zbus(property)]
    fn can_seek(&self) -> bool {
        true
    }
    #[zbus(property)]
    fn shuffle(&self) -> bool {
        self.0.lock().unwrap().shuffle
    }
    #[zbus(property)]
    fn set_shuffle(&mut self, on: bool) {
        self.0.lock().unwrap().shuffle = on;
    }
}

fn player(d: &Daemon, name: &str, state: Arc<Mutex<PlayerState>>) -> Connection {
    block_on(
        service(d, name)
            .serve_at("/org/mpris/MediaPlayer2", Root)
            .serve_at("/org/mpris/MediaPlayer2", Player(state))
            .build(),
    )
    .unwrap()
}

fn players(e: &PlatformEvent) -> Option<&Vec<PlayerSnapshot>> {
    match e {
        PlatformEvent::Players(p) => Some(p),
        _ => None,
    }
}

#[test]
fn lnx_016_fake_player_track_commands_and_quit() {
    let Some(d) = daemon("mpris") else { return };
    let state = Arc::new(Mutex::new(PlayerState {
        title: "One".into(),
        ..Default::default()
    }));
    let conn = player(&d, "org.mpris.MediaPlayer2.fake.instance_1", state.clone());
    let (p, got) = platform(&d);
    assert_eq!(p.want(Topic::Media, true), Ok(None));
    let first = wait(&got, "players", |e| {
        players(e).is_some_and(|p| p.len() == 1)
    });
    let s = &players(&first).unwrap()[0];
    assert_eq!(s.app_name, "Fake Player");
    assert_eq!(s.title, "One");
    assert_eq!(s.artist, "A, B");
    assert_eq!(s.length, Some(180_000));
    assert_eq!(s.position, 5_000);
    assert_eq!(s.speed, 1.0, "rate 0 counts as 1");
    assert_eq!(s.status, PlayStatus::Playing);
    assert!(s.play_pause && s.next && !s.previous && s.can_seek && s.can_raise);
    assert_eq!(s.shuffle, Some(false));
    assert_eq!(s.repeat, None, "repeat only if reported");

    state.lock().unwrap().title = "Two".into();
    emit(
        &conn,
        "/org/mpris/MediaPlayer2",
        "org.mpris.MediaPlayer2.Player",
        HashMap::from([("Metadata", ov(Variant::Bool(true)))]),
    );
    wait(&got, "new track", |e| {
        players(e).is_some_and(|p| p.first().is_some_and(|s| s.title == "Two"))
    });

    let id = "org.mpris.MediaPlayer2.fake.instance_1".to_string();
    p.media_command(OpId(1), id.clone(), MediaCommand::Play)
        .unwrap();
    p.media_command(OpId(2), id.clone(), MediaCommand::Seek(7_000))
        .unwrap();
    p.media_command(OpId(3), id.clone(), MediaCommand::Shuffle(true))
        .unwrap();
    p.media_command(OpId(4), "org.other".into(), MediaCommand::Play)
        .unwrap();
    p.raise_player(OpId(5), id.clone()).unwrap();
    wait(&got, "play done", |e| {
        *e == PlatformEvent::MediaCommandDone(OpId(1), true)
    });
    wait(&got, "seek done", |e| {
        *e == PlatformEvent::MediaCommandDone(OpId(2), true)
    });
    wait(&got, "shuffle done", |e| {
        *e == PlatformEvent::MediaCommandDone(OpId(3), true)
    });
    wait(&got, "not a player", |e| {
        *e == PlatformEvent::MediaCommandDone(OpId(4), false)
    });
    wait(&got, "raised", |e| {
        *e == PlatformEvent::PlayerRaised(OpId(5), true)
    });
    let st = state.lock().unwrap().clone();
    assert!(st.calls.contains(&"Play".to_string()));
    assert!(
        st.calls
            .contains(&"SetPosition /track/1 7000000".to_string())
    );
    assert!(st.shuffle);

    // Quit: the vanished name removes the player at once.
    drop(conn);
    wait(&got, "player gone", |e| {
        players(e).is_some_and(|p| p.is_empty())
    });
    p.want(Topic::Media, false).unwrap();
}

#[test]
fn lnx_017_cover_from_file_and_refusals() {
    let Some(d) = daemon("cover") else { return };
    let file = d.dir.join("a b.png");
    std::fs::write(&file, b"\x89PNG cover").unwrap();
    let state = Arc::new(Mutex::new(PlayerState {
        art: "file:///".to_string() + &file.display().to_string()[1..].replace(' ', "%20"),
        ..Default::default()
    }));
    let _conn = player(&d, "org.mpris.MediaPlayer2.cover", state.clone());
    let (p, got) = platform(&d);
    p.read_cover(OpId(1), "org.mpris.MediaPlayer2.cover".into())
        .unwrap();
    wait(&got, "cover", |e| {
        *e == PlatformEvent::Cover(OpId(1), Some(b"\x89PNG cover".to_vec()))
    });

    // A pipe cannot hold the job, a 12 MiB file is refused, an https address is the core's.
    let fifo = d.dir.join("pipe");
    let c = std::ffi::CString::new(fifo.display().to_string()).unwrap();
    assert_eq!(unsafe { libc::mkfifo(c.as_ptr(), 0o600) }, 0);
    assert_eq!(
        crate::devices::read_cover_file_within(&fifo, Duration::from_secs(2)),
        None
    );
    let big = d.dir.join("big");
    std::fs::write(&big, vec![0u8; 12 * 1024 * 1024]).unwrap();
    assert_eq!(crate::devices::read_cover_file(&big), None);
    let link = d.dir.join("link");
    std::os::unix::fs::symlink(&file, &link).unwrap();
    assert_eq!(crate::devices::read_cover_file(&link), None, "O_NOFOLLOW");
    state.lock().unwrap().art = "https://example.invalid/c.png".into();
    p.read_cover(OpId(2), "org.mpris.MediaPlayer2.cover".into())
        .unwrap();
    wait(&got, "no cover", |e| {
        *e == PlatformEvent::Cover(OpId(2), None)
    });
}

#[test]
fn lnx_002_session_bus_restart_new_track_arrives() {
    let Some(d) = daemon("restart") else { return };
    let dir = d.dir.clone();
    let (p, got) = platform(&d);
    p.want(Topic::Media, true).unwrap();
    wait(&got, "empty list", |e| {
        players(e).is_some_and(|p| p.is_empty())
    });
    drop(d); // the bus goes away
    let d = daemon_at(dir, "").unwrap();
    let _conn = player(
        &d,
        "org.mpris.MediaPlayer2.back",
        Arc::new(Mutex::new(PlayerState {
            title: "Back".into(),
            ..Default::default()
        })),
    );
    wait(&got, "player after restart", |e| {
        players(e).is_some_and(|p| p.iter().any(|s| s.title == "Back"))
    });
}

// ---------------------------------------------------------------------------------------------------------------------
// D.2: fake logind

struct Manager;
#[interface(name = "org.freedesktop.login1.Manager")]
impl Manager {
    fn get_session(&self, _id: &str) -> OwnedObjectPath {
        OwnedObjectPath::try_from("/org/freedesktop/login1/session/_31").unwrap()
    }
    #[zbus(name = "GetSessionByPID")]
    fn get_session_by_pid(&self, _pid: u32) -> OwnedObjectPath {
        OwnedObjectPath::try_from("/org/freedesktop/login1/session/_31").unwrap()
    }
}
struct Session;
#[interface(name = "org.freedesktop.login1.Session")]
impl Session {
    #[zbus(property)]
    fn locked_hint(&self) -> bool {
        false
    }
}

#[test]
fn sleep_lock_and_shutdown_from_logind() {
    let Some(d) = daemon("logind") else { return };
    let c = block_on(
        service(&d, "org.freedesktop.login1")
            .serve_at("/org/freedesktop/login1", Manager)
            .serve_at("/org/freedesktop/login1/session/_31", Session)
            .build(),
    )
    .unwrap();
    let (p, got) = platform(&d);
    p.start_system_events();
    std::thread::sleep(Duration::from_millis(500));
    let sig = |m: &str, v: bool| {
        block_on(c.emit_signal(
            None::<&str>,
            "/org/freedesktop/login1",
            "org.freedesktop.login1.Manager",
            m,
            &(v,),
        ))
        .unwrap()
    };
    sig("PrepareForSleep", true);
    wait(&got, "suspending", |e| *e == PlatformEvent::Suspending);
    sig("PrepareForSleep", false);
    wait(&got, "resumed", |e| {
        *e == PlatformEvent::Resumed { slept: true }
    });
    let s = "/org/freedesktop/login1/session/_31";
    emit(
        &c,
        s,
        "org.freedesktop.login1.Session",
        HashMap::from([("LockedHint", ov(Variant::Bool(true)))]),
    );
    emit(
        &c,
        s,
        "org.freedesktop.login1.Session",
        HashMap::from([("LockedHint", ov(Variant::Bool(false)))]),
    );
    wait(&got, "unlocked", |e| {
        *e == PlatformEvent::Resumed { slept: false }
    });
    sig("PrepareForShutdown", true);
    wait(&got, "session ending", |e| {
        *e == PlatformEvent::SessionEnding
    });
}

// ---------------------------------------------------------------------------------------------------------------------
// LNX-019: fake BlueZ

struct Adapter;
#[interface(name = "org.bluez.Adapter1")]
impl Adapter {
    #[zbus(property)]
    fn powered(&self) -> bool {
        false
    }
    #[zbus(property)]
    fn set_powered(&mut self, _on: bool) -> zbus::fdo::Result<()> {
        Err(zbus::fdo::Error::AccessDenied("rfkill".into()))
    }
}
struct Device(Arc<AtomicBool>);
#[interface(name = "org.bluez.Device1")]
impl Device {
    fn connect(&self) {
        self.0.store(true, Ordering::SeqCst);
    }
    #[zbus(property)]
    fn alias(&self) -> String {
        "Headphones".into()
    }
    #[zbus(property)]
    fn icon(&self) -> String {
        "audio-headphones".into()
    }
    #[zbus(property)]
    fn paired(&self) -> bool {
        true
    }
    #[zbus(property)]
    fn connected(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }
}
struct Battery(Arc<Mutex<u8>>);
#[interface(name = "org.bluez.Battery1")]
impl Battery {
    #[zbus(property)]
    fn percentage(&self) -> u8 {
        *self.0.lock().unwrap()
    }
}

#[test]
fn lnx_019_level_change_and_refused_radio() {
    let Some(d) = daemon("bluez") else { return };
    let level = Arc::new(Mutex::new(70u8));
    let connected = Arc::new(AtomicBool::new(false));
    let dev = "/org/bluez/hci0/dev_AA_BB";
    let c = block_on(
        service(&d, "org.bluez")
            .serve_at("/", zbus::fdo::ObjectManager)
            .serve_at("/org/bluez/hci0", Adapter)
            .serve_at(dev, Device(connected.clone()))
            .serve_at(dev, Battery(level.clone()))
            .build(),
    )
    .unwrap();
    let (p, got) = platform(&d);
    p.want(Topic::Bluetooth, true).unwrap();
    wait(&got, "radio", |e| *e == PlatformEvent::Radio(Some(false)));
    p.read_bluetooth(OpId(1)).unwrap();
    let want = |b: u8, conn: bool| BtDevice {
        id: dev.into(),
        name: "Headphones".into(),
        kind: "headphones".into(),
        paired: true,
        connected: Some(conn),
        can_connect: true,
        battery: Some(b),
    };
    wait(&got, "list", |e| {
        *e == PlatformEvent::BluetoothList(OpId(1), Some(vec![want(70, false)]))
    });

    let n = got
        .lock()
        .unwrap()
        .iter()
        .filter(|e| **e == PlatformEvent::BluetoothChanged)
        .count();
    *level.lock().unwrap() = 60;
    emit(
        &c,
        dev,
        "org.bluez.Battery1",
        HashMap::from([("Percentage", ov(Variant::U8(60)))]),
    );
    let until = Instant::now() + Duration::from_secs(10);
    while got
        .lock()
        .unwrap()
        .iter()
        .filter(|e| **e == PlatformEvent::BluetoothChanged)
        .count()
        <= n
    {
        assert!(Instant::now() < until, "no BluetoothChanged");
        std::thread::sleep(Duration::from_millis(20));
    }
    p.read_bluetooth(OpId(2)).unwrap();
    wait(&got, "new level", |e| {
        *e == PlatformEvent::BluetoothList(OpId(2), Some(vec![want(60, false)]))
    });

    p.set_radio(OpId(3), true).unwrap();
    wait(&got, "refused radio", |e| {
        *e == PlatformEvent::RadioDone(OpId(3), false)
    });
    p.connect_device(OpId(4), dev.into(), true).unwrap();
    wait(&got, "connected", |e| {
        *e == PlatformEvent::ConnectDone(OpId(4), true)
    });
    p.connect_device(OpId(5), "/etc/passwd".into(), true)
        .unwrap();
    wait(&got, "bad id", |e| {
        *e == PlatformEvent::ConnectDone(OpId(5), false)
    });
    assert!(connected.load(Ordering::SeqCst));
    drop(c);
    p.read_bluetooth(OpId(6)).unwrap();
    wait(&got, "no BlueZ answers none", |e| {
        *e == PlatformEvent::BluetoothList(OpId(6), None)
    });
}

// ---------------------------------------------------------------------------------------------------------------------
// LNX-021: fake NetworkManager

struct Nm(Arc<Mutex<u32>>);
#[interface(name = "org.freedesktop.NetworkManager")]
impl Nm {
    #[zbus(property)]
    fn connectivity(&self) -> u32 {
        *self.0.lock().unwrap()
    }
}

#[test]
fn lnx_021_online_follows_network_manager_and_fallback() {
    let Some(d) = daemon("nm") else { return };
    let (p, got) = platform(&d);
    // Without NetworkManager: online while any interface but loopback is up.
    p.want(Topic::Connectivity, true).unwrap();
    let want = if crate::devices::adapters().is_empty() {
        OnlineState::Offline
    } else {
        OnlineState::Online
    };
    wait(&got, "fallback", |e| *e == PlatformEvent::Online(want));
    wait(&got, "adapters", |e| {
        matches!(e, PlatformEvent::Adapters(_))
    });
    // A netlink change (D.4): the adapters go out again and the rule is read again.
    got.lock().unwrap().clear();
    p.net_changes
        .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    wait(&got, "adapters after a change", |e| {
        matches!(e, PlatformEvent::Adapters(_))
    });
    p.want(Topic::Connectivity, false).unwrap();

    let c = block_on(
        service(&d, "org.freedesktop.NetworkManager")
            .serve_at(
                "/org/freedesktop/NetworkManager",
                Nm(Arc::new(Mutex::new(4))),
            )
            .build(),
    )
    .unwrap();
    std::thread::sleep(Duration::from_millis(200));
    got.lock().unwrap().clear();
    p.want(Topic::Connectivity, true).unwrap();
    wait(&got, "online", |e| {
        *e == PlatformEvent::Online(OnlineState::Online)
    });
    let nm = "org.freedesktop.NetworkManager";
    emit(
        &c,
        "/org/freedesktop/NetworkManager",
        nm,
        HashMap::from([("Connectivity", ov(Variant::U32(1)))]),
    );
    wait(&got, "offline", |e| {
        *e == PlatformEvent::Online(OnlineState::Offline)
    });
    emit(
        &c,
        "/org/freedesktop/NetworkManager",
        nm,
        HashMap::from([("Connectivity", ov(Variant::U32(1)))]),
    );
    emit(
        &c,
        "/org/freedesktop/NetworkManager",
        nm,
        HashMap::from([("Connectivity", ov(Variant::U32(0)))]),
    );
    std::thread::sleep(Duration::from_millis(300));
    let offline = got
        .lock()
        .unwrap()
        .iter()
        .filter(|e| **e == PlatformEvent::Online(OnlineState::Offline))
        .count();
    assert_eq!(
        offline, 1,
        "sent again only when it differs; 0 is offline too, never Unknown"
    );
}

// ---------------------------------------------------------------------------------------------------------------------
// LNX-034: fake GeoClue

#[derive(Clone, Copy)]
enum Geo {
    At(f64, f64),
    Silent,
    Refuse,
}

struct GeoManager;
#[interface(name = "org.freedesktop.GeoClue2.Manager")]
impl GeoManager {
    fn get_client(&self) -> OwnedObjectPath {
        OwnedObjectPath::try_from("/org/freedesktop/GeoClue2/Client/1").unwrap()
    }
}
struct GeoClient(Geo, Arc<Mutex<Vec<String>>>);
#[interface(name = "org.freedesktop.GeoClue2.Client")]
impl GeoClient {
    async fn start(&self, #[zbus(connection)] c: &Connection) -> zbus::fdo::Result<()> {
        self.1.lock().unwrap().push("Start".into());
        match self.0 {
            Geo::Refuse => return Err(zbus::fdo::Error::AccessDenied("no".into())),
            Geo::Silent => {}
            Geo::At(..) => {
                let p = |s: &'static str| OwnedObjectPath::try_from(s).unwrap();
                c.emit_signal(
                    None::<&str>,
                    "/org/freedesktop/GeoClue2/Client/1",
                    "org.freedesktop.GeoClue2.Client",
                    "LocationUpdated",
                    &(p("/"), p("/org/freedesktop/GeoClue2/Location/1")),
                )
                .await?;
            }
        }
        Ok(())
    }
    fn stop(&self) {
        self.1.lock().unwrap().push("Stop".into());
    }
    #[zbus(property)]
    fn desktop_id(&self) -> String {
        String::new()
    }
    #[zbus(property)]
    fn set_desktop_id(&mut self, id: String) {
        self.1.lock().unwrap().push(format!("DesktopId {id}"));
    }
    #[zbus(property)]
    fn requested_accuracy_level(&self) -> u32 {
        0
    }
    #[zbus(property)]
    fn set_requested_accuracy_level(&mut self, l: u32) {
        self.1.lock().unwrap().push(format!("Accuracy {l}"));
    }
}
struct GeoLocation(f64, f64);
#[interface(name = "org.freedesktop.GeoClue2.Location")]
impl GeoLocation {
    #[zbus(property)]
    fn latitude(&self) -> f64 {
        self.0
    }
    #[zbus(property)]
    fn longitude(&self) -> f64 {
        self.1
    }
}

fn geoclue(d: &Daemon, g: Geo) -> (Connection, Arc<Mutex<Vec<String>>>) {
    let log = Arc::new(Mutex::new(Vec::new()));
    let (lat, lon) = if let Geo::At(a, b) = g {
        (a, b)
    } else {
        (0.0, 0.0)
    };
    let c = block_on(
        service(d, "org.freedesktop.GeoClue2")
            .serve_at("/org/freedesktop/GeoClue2/Manager", GeoManager)
            .serve_at(
                "/org/freedesktop/GeoClue2/Client/1",
                GeoClient(g, log.clone()),
            )
            .serve_at(
                "/org/freedesktop/GeoClue2/Location/1",
                GeoLocation(lat, lon),
            )
            .build(),
    )
    .unwrap();
    (c, log)
}

#[test]
fn lnx_034_rounding_no_geoclue_91_nan_refused_and_silent() {
    let Some(d) = daemon("geoclue") else { return };
    let a = Addresses {
        session: None,
        system: Some(d.addr.clone()),
    };
    let short = Duration::from_secs(2);
    assert_eq!(
        bus::position(&a, short),
        Err(PositionFailure::Unavailable),
        "no GeoClue"
    );
    {
        let (_c, log) = geoclue(&d, Geo::At(47.37689, 8.54169));
        let (p, got) = platform(&d);
        p.ask_position(OpId(1)).unwrap();
        wait(&got, "position", |e| {
            matches!(e, PlatformEvent::PositionFound(OpId(1), ..))
        });
        let e = wait(&got, "position", |e| {
            matches!(e, PlatformEvent::PositionFound(..))
        });
        let PlatformEvent::PositionFound(_, lat, lon) = e else {
            unreachable!()
        };
        assert!(
            (lat - 47.4).abs() < 1e-9 && (lon - 8.5).abs() < 1e-9,
            "{lat} {lon}"
        );
        let l = log.lock().unwrap().clone();
        assert_eq!(l, ["DesktopId holm", "Accuracy 4", "Start", "Stop"]);
    }
    for (g, want) in [
        (Geo::At(91.0, 8.0), PositionFailure::Unavailable),
        (Geo::At(f64::NAN, 8.0), PositionFailure::Unavailable),
        (Geo::Refuse, PositionFailure::Refused),
        (Geo::Silent, PositionFailure::TimedOut),
    ] {
        let (c, log) = geoclue(&d, g);
        assert_eq!(bus::position(&a, short), Err(want));
        assert_eq!(
            log.lock().unwrap().last().map(String::as_str),
            Some("Stop"),
            "Stop in every case"
        );
        drop(c);
        std::thread::sleep(Duration::from_millis(100));
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// LNX-023, LNX-024: notifications by monitoring, badges

struct Notifier;
#[interface(name = "org.freedesktop.Notifications")]
impl Notifier {
    #[allow(clippy::too_many_arguments)]
    fn notify(
        &self,
        _app: &str,
        _replaces: u32,
        _icon: &str,
        _summary: &str,
        _body: &str,
        _actions: Vec<String>,
        _hints: HashMap<String, OwnedVariant>,
        _timeout: i32,
    ) -> u32 {
        7
    }
}

fn notify(d: &Daemon, app: &str, summary: &str, body: &str, hints: HashMap<&str, OwnedVariant>) {
    let c = block_on(zbus::connection::Builder::address(d.addr.as_str()).build()).unwrap();
    block_on(c.call_method(
        Some("org.freedesktop.Notifications"),
        "/org/freedesktop/Notifications",
        Some("org.freedesktop.Notifications"),
        "Notify",
        &(
            app,
            3u32,
            "icon",
            summary,
            body,
            Vec::<String>::new(),
            hints,
            -1i32,
        ),
    ))
    .unwrap();
}

#[test]
fn lnx_023_fields_and_embedded_text() {
    let Some(d) = daemon("notify") else { return };
    let _n = block_on(
        service(&d, "org.freedesktop.Notifications")
            .serve_at("/org/freedesktop/Notifications", Notifier)
            .build(),
    )
    .unwrap();
    let (p, got) = platform(&d);
    p.want(Topic::Notifications, true).unwrap();
    wait(&got, "access", |e| {
        *e == PlatformEvent::Capability(Cap::NotificationTexts, Capability::Available)
    });
    notify(
        &d,
        "Chat",
        "Anna",
        "hi\nsecond",
        HashMap::from([("desktop-entry", ov(Variant::from("org.chat.App")))]),
    );
    let e = wait(&got, "toast", |e| {
        matches!(e, PlatformEvent::Notification(_))
    });
    let PlatformEvent::Notification(t) = e else {
        unreachable!()
    };
    assert_eq!(t.id, 3);
    assert_eq!(t.app_id, "org.chat.App");
    assert_eq!(t.app_name, "Chat");
    assert_eq!(t.lines, ["Anna", "hi", "second"]);
    assert!(t.ticks > holm_base::time::UNIX_TICKS);
    // A bad hint falls back to the app name; an unusable name drops the notification.
    notify(
        &d,
        "Mail",
        "x",
        "y",
        HashMap::from([("desktop-entry", ov(Variant::from("../etc")))]),
    );
    wait(
        &got,
        "mail",
        |e| matches!(e, PlatformEvent::Notification(t) if t.app_id == "Mail"),
    );
    notify(&d, "../evil", "x", "y", HashMap::new());
    notify(&d, "Last", "x", "y", HashMap::new());
    wait(
        &got,
        "last",
        |e| matches!(e, PlatformEvent::Notification(t) if t.app_id == "Last"),
    );
    assert!(
        !got.lock()
            .unwrap()
            .iter()
            .any(|e| matches!(e, PlatformEvent::Notification(t) if t.app_name.contains("..")))
    );
    p.ask_notification_access(OpId(9)).unwrap();
    assert!(
        got.lock()
            .unwrap()
            .contains(&PlatformEvent::NotificationAccess(OpId(9), true))
    );
    assert_eq!(p.refresh_notifications(OpId(10)), Ok(None));
}

#[test]
fn lnx_023_monitoring_refused_is_limited() {
    let Some(d) = daemon_at(
        sys::temp("notify-refused"),
        r#"<deny send_interface="org.freedesktop.DBus.Monitoring"/>"#,
    ) else {
        return;
    };
    let (p, got) = platform(&d);
    p.want(Topic::Notifications, true).unwrap();
    wait(&got, "limited", |e| {
        *e == PlatformEvent::Capability(Cap::NotificationTexts, bus::MONITOR_REFUSED)
    });
}

#[test]
fn lnx_024_badges_visible_hidden_and_bad_uri() {
    let Some(d) = daemon("badges") else { return };
    let (p, got) = platform(&d);
    p.want(Topic::Notifications, true).unwrap();
    std::thread::sleep(Duration::from_millis(500));
    let c = block_on(zbus::connection::Builder::address(d.addr.as_str()).build()).unwrap();
    let up = |uri: &str, props: HashMap<&str, OwnedVariant>| {
        block_on(c.emit_signal(
            None::<&str>,
            "/com/canonical/unity/launcherentry/1",
            "com.canonical.Unity.LauncherEntry",
            "Update",
            &(uri, props),
        ))
        .unwrap()
    };
    up(
        "application://firefox.desktop",
        HashMap::from([
            ("count", ov(Variant::I64(3))),
            ("count-visible", ov(Variant::Bool(true))),
        ]),
    );
    wait(&got, "3", |e| {
        *e == PlatformEvent::Badge("firefox".into(), Some(3))
    });
    up(
        "application://firefox.desktop",
        HashMap::from([("count-visible", ov(Variant::Bool(false)))]),
    );
    wait(&got, "hidden", |e| {
        *e == PlatformEvent::Badge("firefox".into(), Some(0))
    });
    up(
        "application://../x.desktop",
        HashMap::from([("count", ov(Variant::I64(5)))]),
    );
    up(
        "application://mail.desktop",
        HashMap::from([("count", ov(Variant::I64(20000)))]),
    );
    wait(&got, "clamped", |e| {
        *e == PlatformEvent::Badge("mail".into(), Some(9999))
    });
    assert!(
        !got.lock()
            .unwrap()
            .iter()
            .any(|e| matches!(e, PlatformEvent::Badge(a, _) if a.contains("..")))
    );
}

#[test]
fn capabilities_follow_the_buses() {
    let Some(d) = daemon("caps") else { return };
    let (p, _) = platform(&d);
    let c = p.capabilities();
    for k in [
        Cap::Music,
        Cap::Notifications,
        Cap::BadgeCounts,
        Cap::NotificationTexts,
        Cap::Sleep,
        Cap::Location,
        Cap::Online,
    ] {
        assert_eq!(c.get(k), Capability::Available, "{k:?}");
    }
    assert_eq!(
        p.want(Topic::Volume, true),
        Ok(None),
        "A.4: always accepted"
    );
}

#[test]
fn restart_pauses_of_part_e() {
    let secs: Vec<u64> = (0..9).map(|t| bus::pause(t).as_secs()).collect();
    assert_eq!(secs, [0, 2, 4, 8, 16, 32, 60, 60, 60]);
}

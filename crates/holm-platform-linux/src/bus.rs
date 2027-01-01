//! The D-Bus parts (platform-linux.md B, M.1, M.2, D.2, D.3, D.4, D.6, N.1, N.2, N.4) on `zbus`.
//!
//! Each wanted topic runs on its own thread with its own connection: the thread reads the connection's messages through a
//! forwarding thread and a channel, so timers are plain `recv_timeout` (zbus 6 gives no public timer). A lost connection
//! is tried again by the restart pauses of part B.4 and everything is read again once it is back.

use std::collections::HashMap;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use holm_base::msg::{Mono, OpId};
use holm_platform::*;
use zbus::export::futures_core::Stream;
use zbus::{Connection, Message, MessageStream, OwnedObjectPath, OwnedVariant, Variant, block_on};

use crate::pure::{files, media, net, sys};

pub type Props = HashMap<String, OwnedVariant>;

const DBUS: &str = "org.freedesktop.DBus";
const PROPS: &str = "org.freedesktop.DBus.Properties";
const MPRIS: &str = "/org/mpris/MediaPlayer2";
const PLAYER: &str = "org.mpris.MediaPlayer2.Player";
const NM: &str = "org.freedesktop.NetworkManager";
const NM_PATH: &str = "/org/freedesktop/NetworkManager";
const LOGIN: &str = "org.freedesktop.login1";
const BLUEZ: &str = "org.bluez";
const GEOCLUE: &str = "org.freedesktop.GeoClue2";

/// Bus addresses; `None` is the usual session or system bus. Tests give private buses.
#[derive(Clone, Debug, Default)]
pub struct Addresses {
    pub session: Option<String>,
    pub system: Option<String>,
}

impl Addresses {
    fn of(&self, system: bool) -> Option<&str> {
        if system {
            self.system.as_deref()
        } else {
            self.session.as_deref()
        }
    }
}

/// B.1, B.5: a connection with 5 s per call.
pub fn connect(a: &Addresses, system: bool) -> Option<Connection> {
    connect_within(a, system, Duration::from_secs(5))
}

fn connect_within(a: &Addresses, system: bool, per_call: Duration) -> Option<Connection> {
    let b = match a.of(system) {
        Some(addr) => zbus::connection::Builder::address(addr),
        None if system => zbus::connection::Builder::system(),
        None => zbus::connection::Builder::session(),
    };
    block_on(b.method_timeout(per_call).build()).ok()
}

macro_rules! call {
    ($c:expr, $dest:expr, $path:expr, $iface:expr, $m:expr, $body:expr) => {
        block_on($c.call_method(Some($dest), $path, Some($iface), $m, $body)).ok()
    };
}

fn get_all(c: &Connection, dest: &str, path: &str, iface: &str) -> Option<Props> {
    call!(c, dest, path, PROPS, "GetAll", &(iface,))?
        .body()
        .deserialize::<Props>()
        .ok()
}

fn get(c: &Connection, dest: &str, path: &str, iface: &str, name: &str) -> Option<OwnedVariant> {
    call!(c, dest, path, PROPS, "Get", &(iface, name))?
        .body()
        .deserialize::<OwnedVariant>()
        .ok()
}

fn set(c: &Connection, dest: &str, path: &str, iface: &str, name: &str, v: Variant<'_>) -> bool {
    call!(c, dest, path, PROPS, "Set", &(iface, name, v)).is_some()
}

fn add_match(c: &Connection, rule: &str) -> bool {
    call!(c, DBUS, "/org/freedesktop/DBus", DBUS, "AddMatch", &(rule,)).is_some()
}

// Values by the rules of M.1: a variant inside a variant is looked through.
fn inner<'a>(v: &'a Variant<'a>) -> &'a Variant<'a> {
    match v {
        Variant::Variant(b) => inner(b),
        v => v,
    }
}
pub fn v_str(v: Option<&OwnedVariant>) -> Option<String> {
    match inner(v?) {
        Variant::Str(s) => Some(s.as_str().to_string()),
        Variant::ObjectPath(p) => Some(p.as_str().to_string()),
        _ => None,
    }
}
pub fn v_bool(v: Option<&OwnedVariant>) -> Option<bool> {
    match inner(v?) {
        Variant::Bool(b) => Some(*b),
        _ => None,
    }
}
/// Any integer or float type; text is no number.
pub fn v_num(v: Option<&OwnedVariant>) -> Option<f64> {
    Some(match inner(v?) {
        Variant::U8(n) => *n as f64,
        Variant::I16(n) => *n as f64,
        Variant::U16(n) => *n as f64,
        Variant::I32(n) => *n as f64,
        Variant::U32(n) => *n as f64,
        Variant::I64(n) => *n as f64,
        Variant::U64(n) => *n as f64,
        Variant::F64(n) => *n,
        _ => return None,
    })
}
/// A list of texts, or one text as a list of one.
pub fn v_strs(v: Option<&OwnedVariant>) -> Vec<String> {
    match v.map(|v| inner(v)) {
        Some(Variant::Array(a)) => a
            .inner()
            .iter()
            .filter_map(|e| match inner(e) {
                Variant::Str(s) => Some(s.as_str().to_string()),
                _ => None,
            })
            .collect(),
        Some(Variant::Str(s)) => vec![s.as_str().to_string()],
        _ => Vec::new(),
    }
}
fn v_dict(v: Option<&OwnedVariant>) -> Props {
    v.and_then(|v| v.try_clone().ok())
        .and_then(|v| Props::try_from(v).ok())
        .unwrap_or_default()
}

/// `CLOCK_BOOTTIME` in milliseconds (D.2: the clock that counts sleep).
pub fn boot_ms() -> u64 {
    let mut t: libc::timespec = unsafe { std::mem::zeroed() };
    unsafe { libc::clock_gettime(libc::CLOCK_BOOTTIME, &mut t) };
    t.tv_sec as u64 * 1000 + t.tv_nsec as u64 / 1_000_000
}

// ---------------------------------------------------------------------------------------------------------------------
// The topic thread (B.2, B.4)

/// One wanted topic; dropping or `stop` ends its thread.
pub struct Running {
    stop: Arc<AtomicBool>,
}

impl Running {
    pub fn stop(&self) {
        self.stop.store(true, Ordering::SeqCst);
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        self.stop();
    }
}

/// What a topic does with its connection.
pub trait Handler: Send + 'static {
    /// Match rules added on every (new) connection.
    fn rules(&self) -> Vec<String>;
    /// After connecting and adding the rules: read the state once. `false` closes the connection (handler refused).
    fn open(&mut self, c: &Connection) -> bool;
    fn message(&mut self, c: &Connection, m: &Message);
    /// About every 20 ms while open.
    fn tick(&mut self, _c: &Connection) {}
    /// The connection could not be made or was lost.
    fn lost(&mut self) {}
    /// Whether this connection monitors (N.1): no match rules are added then.
    fn monitor(&self) -> bool {
        false
    }
}

/// B.4: at once, then 2, 4, 8, 16, 32, then every 60 s.
pub fn pause(tries: u32) -> Duration {
    Duration::from_secs(match tries {
        0 => 0,
        1..=5 => 1 << tries,
        _ => 60,
    })
}

pub fn run(a: Addresses, system: bool, mut h: impl Handler) -> Running {
    let stop = Arc::new(AtomicBool::new(false));
    let s = stop.clone();
    std::thread::Builder::new()
        .name("holm-dbus".into())
        .spawn(move || {
            let mut tries = 0;
            while !s.load(Ordering::SeqCst) {
                let until = Instant::now() + pause(tries);
                while Instant::now() < until && !s.load(Ordering::SeqCst) {
                    std::thread::sleep(Duration::from_millis(50));
                }
                if s.load(Ordering::SeqCst) {
                    break;
                }
                let opened = Instant::now();
                if let Some(c) = connect(&a, system) {
                    serve(&c, &mut h, &s);
                    let _ = block_on(c.close());
                }
                if s.load(Ordering::SeqCst) {
                    break;
                }
                h.lost();
                // Ten minutes of a working connection start again from the front.
                tries = if opened.elapsed() >= Duration::from_secs(600) {
                    0
                } else {
                    tries + 1
                };
            }
        })
        .expect("thread");
    Running { stop }
}

fn serve(c: &Connection, h: &mut impl Handler, stop: &AtomicBool) {
    let mut stream = MessageStream::from(c);
    let (tx, rx) = mpsc::channel::<Message>();
    // A task on zbus's shared runtime, not a thread in `block_on`: only one thread at a time can drive that runtime.
    let fwd = zruntime::spawn(async move {
        while let Some(Ok(m)) = std::future::poll_fn(|cx| Pin::new(&mut stream).poll_next(cx)).await
        {
            if tx.send(m).is_err() {
                break;
            }
        }
    });
    if !h.monitor() && !h.rules().iter().all(|r| add_match(c, r)) {
        return;
    }
    if !h.open(c) {
        return;
    }
    loop {
        match rx.recv_timeout(Duration::from_millis(20)) {
            Ok(m) => h.message(c, &m),
            Err(RecvTimeoutError::Timeout) => {
                if stop.load(Ordering::SeqCst) || c.is_closed() {
                    break;
                }
                h.tick(c);
            }
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }
    drop(rx);
    drop(fwd); // dropping the task cancels it
}

fn member(m: &Message) -> String {
    m.header()
        .member()
        .map(|s| s.as_str().to_string())
        .unwrap_or_default()
}
fn interface(m: &Message) -> String {
    m.header()
        .interface()
        .map(|s| s.as_str().to_string())
        .unwrap_or_default()
}
fn path(m: &Message) -> String {
    m.header()
        .path()
        .map(|s| s.as_str().to_string())
        .unwrap_or_default()
}
fn is_signal(m: &Message) -> bool {
    m.message_type() == zbus::message::Type::Signal
}

// ---------------------------------------------------------------------------------------------------------------------
// M.1, M.2: players

pub fn snapshot(bus_name: &str, root: &Props, p: &Props, at: Mono) -> PlayerSnapshot {
    let meta = v_dict(p.get("Metadata"));
    let can = |n: &str| media::can(n, v_bool(p.get(n)));
    let track = v_str(meta.get("mpris:trackid"));
    let us_to_ms = |v: f64| (v.max(0.0) / 1000.0) as u64;
    let artists = v_strs(meta.get("xesam:artist"));
    PlayerSnapshot {
        id: bus_name.to_string(),
        app_name: media::player_name(v_str(root.get("Identity")).as_deref(), bus_name),
        title: v_str(meta.get("xesam:title")).unwrap_or_default(),
        artist: media::artists(&artists.iter().map(String::as_str).collect::<Vec<_>>()),
        album: v_str(meta.get("xesam:album")).unwrap_or_default(),
        length: v_num(meta.get("mpris:length"))
            .filter(|l| *l > 0.0)
            .map(us_to_ms),
        position: v_num(p.get("Position")).map_or(0, us_to_ms),
        at,
        speed: media::rate(v_num(p.get("Rate")).unwrap_or(1.0)),
        status: match v_str(p.get("PlaybackStatus")).as_deref() {
            Some("Playing") => PlayStatus::Playing,
            Some("Paused") => PlayStatus::Paused,
            _ => PlayStatus::Stopped,
        },
        play_pause: can("CanControl") && (can("CanPlay") || can("CanPause")),
        previous: can("CanControl") && can("CanGoPrevious"),
        next: can("CanControl") && can("CanGoNext"),
        shuffle: v_bool(p.get("Shuffle")),
        repeat: v_str(p.get("LoopStatus")).and_then(|l| match l.as_str() {
            "None" => Some(Repeat::Off),
            "Track" => Some(Repeat::One),
            "Playlist" => Some(Repeat::All),
            _ => None,
        }),
        can_seek: media::can_seek(v_bool(p.get("CanSeek")), track.as_deref()),
        can_raise: v_bool(root.get("CanRaise")) == Some(true),
        is_current: false,
    }
}

fn player_names(c: &Connection) -> Option<Vec<String>> {
    let names: Vec<String> = call!(c, DBUS, "/org/freedesktop/DBus", DBUS, "ListNames", &())?
        .body()
        .deserialize()
        .ok()?;
    Some(
        names
            .into_iter()
            .filter(|n| n.starts_with("org.mpris.MediaPlayer2."))
            .collect(),
    )
}

pub fn read_players(c: &Connection) -> Option<Vec<PlayerSnapshot>> {
    let mut out = Vec::new();
    for n in player_names(c)? {
        let root = get_all(c, &n, MPRIS, "org.mpris.MediaPlayer2")?;
        let p = get_all(c, &n, MPRIS, PLAYER)?;
        out.push(snapshot(&n, &root, &p, Mono(boot_ms())));
    }
    out.sort_by(|a, b| a.id.cmp(&b.id));
    Some(out)
}

/// Merges events (M.1): reads 120 ms after the last one, at the latest 1 s after the first of a burst.
pub struct Players {
    pub send: EventSender,
    burst: Option<(Instant, Instant)>,
}

impl Players {
    pub fn new(send: EventSender) -> Self {
        Players { send, burst: None }
    }
    fn read(&mut self, c: &Connection) {
        self.burst = None;
        (self.send)(match read_players(c) {
            Some(p) => PlatformEvent::Players(p),
            None => PlatformEvent::PlayersFailed,
        });
    }
}

impl Handler for Players {
    fn rules(&self) -> Vec<String> {
        vec![
            "type='signal',sender='org.freedesktop.DBus',member='NameOwnerChanged',arg0namespace='org.mpris.MediaPlayer2'".into(),
            format!("type='signal',interface='{PROPS}',member='PropertiesChanged',path='{MPRIS}'"),
            format!("type='signal',interface='{PLAYER}',member='Seeked',path='{MPRIS}'"),
        ]
    }
    fn open(&mut self, c: &Connection) -> bool {
        self.read(c);
        true
    }
    fn message(&mut self, c: &Connection, m: &Message) {
        if !is_signal(m) {
            return;
        }
        if member(m) == "NameOwnerChanged" {
            // M.2: a vanished name removes its player at once.
            if let Ok((_, _, new)) = m.body().deserialize::<(String, String, String)>()
                && new.is_empty()
            {
                return self.read(c);
            }
        }
        let now = Instant::now();
        self.burst = Some((self.burst.map_or(now, |b| b.0), now));
    }
    fn tick(&mut self, c: &Connection) {
        if let Some((first, last)) = self.burst
            && (last.elapsed() >= Duration::from_millis(120)
                || first.elapsed() >= Duration::from_secs(1))
        {
            self.read(c);
        }
    }
    fn lost(&mut self) {
        self.burst = None;
    }
}

/// M.1 commands on the player `name`.
pub fn command(c: &Connection, name: &str, cmd: MediaCommand) -> bool {
    if !name.starts_with("org.mpris.MediaPlayer2.") {
        return false;
    }
    let m = |method: &str| call!(c, name, MPRIS, PLAYER, method, &()).is_some();
    match cmd {
        MediaCommand::Play => m("Play"),
        MediaCommand::Pause => m("Pause"),
        MediaCommand::Next => m("Next"),
        MediaCommand::Previous => m("Previous"),
        MediaCommand::Shuffle(on) => set(c, name, MPRIS, PLAYER, "Shuffle", Variant::Bool(on)),
        MediaCommand::Repeat(r) => {
            let v = match r {
                Repeat::Off => "None",
                Repeat::One => "Track",
                Repeat::All => "Playlist",
            };
            set(c, name, MPRIS, PLAYER, "LoopStatus", Variant::from(v))
        }
        MediaCommand::Seek(ms) => {
            let meta = v_dict(get(c, name, MPRIS, PLAYER, "Metadata").as_ref());
            let Some(track) = v_str(meta.get("mpris:trackid")).filter(|t| t.starts_with('/'))
            else {
                return false;
            };
            let Ok(p) = zbus::ObjectPath::try_from(track.as_str()) else {
                return false;
            };
            call!(
                c,
                name,
                MPRIS,
                PLAYER,
                "SetPosition",
                &(p, (ms as i64) * 1000)
            )
            .is_some()
        }
    }
}

/// `RaisePlayer`: `Raise` only if `CanRaise` is true.
pub fn raise(c: &Connection, name: &str) -> bool {
    name.starts_with("org.mpris.MediaPlayer2.")
        && v_bool(get(c, name, MPRIS, "org.mpris.MediaPlayer2", "CanRaise").as_ref()) == Some(true)
        && call!(c, name, MPRIS, "org.mpris.MediaPlayer2", "Raise", &()).is_some()
}

// ---------------------------------------------------------------------------------------------------------------------
// D.2: sleep and session end (logind, system bus for the whole run)

pub struct Logind {
    pub send: EventSender,
    session: Option<String>,
    locked: Option<bool>,
}

impl Logind {
    pub fn new(send: EventSender) -> Self {
        Logind {
            send,
            session: None,
            locked: None,
        }
    }
}

impl Handler for Logind {
    fn rules(&self) -> Vec<String> {
        vec![
            format!(
                "type='signal',sender='{LOGIN}',interface='{LOGIN}.Manager',member='PrepareForSleep'"
            ),
            format!(
                "type='signal',sender='{LOGIN}',interface='{LOGIN}.Manager',member='PrepareForShutdown'"
            ),
            format!(
                "type='signal',sender='{LOGIN}',interface='{PROPS}',member='PropertiesChanged',arg0='{LOGIN}.Session'"
            ),
        ]
    }
    fn open(&mut self, c: &Connection) -> bool {
        let m = "/org/freedesktop/login1";
        let manager = format!("{LOGIN}.Manager");
        let by_id = std::env::var("XDG_SESSION_ID")
            .ok()
            .and_then(|id| call!(c, LOGIN, m, manager.as_str(), "GetSession", &(id,)));
        let reply = by_id.or_else(|| {
            call!(
                c,
                LOGIN,
                m,
                manager.as_str(),
                "GetSessionByPID",
                &(std::process::id(),)
            )
        });
        self.session = reply
            .and_then(|r| r.body().deserialize::<OwnedObjectPath>().ok())
            .map(|p| p.as_str().to_string());
        self.locked = self.session.as_deref().and_then(|s| {
            v_bool(get(c, LOGIN, s, &format!("{LOGIN}.Session"), "LockedHint").as_ref())
        });
        true
    }
    fn message(&mut self, _: &Connection, m: &Message) {
        if !is_signal(m) {
            return;
        }
        match member(m).as_str() {
            "PrepareForSleep" => {
                if let Ok(start) = m.body().deserialize::<bool>() {
                    (self.send)(if start {
                        PlatformEvent::Suspending
                    } else {
                        PlatformEvent::Resumed { slept: true }
                    });
                }
            }
            "PrepareForShutdown" => {
                if m.body().deserialize::<bool>() == Ok(true) {
                    (self.send)(PlatformEvent::SessionEnding);
                }
            }
            "PropertiesChanged" if self.session.as_deref() == Some(path(m).as_str()) => {
                if let Ok((_, changed, _)) = m.body().deserialize::<(String, Props, Vec<String>)>()
                    && let Some(now) = v_bool(changed.get("LockedHint"))
                {
                    if self.locked == Some(true) && !now {
                        (self.send)(PlatformEvent::Resumed { slept: false });
                    }
                    self.locked = Some(now);
                }
            }
            _ => {}
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// D.3: Bluetooth

/// Kind by BlueZ's icon name (features LNX-019).
pub fn bt_kind(icon: &str) -> &'static str {
    match icon {
        "audio-headset" | "audio-headphones" | "audio-card" | "audio-speakers" => "headphones",
        "input-mouse" => "mouse",
        "input-keyboard" => "keyboard",
        "input-gaming" => "controller",
        "input-tablet" => "pen",
        "phone" => "phone",
        "computer" => "computer",
        _ => "other",
    }
}

type Objects = HashMap<OwnedObjectPath, HashMap<String, Props>>;

fn objects(c: &Connection) -> Option<Objects> {
    call!(
        c,
        BLUEZ,
        "/",
        "org.freedesktop.DBus.ObjectManager",
        "GetManagedObjects",
        &()
    )?
    .body()
    .deserialize::<Objects>()
    .ok()
}

/// Paired devices, keyed by object path, and the first adapter's `Powered` (lowest object path).
pub fn bt_read(c: &Connection) -> Option<(Vec<BtDevice>, Option<bool>)> {
    let o = objects(c)?;
    let mut paths: Vec<_> = o.keys().collect();
    paths.sort_by(|a, b| a.as_str().cmp(b.as_str()));
    let radio = paths
        .iter()
        .find_map(|p| o[*p].get("org.bluez.Adapter1"))
        .map(|a| v_bool(a.get("Powered")) == Some(true));
    let list = paths
        .iter()
        .filter_map(|p| {
            let d = o[*p].get("org.bluez.Device1")?;
            let paired = v_bool(d.get("Paired")) == Some(true);
            paired.then(|| BtDevice {
                id: p.as_str().to_string(),
                name: v_str(d.get("Alias"))
                    .or_else(|| v_str(d.get("Name")))
                    .unwrap_or_default(),
                kind: bt_kind(&v_str(d.get("Icon")).unwrap_or_default()).to_string(),
                paired,
                connected: v_bool(d.get("Connected")),
                can_connect: true,
                battery: o[*p]
                    .get("org.bluez.Battery1")
                    .and_then(|b| v_num(b.get("Percentage")))
                    .map(|v| v.clamp(0.0, 100.0) as u8),
            })
        })
        .collect();
    Some((list, radio))
}

pub fn bt_first_adapter(c: &Connection) -> Option<String> {
    let o = objects(c)?;
    let mut a: Vec<_> = o
        .iter()
        .filter(|(_, i)| i.contains_key("org.bluez.Adapter1"))
        .map(|(p, _)| p.as_str().to_string())
        .collect();
    a.sort();
    a.into_iter().next()
}

pub fn bt_set_radio(c: &Connection, on: bool) -> bool {
    bt_first_adapter(c).is_some_and(|a| {
        set(
            c,
            BLUEZ,
            &a,
            "org.bluez.Adapter1",
            "Powered",
            Variant::Bool(on),
        )
    })
}

/// `Connect` and `Disconnect` get 30 s (B.5).
pub fn bt_connect(a: &Addresses, id: &str, on: bool) -> bool {
    let Some(p) = id.strip_prefix("/org/bluez/").map(|_| id) else {
        return false;
    };
    let Some(c) = connect_within(a, true, Duration::from_secs(30)) else {
        return false;
    };
    let ok = call!(
        c,
        BLUEZ,
        p,
        "org.bluez.Device1",
        if on { "Connect" } else { "Disconnect" },
        &()
    )
    .is_some();
    let _ = block_on(c.close());
    ok
}

pub struct Bluetooth {
    pub send: EventSender,
    radio: Option<Option<bool>>,
}

impl Bluetooth {
    pub fn new(send: EventSender) -> Self {
        Bluetooth { send, radio: None }
    }
    fn radio(&mut self, c: &Connection) {
        let r = bt_read(c).and_then(|(_, r)| r);
        if self.radio != Some(r) {
            self.radio = Some(r);
            (self.send)(PlatformEvent::Radio(r));
        }
    }
}

impl Handler for Bluetooth {
    fn rules(&self) -> Vec<String> {
        vec![
            format!(
                "type='signal',sender='{BLUEZ}',interface='org.freedesktop.DBus.ObjectManager'"
            ),
            format!(
                "type='signal',sender='{BLUEZ}',interface='{PROPS}',member='PropertiesChanged'"
            ),
        ]
    }
    fn open(&mut self, c: &Connection) -> bool {
        self.radio = None;
        self.radio(c);
        (self.send)(PlatformEvent::BluetoothChanged);
        true
    }
    fn message(&mut self, c: &Connection, m: &Message) {
        if !is_signal(m) {
            return;
        }
        let watched = match member(m).as_str() {
            "InterfacesAdded" | "InterfacesRemoved" => true,
            "PropertiesChanged" => m
                .body()
                .deserialize::<(String, Props, Vec<String>)>()
                .is_ok_and(|(i, _, _)| {
                    matches!(
                        i.as_str(),
                        "org.bluez.Device1" | "org.bluez.Battery1" | "org.bluez.Adapter1"
                    )
                }),
            _ => false,
        };
        if watched {
            (self.send)(PlatformEvent::BluetoothChanged);
            self.radio(c);
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// D.4: online

pub struct Online {
    pub send: EventSender,
    last: Option<OnlineState>,
    nm: bool,
    /// The netlink watch's change count (D.4) and the value last seen.
    changes: Arc<std::sync::atomic::AtomicU64>,
    seen: u64,
}

impl Online {
    pub fn new(send: EventSender, changes: Arc<std::sync::atomic::AtomicU64>) -> Self {
        Online {
            send,
            last: None,
            nm: false,
            seen: changes.load(Ordering::SeqCst),
            changes,
        }
    }
    fn put(&mut self, v: OnlineState) {
        if self.last != Some(v) {
            self.last = Some(v);
            (self.send)(PlatformEvent::Online(v));
        }
    }
    fn fallback(&mut self) {
        let up = !crate::devices::adapters().is_empty();
        self.put(if up {
            OnlineState::Online
        } else {
            OnlineState::Offline
        });
    }
}

fn nm_state(v: Option<f64>) -> OnlineState {
    if v.is_some_and(|n| net::online(n as u32)) {
        OnlineState::Online
    } else {
        OnlineState::Offline
    }
}

impl Handler for Online {
    fn rules(&self) -> Vec<String> {
        vec![format!(
            "type='signal',sender='{NM}',interface='{PROPS}',member='PropertiesChanged',path='{NM_PATH}'"
        )]
    }
    fn open(&mut self, c: &Connection) -> bool {
        let v = get(c, NM, NM_PATH, NM, "Connectivity");
        self.nm = v.is_some();
        self.last = None;
        if self.nm {
            self.put(nm_state(v_num(v.as_ref())));
        } else {
            self.fallback();
        }
        (self.send)(PlatformEvent::Adapters(crate::devices::adapters()));
        true
    }
    fn message(&mut self, _: &Connection, m: &Message) {
        if is_signal(m)
            && member(m) == "PropertiesChanged"
            && let Ok((i, changed, _)) = m.body().deserialize::<(String, Props, Vec<String>)>()
            && i == NM
            && let Some(v) = changed.get("Connectivity")
        {
            self.nm = true;
            self.put(nm_state(v_num(Some(v))));
        }
    }
    fn tick(&mut self, _: &Connection) {
        // D.4: after a netlink change the adapters go out, and without NetworkManager the adapter rule decides.
        let n = self.changes.load(Ordering::SeqCst);
        if n != self.seen {
            self.seen = n;
            (self.send)(PlatformEvent::Adapters(crate::devices::adapters()));
            if !self.nm {
                self.fallback();
            }
        }
    }
    fn lost(&mut self) {
        self.nm = false;
        self.fallback();
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// D.6: position

pub fn position(a: &Addresses, timeout: Duration) -> Result<(f64, f64), PositionFailure> {
    let c = connect(a, true).ok_or(PositionFailure::Unavailable)?;
    let r = position_on(&c, timeout);
    let _ = block_on(c.close());
    r
}

fn position_on(c: &Connection, timeout: Duration) -> Result<(f64, f64), PositionFailure> {
    let manager = "/org/freedesktop/GeoClue2/Manager";
    let client: OwnedObjectPath = call!(
        c,
        GEOCLUE,
        manager,
        "org.freedesktop.GeoClue2.Manager",
        "GetClient",
        &()
    )
    .and_then(|r| r.body().deserialize().ok())
    .ok_or(PositionFailure::Unavailable)?;
    let client = client.as_str().to_string();
    let ci = "org.freedesktop.GeoClue2.Client";
    let rule = format!(
        "type='signal',sender='{GEOCLUE}',interface='{ci}',member='LocationUpdated',path='{client}'"
    );
    let mut stream = block_on(MessageStream::for_match_rule(rule.as_str(), c, None))
        .map_err(|_| PositionFailure::Unavailable)?;
    let mut r = Err(PositionFailure::Unavailable);
    if set(c, GEOCLUE, &client, ci, "DesktopId", Variant::from("holm"))
        && set(
            c,
            GEOCLUE,
            &client,
            ci,
            "RequestedAccuracyLevel",
            Variant::U32(4),
        )
    {
        r = match block_on(c.call_method(Some(GEOCLUE), client.as_str(), Some(ci), "Start", &())) {
            Err(zbus::Error::MethodError(n, _, _))
                if n.as_str() == "org.freedesktop.DBus.Error.AccessDenied" =>
            {
                Err(PositionFailure::Refused)
            }
            Err(zbus::Error::FDO(e)) if matches!(*e, zbus::fdo::Error::AccessDenied(_)) => {
                Err(PositionFailure::Refused)
            }
            Err(_) => Err(PositionFailure::Unavailable),
            Ok(_) => {
                let (tx, rx) = mpsc::channel();
                let _wait = zruntime::spawn(async move {
                    let m = std::future::poll_fn(|cx| Pin::new(&mut stream).poll_next(cx)).await;
                    let _ = tx.send(m);
                });
                match rx.recv_timeout(timeout) {
                    Ok(Some(Ok(m))) => m
                        .body()
                        .deserialize::<(OwnedObjectPath, OwnedObjectPath)>()
                        .ok()
                        .and_then(|(_, new)| {
                            get_all(
                                c,
                                GEOCLUE,
                                new.as_str(),
                                "org.freedesktop.GeoClue2.Location",
                            )
                        })
                        .and_then(|l| {
                            sys::round_position(
                                v_num(l.get("Latitude"))?,
                                v_num(l.get("Longitude"))?,
                            )
                        })
                        .ok_or(PositionFailure::Unavailable),
                    Ok(_) => Err(PositionFailure::Unavailable),
                    Err(_) => Err(PositionFailure::TimedOut),
                }
            }
        };
    }
    // `Stop` is called in every case.
    let _ = call!(c, GEOCLUE, client.as_str(), ci, "Stop", &());
    r
}

// ---------------------------------------------------------------------------------------------------------------------
// N.1, N.2: notification texts by monitoring

pub const MONITOR_REFUSED: Capability =
    Capability::Limited("Session D-Bus monitoring is unavailable – app badge counts only");

fn clip(s: &str, n: usize) -> String {
    s.chars().take(n).collect()
}

/// Seconds since 1970 to .NET UTC ticks.
pub fn ticks_now() -> i64 {
    let ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64);
    holm_base::time::UNIX_TICKS + ms * 10_000
}

/// N.2: one monitored `Notify` call; a body of another signature is dropped.
pub fn toast(m: &Message, ticks: i64) -> Option<SystemToast> {
    if m.message_type() != zbus::message::Type::MethodCall
        || member(m) != "Notify"
        || interface(m) != "org.freedesktop.Notifications"
    {
        return None;
    }
    let body = m.body();
    // zbus may write the body's signature with or without the outer parentheses of a struct.
    let sig = body.signature().to_string();
    if sig != "susssasa{sv}i" && sig != "(susssasa{sv}i)" {
        return None;
    }
    #[allow(clippy::type_complexity)]
    let (app_name, replaces, _icon, summary, text, _actions, hints, _timeout): (
        String,
        u32,
        String,
        String,
        String,
        Vec<String>,
        Props,
        i32,
    ) = body.deserialize().ok()?;
    let app_name = clip(&app_name, 256);
    let app_id =
        files::notification_app_id(v_str(hints.get("desktop-entry")).as_deref(), &app_name)?;
    let mut lines = vec![clip(&summary, 4096)];
    lines.extend(clip(&text, 4096).split('\n').map(str::to_string));
    Some(SystemToast {
        id: replaces,
        app_id,
        app_name,
        lines,
        ticks,
    })
}

pub struct Monitor {
    pub send: EventSender,
}

impl Handler for Monitor {
    fn rules(&self) -> Vec<String> {
        Vec::new()
    }
    fn monitor(&self) -> bool {
        true
    }
    fn open(&mut self, c: &Connection) -> bool {
        let rule = "type='method_call',interface='org.freedesktop.Notifications',member='Notify'";
        let ok = call!(
            c,
            DBUS,
            "/org/freedesktop/DBus",
            "org.freedesktop.DBus.Monitoring",
            "BecomeMonitor",
            &(vec![rule], 0u32)
        )
        .is_some();
        (self.send)(PlatformEvent::Capability(
            Cap::NotificationTexts,
            if ok {
                Capability::Available
            } else {
                MONITOR_REFUSED
            },
        ));
        ok
    }
    fn message(&mut self, _: &Connection, m: &Message) {
        if let Some(t) = toast(m, ticks_now()) {
            (self.send)(PlatformEvent::Notification(t));
        }
    }
    fn lost(&mut self) {
        (self.send)(PlatformEvent::Capability(
            Cap::NotificationTexts,
            Capability::Missing("no session bus"),
        ));
    }
}

// N.4: badges

pub struct BadgeWatch {
    pub send: EventSender,
    pub badges: Arc<Mutex<files::Badges>>,
}

impl Handler for BadgeWatch {
    fn rules(&self) -> Vec<String> {
        vec!["type='signal',interface='com.canonical.Unity.LauncherEntry',member='Update'".into()]
    }
    fn open(&mut self, _: &Connection) -> bool {
        true
    }
    fn message(&mut self, _: &Connection, m: &Message) {
        if !is_signal(m) || member(m) != "Update" {
            return;
        }
        let Ok((uri, props)) = m.body().deserialize::<(String, Props)>() else {
            return;
        };
        let count = v_num(props.get("count")).map(|c| c as i64);
        let visible = v_bool(props.get("count-visible"));
        if let Some((id, n)) = self.badges.lock().unwrap().update(&uri, count, visible) {
            (self.send)(PlatformEvent::Badge(id, Some(n)));
        }
    }
}

/// Keeps one use of a connection for one-shot effects (B.2): connect, do, close.
pub fn once<T>(a: &Addresses, system: bool, f: impl FnOnce(&Connection) -> T) -> Option<T> {
    let c = connect(a, system)?;
    let r = f(&c);
    let _ = block_on(c.close());
    Some(r)
}

/// `ReadBluetooth`: every call is answered; a reading that fails answers none.
pub fn read_bluetooth(a: &Addresses, op: OpId) -> PlatformEvent {
    PlatformEvent::BluetoothList(op, once(a, true, |c| bt_read(c).map(|(l, _)| l)).flatten())
}

/// M.3: the player's `mpris:artUrl`.
pub fn art_url(c: &Connection, name: &str) -> Option<String> {
    if !name.starts_with("org.mpris.MediaPlayer2.") {
        return None;
    }
    v_str(v_dict(get(c, name, MPRIS, PLAYER, "Metadata").as_ref()).get("mpris:artUrl"))
}

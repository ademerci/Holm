//! The Beam transfer formats of `formats-transfer.md`: the nearby packet and its table (2), safe file names (3),
//! the messages of one transfer (4) and the waiting list on disk (5); and the transit relay greeting of
//! `formats-channel.md` 5. The channel and the Beam code are `holm-crypto`'s, re-exported here (channel 2).

use crate::{cut_clusters, is_hex32, units};
use holm_base::json::{Encoder, Guid, Node, Record, Source, Value, Writer, kind, parse};
use holm_base::text::remove_unsafe;
use holm_base::time::{Time, Zone};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};

pub use holm_crypto::{
    Channel, ChannelKeys, ChannelSecret, CheckCode, CryptoError, Nearby as NearbyExchange, Role,
    ShareSecret, channel_keys, find_beam_code, new_beam_code, random_bytes,
};

// ---------------------------------------------------------------- 2. nearby discovery

pub const NEARBY_PORT: u16 = 47811;
const AGE_MS: i64 = 3 * 60 * 1000;
const MAX_ENTRIES: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PacketKind {
    Query,
    Hello,
    Bye,
}

impl PacketKind {
    fn text(self) -> &'static str {
        match self {
            PacketKind::Query => "query",
            PacketKind::Hello => "hello",
            PacketKind::Bye => "bye",
        }
    }
}

/// A name cleaned and cut to `n` units between whole clusters, as 2.2 writes `Name` and 4.3 `Sender`.
fn written_name(profile: Option<&str>, n: usize) -> String {
    let clean = remove_unsafe(profile.unwrap_or(""), false, true);
    let cut = cut_clusters(clean.trim(), |p| units(p) <= n);
    if cut.is_empty() {
        "Holm".into()
    } else {
        cut.into()
    }
}

/// 2.4 step 8 and 4.3: unsafe removed, trimmed, first `n` units (one earlier at a split pair); empty gives `empty`.
fn read_name(s: Option<&str>, n: usize, empty: &str) -> String {
    let clean = remove_unsafe(s.unwrap_or(""), false, true);
    let mut out = String::new();
    let mut u = 0;
    for c in clean.trim().chars() {
        u += c.len_utf16();
        if u > n {
            break;
        }
        out.push(c);
    }
    if out.is_empty() { empty.into() } else { out }
}

/// 2.2: one packet as new Holm writes it.
pub fn write_packet(kind: PacketKind, id: &Guid, profile: Option<&str>, port: u16) -> Vec<u8> {
    let mut w = Writer::new(Encoder::Default);
    w.begin_object();
    w.name("App").text("WinNotch");
    w.name("V").int(1);
    w.name("T").text(kind.text());
    w.name("Id").text(&id.to_string());
    w.name("Name").text(&written_name(profile, 40));
    w.name("Port").int(i64::from(port));
    w.end_object();
    w.finish().into_bytes()
}

/// A datagram read by 2.4 step 2; `t` is `None` for null or an unknown kind.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Packet {
    t: Option<PacketKind>,
    id: Guid,
    name: String,
    port: i32,
}

fn read_packet(bytes: &[u8]) -> Option<Packet> {
    if bytes.len() > 2048 {
        return None;
    }
    let node = parse(bytes, Source::Network).ok()?;
    let mut r = Record::root(&node).ok()??;
    let app = r.get("App", kind::text);
    let v = r.get("V", kind::int32);
    let t = r.get("T", kind::text);
    let id = r.get("Id", kind::guid);
    let name = r.get("Name", kind::text);
    let port = r.get("Port", kind::int32);
    if !r.refused().is_empty()
        || app.flatten().as_deref() != Some("WinNotch")
        || v.unwrap_or(0) != 1
    {
        return None;
    }
    let t = match t.flatten().as_deref() {
        Some("query") => Some(PacketKind::Query),
        Some("hello") => Some(PacketKind::Hello),
        Some("bye") => Some(PacketKind::Bye),
        _ => None,
    };
    Some(Packet {
        t,
        id: id.unwrap_or(Guid([0; 16])),
        name: read_name(name.flatten().as_deref(), 40, "Holm"),
        port: port.unwrap_or(0),
    })
}

/// 2.4 step 4: loopback, 10/8, 172.16/12, 192.168/16, 169.254/16, 100.64/10; a mapped IPv6 address as IPv4.
pub fn is_local_source(ip: IpAddr) -> Option<Ipv4Addr> {
    let v4 = match ip {
        IpAddr::V4(a) => a,
        IpAddr::V6(a) => a.to_ipv4_mapped()?,
    };
    let o = v4.octets();
    let local = v4.is_loopback()
        || o[0] == 10
        || (o[0] == 172 && (16..32).contains(&o[1]))
        || (o[0] == 192 && o[1] == 168)
        || (o[0] == 169 && o[1] == 254)
        || (o[0] == 100 && (64..128).contains(&o[1]));
    local.then_some(v4)
}

/// One nearby Holm.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Peer {
    pub id: Guid,
    pub name: String,
    pub address: Ipv4Addr,
    pub port: u16,
    pub seen_ms: i64,
}

/// The nearby table of 2.4 with its answer limits; times are monotonic milliseconds.
pub struct NearbyTable {
    own: Guid,
    peers: Vec<Peer>,
    window_start: Option<i64>,
    window_answers: u32,
    answered: Vec<(Ipv4Addr, i64)>,
}

impl NearbyTable {
    pub fn new(own: Guid) -> Self {
        NearbyTable {
            own,
            peers: Vec::new(),
            window_start: None,
            window_answers: 0,
            answered: Vec::new(),
        }
    }

    /// A new `Id` after a name change (2.3); the entries stay.
    pub fn set_own(&mut self, own: Guid) {
        self.own = own;
    }

    /// Step 5, also run when the 30 s `query` is due.
    pub fn drop_old(&mut self, now: i64) {
        self.peers.retain(|p| now - p.seen_ms < AGE_MS);
    }

    pub fn peers(&self) -> &[Peer] {
        &self.peers
    }

    /// 2.4 steps 1 to 9. `Some(to)` means: send a `hello` to `to`.
    pub fn receive(&mut self, bytes: &[u8], from: SocketAddr, now: i64) -> Option<SocketAddr> {
        let p = read_packet(bytes)?;
        if p.id == self.own || from.port() == 0 {
            return None;
        }
        let addr = is_local_source(from.ip())?;
        self.drop_old(now);
        if p.t == Some(PacketKind::Bye) {
            self.peers.retain(|e| !(e.id == p.id && e.address == addr));
            return None;
        }
        let port = u16::try_from(p.port).ok().filter(|&x| x > 0)?;
        let known = self.peers.iter().position(|e| e.id == p.id);
        match known {
            Some(i) if self.peers[i].address != addr => return None,
            Some(i) => {
                self.peers[i] = Peer {
                    id: p.id,
                    name: p.name,
                    address: addr,
                    port,
                    seen_ms: now,
                };
            }
            None => {
                self.peers
                    .retain(|e| !(e.name == p.name && e.address == addr));
                let from_addr = self.peers.iter().filter(|e| e.address == addr).count();
                if from_addr >= 2 || self.peers.len() >= MAX_ENTRIES {
                    return None;
                }
                self.peers.push(Peer {
                    id: p.id,
                    name: p.name,
                    address: addr,
                    port,
                    seen_ms: now,
                });
            }
        }
        if p.t != Some(PacketKind::Query) {
            return None;
        }
        match self.window_start {
            Some(s) if now - s < 1000 => {}
            _ => {
                self.window_start = Some(now);
                self.window_answers = 0;
            }
        }
        self.answered.retain(|&(_, t)| now - t < 2000);
        if self.window_answers >= 10 || self.answered.iter().any(|&(a, _)| a == addr) {
            return None;
        }
        self.window_answers += 1;
        self.answered.push((addr, now));
        Some(from)
    }
}

/// 2.3: the directed broadcast targets of the adapters `(name and description, address, mask)`, plus the limited one.
pub fn broadcast_targets(adapters: &[(String, Ipv4Addr, Ipv4Addr)]) -> Vec<Ipv4Addr> {
    let mut out = vec![Ipv4Addr::BROADCAST];
    for (label, a, m) in adapters {
        if a.is_loopback() || m.is_unspecified() || is_virtual(label) {
            continue;
        }
        let b = Ipv4Addr::from(u32::from(*a) | !u32::from(*m));
        if !out.contains(&b) {
            out.push(b);
        }
    }
    out
}

/// `transfer.md` H.1: the phone link's address, the first adapter `(name and description, address, mask)` that is not
/// loopback, virtual or VPN and has a private IPv4 address (10/8, 172.16/12, 192.168/16).
pub fn phone_address(adapters: &[(String, Ipv4Addr, Ipv4Addr)]) -> Option<Ipv4Addr> {
    adapters
        .iter()
        .find(|(l, a, _)| a.is_private() && !a.is_loopback() && !is_virtual(l))
        .map(|(_, a, _)| *a)
}

fn is_virtual(label: &str) -> bool {
    const VIRTUAL: [&str; 15] = [
        "hyper-v",
        "vethernet",
        "virtualbox",
        "vmware",
        "wsl",
        "docker",
        "vpn",
        "tap-windows",
        "wintun",
        "wireguard",
        "tailscale",
        "zerotier",
        "bluetooth",
        "loopback",
        "npcap",
    ];
    let l = label.to_lowercase();
    VIRTUAL.iter().any(|v| l.contains(v))
}

// ---------------------------------------------------------------- 3. safe file names

fn invisible_format(c: char) -> bool {
    matches!(c as u32, 0x110BD | 0x110CD | 0x13430..=0x1343F | 0x1BCA0..=0x1BCA3 | 0x1D173..=0x1D17A | 0xE0000..=0xE007F)
}

fn reserved(stem: &str) -> bool {
    let s: String = stem
        .chars()
        .map(|c| {
            if c == '\u{131}' {
                'I'
            } else {
                c.to_ascii_uppercase()
            }
        })
        .collect();
    if matches!(
        s.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) {
        return true;
    }
    let tail = s.strip_prefix("COM").or_else(|| s.strip_prefix("LPT"));
    matches!(tail, Some(t) if t.len() == 1 && t.as_bytes()[0].is_ascii_digit() || matches!(t, "\u{B9}" | "\u{B2}" | "\u{B3}"))
}

/// 3.1 step 3; the flag says "`file` because nothing was left".
fn normalize(s: &str) -> (String, bool) {
    let t = s.trim().trim_end_matches(['.', ' ']);
    if t.is_empty() {
        return ("file".into(), true);
    }
    let mut t = if t.starts_with('.') {
        let rest = t.trim_start_matches('.').trim();
        if rest.is_empty() {
            return ("file".into(), true);
        }
        format!("_{rest}")
    } else {
        t.to_owned()
    };
    let first = t
        .split('.')
        .next()
        .unwrap_or("")
        .trim_end_matches(['.', ' ']);
    if reserved(first) {
        t.insert(0, '_');
    }
    (t, false)
}

/// The first `n` units of `s`, one earlier at a split pair.
fn first_units(s: &str, n: usize) -> &str {
    let mut u = 0;
    for (i, c) in s.char_indices() {
        if u + c.len_utf16() > n {
            return &s[..i];
        }
        u += c.len_utf16();
    }
    s
}

fn cut_150(t: &str) -> String {
    let ext = match t.rfind('.') {
        Some(i) if i + 1 < t.len() && units(&t[i..]) <= 20 => &t[i..],
        _ => "",
    };
    format!("{}{}", first_units(t, 150 - units(ext)), ext)
}

/// 3.1 with the flag of 3.2.
fn safe_name_flag(offered: Option<&str>) -> (String, bool) {
    let s = offered.unwrap_or("").replace('\\', "/");
    let last = s.rsplit('/').next().unwrap_or("");
    let mut out = String::new();
    let mut blank = false;
    for c in last.chars() {
        let u = c as u32;
        let r = if u > 0xFFFF {
            if invisible_format(c) { '_' } else { c }
        } else if c.is_control()
            || "\"<>|:*?\\/".contains(c)
            || remove_unsafe(&c.to_string(), false, false).is_empty()
        {
            '_'
        } else if c.is_whitespace() {
            if blank {
                continue;
            }
            ' '
        } else {
            c
        };
        blank = r == ' ' && c.is_whitespace();
        out.push(r);
    }
    let (mut t, empty) = normalize(&out);
    if units(&t) > 150 {
        t = normalize(&cut_150(&t)).0;
        if units(&t) > 150 {
            t = cut_150(&t);
        }
    }
    (t, empty)
}

/// 3.1: the safe name of an offered name (null is `None`).
pub fn safe_name(offered: Option<&str>) -> String {
    safe_name_flag(offered).0
}

/// 3.2: the safe name of the one file of a text offer.
pub fn safe_text_name(offered: Option<&str>) -> String {
    let (s, empty) = safe_name_flag(offered);
    let stem = if empty {
        "Beamed text"
    } else {
        s.rsplit_once('.').map_or(s.as_str(), |(a, _)| a)
    };
    safe_name(Some(&format!("{stem}.txt")))
}

/// 3.3: a free name for `safe`; `taken` says whether a name exists (a link counts as taken), `hex` gives 8 random
/// lower-case hex digits. `linux` applies the 255-byte rule. `None`: no free name.
pub fn free_name(
    safe: &str,
    taken: &dyn Fn(&str) -> bool,
    hex: &mut dyn FnMut() -> String,
    linux: bool,
) -> Option<String> {
    let (stem, ext) = match safe.rfind('.') {
        Some(i) if i + 1 < safe.len() => safe.split_at(i),
        _ => (safe, ""),
    };
    let (stem, ext) = if linux && ext.len() > 100 {
        (safe, "")
    } else {
        (stem, ext)
    };
    let make = |mid: &str| -> String {
        if !linux {
            return format!("{stem}{mid}{ext}");
        }
        let mut s = stem;
        while s.len() + mid.len() + ext.len() > 255 {
            let mut e = s.len() - 1;
            while !s.is_char_boundary(e) {
                e -= 1;
            }
            s = &s[..e];
        }
        format!("{s}{mid}{ext}")
            .trim_end_matches(['.', ' '])
            .to_owned()
    };
    let first = make("");
    if !taken(&first) {
        return Some(first);
    }
    (1..=10000)
        .map(|n| make(&format!(" ({n})")))
        .chain((0..64).map(|_| make(&format!(" ({})", hex()))))
        .find(|n| !taken(n))
}

// ---------------------------------------------------------------- 4. the Beam conversation

pub const OFFER: u8 = 1;
pub const ANSWER: u8 = 2;
pub const DATA: u8 = 3;
pub const DONE: u8 = 4;
pub const RECEIVED: u8 = 5;
pub const CANCELLED: u8 = 6;
pub const MAX_PIECE: usize = 65_536;
pub const MAX_TOTAL: i64 = 107_374_182_400;
pub const MAX_FILES: usize = 1000;
pub const TEXT_MAX: i64 = 1_048_576;
const MAX_MESSAGE: usize = 1_048_576;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OfferFile {
    pub name: Option<String>,
    pub size: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Offer {
    pub sender: Option<String>,
    pub files: Vec<OfferFile>,
    /// As read: true only for exactly one file of at most 1 MiB (4.3).
    pub text: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OfferRefused {
    Count,
    Total,
    TooLong,
}

/// 4.3: `Sender` as new Holm writes it.
pub fn sender_name(profile: Option<&str>) -> String {
    written_name(profile, 64)
}

/// 4.3: the shown `Sender` of a LAN or code transfer.
pub fn shown_sender(sender: Option<&str>) -> String {
    read_name(sender, 64, "Someone")
}

fn offer_json(o: &Offer, enc: Encoder) -> String {
    let mut w = Writer::new(enc);
    w.begin_object();
    w.name("Sender");
    match &o.sender {
        Some(s) => w.text(s),
        None => w.null(),
    };
    w.name("Files").begin_list();
    for f in &o.files {
        w.begin_object().name("Name");
        match &f.name {
            Some(n) => w.text(n),
            None => w.null(),
        };
        w.name("Size").int(f.size).end_object();
    }
    w.end_list();
    if o.text {
        w.name("Text").boolean(true);
    }
    w.end_object();
    w.finish()
}

/// 4.3: the Offer message, kind byte included; refused before any connection when a limit is broken.
pub fn write_offer(o: &Offer) -> Result<Vec<u8>, OfferRefused> {
    if o.files.is_empty() || o.files.len() > MAX_FILES {
        return Err(OfferRefused::Count);
    }
    let mut total = 0i64;
    for f in &o.files {
        total = total
            .checked_add(f.size)
            .filter(|t| f.size >= 0 && *t <= MAX_TOTAL)
            .ok_or(OfferRefused::Total)?;
    }
    let mut json = offer_json(o, Encoder::Default);
    if json.len() > MAX_MESSAGE - 1 {
        json = offer_json(o, Encoder::Utf8);
    }
    if json.len() > MAX_MESSAGE - 1 {
        return Err(OfferRefused::TooLong);
    }
    let mut m = vec![OFFER];
    m.extend(json.as_bytes());
    Ok(m)
}

fn strict_text(n: &Node) -> Result<Option<String>, holm_base::json::Refused> {
    kind::text(n)
}

/// 4.4: the checked Offer, or `None` (close without an Answer).
pub fn read_offer(m: &[u8]) -> Option<Offer> {
    if m.len() < 2 || m[0] != OFFER {
        return None;
    }
    let node = parse(&m[1..], Source::Network).ok()?;
    if !matches!(node.value, Value::Object(_)) {
        return None;
    }
    let mut r = Record::root(&node).ok()??;
    let sender = r.get("Sender", strict_text);
    let text = r.get("Text", kind::or_null(kind::boolean));
    let entry = kind::record(|e: &mut Record| {
        let name = e.get("Name", strict_text).flatten();
        let size = e.get("Size", kind::int64).unwrap_or(0);
        OfferFile { name, size }
    });
    let files = r.get("Files", kind::list(entry));
    if !r.refused().is_empty() {
        return None;
    }
    let files: Vec<OfferFile> = files.flatten()?.into_iter().collect::<Option<_>>()?;
    if files.is_empty() || files.len() > MAX_FILES {
        return None;
    }
    let mut total = 0i64;
    for f in &files {
        if f.size < 0 || f.size > MAX_TOTAL {
            return None;
        }
        total += f.size;
        if total > MAX_TOTAL {
            return None;
        }
    }
    let text = text.flatten() == Some(true) && files.len() == 1 && files[0].size <= TEXT_MAX;
    Some(Offer {
        sender: sender.flatten(),
        files,
        text,
    })
}

/// 4.5: the sender reads an Answer: `Some(yes)`, or `None` for an error.
pub fn read_answer(m: &[u8]) -> Option<bool> {
    (m.len() == 2 && m[0] == ANSWER).then(|| m[1] == 1)
}

// ---------------------------------------------------------------- 5. the waiting list

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WaitingSend {
    pub id: String,
    pub friend_key: String,
    pub friend_name: String,
    pub paths: Vec<String>,
    pub text: bool,
    pub queued: Time,
    pub asked: Option<Time>,
    pub noted: Option<Time>,
}

/// `settings.json` fails to load (`storage.md` S3 step 6).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Damaged;

/// 0001-01-01, the default of a missing `QueuedUtc`.
pub const NEVER: Time = Time {
    ticks: 0,
    zone: Zone::Utc,
};

/// 5.1: reads `SendQueue`; `new_id` gives an id for a missing or null `Id`. The flag says an id was given (save at once).
pub fn read_queue(
    node: &Node,
    offset_at: &dyn Fn(i64) -> i32,
    new_id: &mut dyn FnMut() -> String,
) -> Result<(Vec<WaitingSend>, bool), Damaged> {
    let items = match &node.value {
        Value::Null => return Ok((Vec::new(), false)),
        Value::List(items) => items,
        _ => return Err(Damaged),
    };
    let mut out = Vec::new();
    let mut changed = false;
    for item in items {
        if item.value == Value::Null {
            continue;
        }
        let mut r = Record::root(item).map_err(|_| Damaged)?.ok_or(Damaged)?;
        let time = kind::time_date_time(offset_at);
        let id = r.get("Id", kind::text).flatten();
        let friend_key = r.get("FriendKey", kind::text).flatten().unwrap_or_default();
        let friend_name = r
            .get("FriendName", kind::text)
            .flatten()
            .unwrap_or_default();
        let paths = r
            .get("Paths", kind::list(kind::text))
            .flatten()
            .unwrap_or_default();
        let text = r.get("Text", kind::boolean).unwrap_or(false);
        let queued = r.get("QueuedUtc", &time).unwrap_or(NEVER);
        let asked = r.get("AskedUtc", kind::or_null(&time)).flatten();
        let noted = r.get("NotedUtc", kind::or_null(&time)).flatten();
        if !r.refused().is_empty() {
            return Err(Damaged);
        }
        let id = id.unwrap_or_else(|| {
            changed = true;
            new_id()
        });
        out.push(WaitingSend {
            id,
            friend_key,
            friend_name,
            paths: paths.into_iter().flatten().collect(),
            text,
            queued,
            asked,
            noted,
        });
    }
    Ok((out, changed))
}

fn utc(t: &Time) -> String {
    Time {
        ticks: t.ticks,
        zone: Zone::Utc,
    }
    .write()
}

/// 5.1: `SendQueue` as new Holm writes it (default encoder, null written). Times are stored as UTC clock times.
pub fn write_queue(q: &[WaitingSend]) -> String {
    let mut w = Writer::new(Encoder::Default);
    w.begin_list();
    for e in q {
        w.begin_object();
        w.name("Id").text(&e.id);
        w.name("FriendKey").text(&e.friend_key);
        w.name("FriendName").text(&e.friend_name);
        w.name("Paths").begin_list();
        for p in &e.paths {
            w.text(p);
        }
        w.end_list();
        w.name("Text").boolean(e.text);
        w.name("QueuedUtc").text(&utc(&e.queued));
        for (n, t) in [("AskedUtc", &e.asked), ("NotedUtc", &e.noted)] {
            w.name(n);
            match t {
                Some(t) => w.text(&utc(t)),
                None => w.null(),
            };
        }
        w.end_object();
    }
    w.end_list();
    w.finish()
}

/// `holm3.json` `Partial` (`storage.md` S8, `transfer.md` R.5, R.9, H.10): a receive or phone link that may have left
/// helper files `*.<Token>.tmp` in `Folder`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PartialEntry {
    pub folder: String,
    /// 12 lower-case hex digits.
    pub token: String,
    pub since: Time,
}

/// A new `Token`: 6 random bytes as 12 lower-case hex digits.
pub fn partial_token() -> Result<String, CryptoError> {
    Ok(random_bytes::<6>()?
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect())
}

fn is_token(t: &str) -> bool {
    t.len() == 12
        && t.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// Reads `Partial`; an entry without a folder or with a bad token is skipped (it could name no helper file).
pub fn read_partial(
    node: &Node,
    offset_at: &dyn Fn(i64) -> i32,
) -> Result<Vec<PartialEntry>, Damaged> {
    let items = match &node.value {
        Value::Null => return Ok(Vec::new()),
        Value::List(items) => items,
        _ => return Err(Damaged),
    };
    let mut out = Vec::new();
    for item in items {
        let Ok(Some(mut r)) = Record::root(item) else {
            continue;
        };
        let time = kind::time_date_time(offset_at);
        let folder = r.get("Folder", kind::text).flatten();
        let token = r.get("Token", kind::text).flatten();
        let since = r.get("Since", &time).unwrap_or(NEVER);
        if let (Some(folder), Some(token)) = (folder, token)
            && !folder.is_empty()
            && is_token(&token)
        {
            out.push(PartialEntry {
                folder,
                token,
                since,
            });
        }
    }
    Ok(out)
}

pub fn write_partial(list: &[PartialEntry]) -> String {
    let mut w = Writer::new(Encoder::Default);
    w.begin_list();
    for e in list {
        w.begin_object();
        w.name("Folder").text(&e.folder);
        w.name("Token").text(&e.token);
        w.name("Since").text(&utc(&e.since));
        w.end_object();
    }
    w.end_list();
    w.finish()
}

/// 5.2: an `Id` that may name a folder under `Later`.
pub fn later_folder_ok(id: &str) -> bool {
    is_hex32(id)
}

/// 5.2: the folders under `Later` to delete at start: exactly 32 hex digits and no entry with that `Id`.
pub fn later_unused<'a>(folders: &'a [String], q: &[WaitingSend]) -> Vec<&'a String> {
    folders
        .iter()
        .filter(|f| is_hex32(f) && !q.iter().any(|e| e.id.eq_ignore_ascii_case(f)))
        .collect()
}

// ---------------------------------------------------------------- formats-channel.md 5: the transit greeting

/// 5.1 step 3: the greeting line, LF included.
pub fn greeting(token: &[u8; 32], side: &[u8; 8]) -> Vec<u8> {
    let hex = |b: &[u8]| b.iter().map(|x| format!("{x:02x}")).collect::<String>();
    format!("please relay {} for side {}\n", hex(token), hex(side)).into_bytes()
}

/// 5.2: feeds the answer byte by byte. `Some(true)` met, `Some(false)` failed, `None` read on.
#[derive(Default)]
pub struct AnswerReader(Vec<u8>);

impl AnswerReader {
    pub fn push(&mut self, b: u8) -> Option<bool> {
        if b == b'\n' {
            return Some(self.0 == b"ok");
        }
        self.0.push(b);
        (self.0.len() >= 200).then_some(false)
    }
}

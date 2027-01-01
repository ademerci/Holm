//! Sealed notes (`formats-notes.md`): the JSON inside, writing (section 5) and reading (section 6).

use crate::code::{self, FriendCard};
use crate::{ServerCheck, cut_clusters, guid_n, is_hex32, units};
use holm_base::base64;
use holm_base::json::{Encoder, Record, Source, Writer, kind, parse};
use holm_base::text::{clean_line, clusters, is_decimal_digit, is_letter, remove_unsafe};
use holm_crypto::{CryptoError, Identity, KeyText, Suite};

/// The 22 kinds of 4.1.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Kind {
    Files,
    Added,
    Request,
    Response,
    CancelRequest,
    Removed,
    Ping,
    Here,
    #[default]
    Wave,
    Waiting,
    Profile,
    Chat,
    Stream,
    React,
    Device,
    GroupInvite,
    GroupChat,
    GroupReact,
    GroupLeave,
    ChatEdit,
    GroupChatEdit,
    VideoCall,
}

const KINDS: [(Kind, &str); 22] = [
    (Kind::Files, "files"),
    (Kind::Added, "added"),
    (Kind::Request, "request"),
    (Kind::Response, "response"),
    (Kind::CancelRequest, "cancel-request"),
    (Kind::Removed, "removed"),
    (Kind::Ping, "ping"),
    (Kind::Here, "here"),
    (Kind::Wave, "wave"),
    (Kind::Waiting, "waiting"),
    (Kind::Profile, "profile"),
    (Kind::Chat, "chat"),
    (Kind::Stream, "stream"),
    (Kind::React, "react"),
    (Kind::Device, "device"),
    (Kind::GroupInvite, "group-invite"),
    (Kind::GroupChat, "group-chat"),
    (Kind::GroupReact, "group-react"),
    (Kind::GroupLeave, "group-leave"),
    (Kind::ChatEdit, "chat-edit"),
    (Kind::GroupChatEdit, "group-chat-edit"),
    (Kind::VideoCall, "video-call"),
];

impl Kind {
    pub fn as_str(self) -> &'static str {
        KINDS
            .iter()
            .find(|(k, _)| *k == self)
            .expect("every kind")
            .1
    }
    /// Exactly as written in 4.1, case included.
    pub fn parse(s: &str) -> Option<Kind> {
        KINDS.iter().find(|(_, n)| *n == s).map(|(k, _)| *k)
    }
}

/// The five activity kinds of 4.2.
pub const ACTIVITY_KINDS: [&str; 5] = ["music", "call", "game", "timer", "stream"];

// ---------------------------------------------------------------- writing

/// The object of section 4 as written: all 25 members, `None` written as `null`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Note {
    pub k: Kind,
    pub f: String,
    pub t: i64,
    pub s: Option<String>,
    pub c: Option<String>,
    pub r: Option<String>,
    pub a: Option<bool>,
    pub u: Option<String>,
    pub o: Option<String>,
    pub p: Option<String>,
    pub m: Option<String>,
    pub i: Option<String>,
    pub y: Option<String>,
    pub v: Option<String>,
    pub w: Option<String>,
    pub z: Option<i64>,
    pub q: Option<i32>,
    pub g: Option<bool>,
    pub x: Option<String>,
    pub d: Option<String>,
    pub n: Option<String>,
    pub h: Option<bool>,
    pub j: Option<String>,
    pub b: Option<String>,
    pub e: Option<String>,
}

/// 5 item 4: a fresh replay nonce, 12 random bytes as base64url without padding.
pub fn new_j() -> Result<String, CryptoError> {
    Ok(base64::encode_url(&holm_crypto::random_bytes::<12>()?))
}

impl Note {
    /// A note of `kind` with `F`, `T`, a fresh `J` and `B` = `holm` (5 items 1 to 5).
    pub fn new(kind: Kind, f: &str, t: i64) -> Result<Note, CryptoError> {
        Ok(Note {
            k: kind,
            f: f.to_owned(),
            t,
            j: Some(new_j()?),
            b: Some("holm".to_owned()),
            ..Note::default()
        })
    }

    /// 5 item 10: the relaxed encoder, no spaces, every member in the order of 4.
    pub fn to_json(&self) -> String {
        let mut w = Writer::new(Encoder::Relaxed);
        w.begin_object();
        w.name("K").text(self.k.as_str());
        w.name("F").text(&self.f);
        w.name("T").int(self.t);
        let text = |w: &mut Writer, n: &str, v: &Option<String>| {
            w.name(n);
            match v {
                Some(s) => w.text(s),
                None => w.null(),
            };
        };
        let boolean = |w: &mut Writer, n: &str, v: Option<bool>| {
            w.name(n);
            match v {
                Some(b) => w.boolean(b),
                None => w.null(),
            };
        };
        let int = |w: &mut Writer, n: &str, v: Option<i64>| {
            w.name(n);
            match v {
                Some(i) => w.int(i),
                None => w.null(),
            };
        };
        text(&mut w, "S", &self.s);
        text(&mut w, "C", &self.c);
        text(&mut w, "R", &self.r);
        boolean(&mut w, "A", self.a);
        text(&mut w, "U", &self.u);
        text(&mut w, "O", &self.o);
        text(&mut w, "P", &self.p);
        text(&mut w, "M", &self.m);
        text(&mut w, "I", &self.i);
        text(&mut w, "Y", &self.y);
        text(&mut w, "V", &self.v);
        text(&mut w, "W", &self.w);
        int(&mut w, "Z", self.z);
        int(&mut w, "Q", self.q.map(i64::from));
        boolean(&mut w, "G", self.g);
        text(&mut w, "X", &self.x);
        text(&mut w, "D", &self.d);
        text(&mut w, "N", &self.n);
        boolean(&mut w, "H", self.h);
        text(&mut w, "J", &self.j);
        text(&mut w, "B", &self.b);
        text(&mut w, "E", &self.e);
        w.end_object();
        w.finish()
    }
}

/// Length of the outer text (section 2) around `json_len` bytes of plain JSON.
fn outer_len(json_len: usize) -> usize {
    let sealed = 28 + json_len;
    "wnf1 ".len() + 122 + 1 + (sealed * 4).div_ceil(3)
}

/// 5 item 11: a `ping`, `here` or `profile` too long for 4096 characters loses whole clusters from the end of
/// `W`, then `V` (in a profile: of `U`), without trimming again; a text left empty is `null`.
pub fn fit(note: &mut Note) {
    let fields: Vec<fn(&mut Note) -> &mut Option<String>> = match note.k {
        Kind::Ping | Kind::Here => vec![|n| &mut n.w, |n| &mut n.v],
        Kind::Profile => vec![|n| &mut n.u],
        _ => return,
    };
    for field in fields {
        while outer_len(note.to_json().len()) > 4096 {
            let Some(s) = field(note).take() else { break };
            let mut cs: Vec<&str> = clusters(&s).collect();
            cs.pop();
            let left: String = cs.concat();
            *field(note) = (!left.is_empty()).then_some(left);
        }
    }
}

/// 5 item 10 and 11: serialize (after `fit`), seal for `to` at its inbox `to_inbox`, write the outer text.
pub fn seal(
    note: &Note,
    own: &Identity,
    to: &KeyText,
    to_inbox: &str,
) -> Result<String, CryptoError> {
    let mut note = note.clone();
    fit(&mut note);
    holm_crypto::seal_note(Suite::Suite1, own, to, to_inbox, note.to_json().as_bytes())
}

/// 5 item 2: `F` from the profile name, else the computer account's name; at most 40 clusters and 40 units,
/// cut between whole clusters and trimmed again; `Friend` when nothing is left.
pub fn sender_name(profile: Option<&str>, account: &str) -> String {
    let cut = |s: &str| -> String { cut_clusters(s, |p| units(p) <= 40).trim().to_owned() };
    let name = match profile.and_then(|p| clean_line(p, 40)) {
        Some(p) => cut(&p),
        None => clean_line(account, 40).map(|a| cut(&a)).unwrap_or_default(),
    };
    if name.is_empty() {
        "Friend".to_owned()
    } else {
        name
    }
}

/// 4.2 message rule: basics 7.2 keeping line breaks, joiner allowed, trimmed; 1 to 1500 bytes, at most 40 LF.
/// `None` when the text cannot go as one message.
pub fn message(text: &str) -> Option<String> {
    let t = remove_unsafe(text, true, true);
    let t = t.trim();
    (!t.is_empty() && t.len() <= 1500 && t.matches('\n').count() <= 40).then(|| t.to_owned())
}

/// 6.5 reaction rule, also used for writing (5 item 7): the trimmed text, or `None`.
pub fn reaction(text: &str) -> Option<String> {
    let t = text.trim();
    let n = units(t);
    if n == 0 || n > 16 {
        return None;
    }
    let no_tags: String = t
        .chars()
        .filter(|c| !(0xE0000..=0xE03FF).contains(&(*c as u32)))
        .collect();
    if t.chars().any(|c| c.is_control() || c.is_whitespace())
        || remove_unsafe(&no_tags, false, true) != no_tags
    {
        return None;
    }
    if clusters(t).count() != 1 {
        return None;
    }
    let first = t.chars().next()?;
    if is_letter(first) || (n == 1 && is_decimal_digit(first)) {
        return None;
    }
    if n > 3 && "!\"#%&'()*,-./:;?@[\\]_{}".contains(first) {
        return None;
    }
    Some(t.to_owned())
}

/// Standard Base64 of UTF-8 text, for `M` (5 item 8).
pub fn b64(text: &str) -> String {
    base64::encode(text.as_bytes())
}

// ---------------------------------------------------------------- reading

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Activity {
    pub kind: String,
    pub title: String,
    pub detail: Option<String>,
    pub start: i64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Profile {
    /// `None`: the friend's name stays as it was.
    pub name: Option<String>,
    pub status: Option<String>,
    pub colour: Option<String>,
    pub picture: Option<Vec<u8>>,
}

/// What an opened note says (6.2 and 6.5). Members the kind does not use stay empty.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Body {
    pub kind: Kind,
    /// `F` after 6.2; may be empty.
    pub name: String,
    /// `T`; 0 when missing, which fails 6.4.
    pub time: i64,
    pub device: Option<String>,
    pub for_device: Option<String>,
    pub j: Option<String>,
    pub secret: Option<[u8; 16]>,
    pub card: Option<FriendCard>,
    pub request: Option<String>,
    pub accepted: Option<bool>,
    pub proof: Option<String>,
    pub activity: Option<Activity>,
    pub count: Option<i32>,
    pub profile: Option<Profile>,
    /// The message of `chat`, `group-chat` and the edits.
    pub text: Option<String>,
    /// `G` = `true`: the chat area checks the text as a GIF link (`formats-neighbours.md` 8.1).
    pub gif: bool,
    pub id: Option<String>,
    /// `C` of `chat`, `react`, `chat-edit`, kept as written.
    pub c: Option<String>,
    pub emoji: Option<String>,
    pub question: bool,
    pub group: Option<String>,
    /// The decoded text of a group list part, read by `group::read_part`.
    pub part: Option<Vec<u8>>,
}

/// An opened note: the sender's canonical key, the replay id of 6.8 and the body.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Opened {
    pub sender: KeyText,
    pub replay_id: String,
    pub body: Body,
}

/// 6.1 to 6.3 and 6.5 with the own identity; `None` is "unopened". 6.4 is `in_window`, after the blocked check.
pub fn open(own: &Identity, outer: &str, server_ok: ServerCheck) -> Option<Opened> {
    let (sender, json) = holm_crypto::open_note(Suite::Suite1, own, outer).ok()?;
    let body = read(&json, &sender, server_ok)?;
    let replay_id = holm_crypto::replay_id(outer, body.j.as_deref());
    Some(Opened {
        sender,
        replay_id,
        body,
    })
}

/// 6.2 `F`: basics 7.2 without line breaks, trimmed; over 40 units cut to 40 units and trimmed again.
fn read_name(f: &str) -> String {
    let t = remove_unsafe(f, false, true);
    let t = t.trim();
    let u: Vec<u16> = t.encode_utf16().collect();
    if u.len() <= 40 {
        return t.to_owned();
    }
    String::from_utf16_lossy(&u[..40]).trim().to_owned()
}

fn device_id(s: Option<String>) -> Option<String> {
    s.filter(|s| is_hex32(s))
}

fn message_from(m: Option<&str>) -> Option<String> {
    let bytes = base64::decode(m.filter(|m| units(m) <= 2000)?)?;
    let t = remove_unsafe(&String::from_utf8_lossy(&bytes), true, true);
    let t = t.trim();
    (!t.is_empty() && t.len() <= 1500 && t.matches('\n').count() <= 40).then(|| t.to_owned())
}

/// Reaction from `M`: `Ok(None)` for `M` null (taken away), `Err` when the note does not open.
fn reaction_from(m: Option<&str>) -> Result<Option<String>, ()> {
    let Some(m) = m else { return Ok(None) };
    if units(m) > 2000 {
        return Err(());
    }
    let bytes = base64::decode(m).ok_or(())?;
    reaction(&String::from_utf8_lossy(&bytes))
        .map(Some)
        .ok_or(())
}

fn picture_ok(p: &[u8]) -> bool {
    (9..=1500).contains(&p.len())
        && (p.starts_with(&[0xFF, 0xD8, 0xFF]) || p.starts_with(&[0x89, 0x50, 0x4E, 0x47]))
}

fn colour(o: Option<&str>) -> Option<String> {
    let o = o?;
    let hex = o.strip_prefix('#')?;
    (hex.len() == 6 && hex.bytes().all(|b| b.is_ascii_hexdigit())).then(|| o.to_ascii_uppercase())
}

/// 6.1 item 6 to 6.5 on the plain JSON of a note from `sender` (canonical). `None` is "unopened".
pub fn read(json: &[u8], sender: &KeyText, server_ok: ServerCheck) -> Option<Body> {
    let node = parse(json, Source::Network).ok()?;
    let mut r = Record::root(&node).ok()??;
    let txt = |r: &mut Record, n: &str| r.get(n, kind::text).flatten();
    let k = txt(&mut r, "K");
    let f = txt(&mut r, "F");
    let t = r.get("T", kind::int64);
    let s = txt(&mut r, "S");
    let c = txt(&mut r, "C");
    let rq = txt(&mut r, "R");
    let a = r.get("A", kind::or_null(kind::boolean)).flatten();
    let u = txt(&mut r, "U");
    let o = txt(&mut r, "O");
    let p = txt(&mut r, "P");
    let m = txt(&mut r, "M");
    let i = txt(&mut r, "I");
    let y = txt(&mut r, "Y");
    let v = txt(&mut r, "V");
    let w = txt(&mut r, "W");
    let z = r.get("Z", kind::or_null(kind::int64)).flatten();
    let q = r.get("Q", kind::or_null(kind::int32)).flatten();
    let g = r.get("G", kind::or_null(kind::boolean)).flatten();
    let x = txt(&mut r, "X");
    let d = txt(&mut r, "D");
    let n = txt(&mut r, "N");
    let h = r.get("H", kind::or_null(kind::boolean)).flatten();
    let j = txt(&mut r, "J");
    let b = txt(&mut r, "B");
    let e = txt(&mut r, "E");
    if !r.refused().is_empty() {
        return None;
    }
    // 6.3
    if b.as_deref().is_some_and(|b| b != "holm") {
        return None;
    }
    if k.as_deref() == Some("response") && c.as_deref().is_some_and(|c| !c.is_empty()) {
        return None;
    }
    if k.as_deref() == Some("device")
        && y.as_deref()
            .is_some_and(|y| y.eq_ignore_ascii_case("phone"))
    {
        return None;
    }
    let kind = Kind::parse(k.as_deref()?)?;
    let mut body = Body {
        kind,
        name: read_name(f.as_deref().unwrap_or("")),
        time: t.unwrap_or(0),
        device: device_id(d),
        for_device: device_id(n),
        j: j.filter(|j| {
            (8..=64).contains(&j.len()) && j.bytes().all(|b| (0x21..=0x7E).contains(&b))
        }),
        ..Body::default()
    };
    let guid = |s: &Option<String>| s.as_deref().filter(|s| guid_n(s)).map(str::to_owned);
    let card = |c: &Option<String>| {
        code::read(c.as_deref()?, server_ok).filter(|card| card.key == *sender)
    };
    let kept_c = |c: Option<String>| c.filter(|c| units(c) <= 200);
    match kind {
        Kind::Files | Kind::Stream | Kind::VideoCall => {
            let bytes = base64::decode(s.as_deref()?)?;
            body.secret = Some(bytes.try_into().ok()?);
        }
        Kind::Added => body.card = Some(card(&c)?),
        Kind::Request | Kind::CancelRequest => {
            body.card = Some(card(&c)?);
            body.request = Some(guid(&rq)?);
            if kind == Kind::Request {
                body.proof = x.filter(|x| {
                    x.len() == 32
                        && x.bytes()
                            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
                });
            }
        }
        Kind::Response => {
            body.request = Some(guid(&rq)?);
            body.accepted = Some(a?);
        }
        Kind::Removed | Kind::Wave | Kind::Waiting => {}
        Kind::Ping | Kind::Here => {
            body.activity = match (y.as_deref(), v.as_deref().and_then(|v| clean_line(v, 80))) {
                (Some(y), Some(title)) if ACTIVITY_KINDS.contains(&y) => Some(Activity {
                    kind: y.to_owned(),
                    title,
                    detail: w.as_deref().and_then(|w| clean_line(w, 80)),
                    start: z.unwrap_or(0).max(0),
                }),
                _ => None,
            };
            body.count = q.filter(|q| (0..=10_000).contains(q));
        }
        Kind::Profile => {
            body.profile = Some(Profile {
                name: clean_line(&body.name, 40),
                status: u.as_deref().and_then(|u| clean_line(u, 60)),
                colour: colour(o.as_deref()),
                picture: p
                    .as_deref()
                    .filter(|p| units(p) <= 2000)
                    .and_then(base64::decode)
                    .filter(|p| picture_ok(p)),
            });
        }
        Kind::Chat | Kind::ChatEdit | Kind::GroupChat | Kind::GroupChatEdit => {
            body.text = Some(message_from(m.as_deref())?);
            body.id = Some(guid(&i)?);
            if matches!(kind, Kind::GroupChat | Kind::GroupChatEdit) {
                body.group = Some(guid(&e)?);
            } else {
                body.c = kept_c(c);
            }
            body.gif = matches!(kind, Kind::Chat | Kind::GroupChat) && g == Some(true);
        }
        Kind::React | Kind::GroupReact => {
            body.id = Some(guid(&i)?);
            body.emoji = reaction_from(m.as_deref()).ok()?;
            if kind == Kind::GroupReact {
                body.group = Some(guid(&e)?);
            } else {
                body.c = kept_c(c);
            }
        }
        Kind::Device => {
            body.device.as_ref()?;
            body.question = h == Some(true);
        }
        Kind::GroupInvite => {
            body.group = Some(guid(&e)?);
            let m = m.filter(|m| units(m) <= 2136)?;
            let part = base64::decode(&m)?;
            if !(1..=1600).contains(&part.len()) {
                return None;
            }
            body.part = Some(part);
        }
        Kind::GroupLeave => body.group = Some(guid(&e)?),
    }
    Some(body)
}

// ---------------------------------------------------------------- time

/// 6.4: kept unless `now - 605,100 <= T <= now + 300`.
pub fn in_window(t: i64, now: i64) -> bool {
    (now - 605_100..=now + 300).contains(&t)
}

/// 6.6 age: the smaller of `now - T` and the relay age while `now - T` is at most 645 s; negatives count as 0.
pub fn age(now: i64, t: i64, relay_age: i64) -> i64 {
    let by_t = (now - t).max(0);
    if by_t <= 645 {
        by_t.min(relay_age.max(0))
    } else {
        by_t
    }
}

/// 6.6: the largest age a note of `kind` is acted on at, as 2.10.1 does; `None` means no limit beyond 6.4.
/// A `request` is checked by `T` and by the relay's clock, each against this number.
pub fn max_age(kind: Kind) -> Option<i64> {
    match kind {
        Kind::Ping | Kind::Here | Kind::VideoCall | Kind::Device => Some(30),
        Kind::Files => Some(45),
        Kind::Stream => Some(60),
        Kind::Waiting => Some(86_400),
        Kind::Request => Some(172_800),
        Kind::Wave => Some(120),
        _ => None,
    }
}

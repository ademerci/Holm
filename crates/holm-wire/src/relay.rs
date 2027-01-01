//! Holm's relay protocol (`formats-relay.md`): topic and note checks, the requests new Holm builds, and the
//! reader of relay lines, poll answers, refusal bodies and WebSocket messages. No sockets here: `holm-net` moves
//! the bytes and calls these on every request and frame.

use crate::{is_inbox_name, units};
use holm_base::json::{Source, Value, parse};

pub const RELAY: &str = "https://relay.holmnotch.ch";
pub const RELAY_WS: &str = "wss://relay.holmnotch.ch";
pub const NTFY: &str = "https://ntfy.sh";
/// 2.4
pub const USER_AGENT: &str = "Holm-Friends/1";
/// 2.5: a note has at most this many UTF-16 units.
pub const MAX_NOTE: usize = 4096;
/// 3.2: every request's timeout.
pub const TIMEOUT_SECS: u64 = 20;
/// 3.3: the 7 days the relay keeps notes.
pub const KEEP_SECS: i64 = 604_800;
/// 4.2: POST answers and refusal bodies read up to this many bytes.
pub const MAX_ANSWER: usize = 4096;
/// 4.2: a poll answer.
pub const MAX_POLL: usize = 262_144;
/// 4.2: a WebSocket message, and 7.3: a follow line.
pub const MAX_MESSAGE: usize = 65_536;
pub const MAX_FRAMES: usize = 32;
/// 4.2: cards taken from one poll.
pub const MAX_CARDS: usize = 32;
/// 3.2: keep-alive ping after this quiet time; pong awaited as long.
pub const PING_SECS: u64 = 30;
/// 7.2: an own server's follow connection without a line this long is dead.
pub const OWN_DEAD_SECS: u64 = 100;

/// 2.10: the relay's limits, "this many are accepted, the next is refused" (sliding windows).
pub mod limits {
    pub const BODY_CAP: usize = 8192;
    pub const NOTES_ADDRESS_TOPIC_MINUTE: u32 = 20;
    pub const KEPT_ADDRESS_INBOX_HOUR: u32 = 100;
    pub const CARDS_ADDRESS_INVITE_HOUR: u32 = 6;
    pub const LIVE_ADDRESS_INBOX_HOUR: u32 = 180;
    pub const NOTES_TOPIC_MINUTE: u32 = 60;
    pub const NOTES_ADDRESS_MINUTE: u32 = 120;
    pub const READS_ADDRESS_MINUTE: u32 = 60;
    pub const WS_OPENINGS_ADDRESS_MINUTE: u32 = 30;
    pub const REQUESTS_ADDRESS_MINUTE: u32 = 300;
    pub const NEW_TOPICS_ADDRESS_HOUR: u32 = 20;
    pub const FOLLOWERS_INBOX: u32 = 8;
}

// ---------------------------------------------------------------- checks

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TopicKind {
    /// `^wnf-[a-z2-7]{26}$`
    Inbox,
    /// `^holm-inv-[a-z2-7]{20}$`
    Invite,
}

fn base32_lower(s: &str, n: usize) -> bool {
    s.len() == n
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || (b'2'..=b'7').contains(&b))
}

/// 2.2: the kind of a relay topic, `None` for any other text.
pub fn topic_kind(topic: &str) -> Option<TopicKind> {
    if topic
        .strip_prefix("wnf-")
        .is_some_and(|r| base32_lower(r, 26))
    {
        Some(TopicKind::Inbox)
    } else if topic
        .strip_prefix("holm-inv-")
        .is_some_and(|r| base32_lower(r, 20))
    {
        Some(TopicKind::Invite)
    } else {
        None
    }
}

fn url_chars(s: &str) -> bool {
    s.bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// `[A-Za-z0-9_-]{min,}={0,2}` (exactly `min` when `exact`).
fn b64_part(s: &str, min: usize, exact: bool) -> bool {
    let body = s.trim_end_matches('=');
    let pad = s.len() - body.len();
    pad <= 2
        && url_chars(body)
        && if exact {
            body.len() == min
        } else {
            body.len() >= min
        }
}

const KEY_HEAD: &str = "MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAE";

/// 2.5: the whole body matches the note pattern of the topic kind and has at most 4096 units.
pub fn note_ok(kind: TopicKind, note: &str) -> bool {
    if units(note) > MAX_NOTE {
        return false;
    }
    match kind {
        TopicKind::Inbox => {
            let Some(rest) = note.strip_prefix("wnf1 ") else {
                return false;
            };
            let Some((key, sealed)) = rest.split_once(' ') else {
                return false;
            };
            key.strip_prefix(KEY_HEAD)
                .is_some_and(|k| b64_part(k, 86, true))
                && b64_part(sealed, 30, false)
        }
        TopicKind::Invite => note
            .strip_prefix("hinv1 ")
            .is_some_and(|s| b64_part(s, 30, false)),
    }
}

/// 2.3: `^[A-Za-z0-9_-]{32,128}$` after removing blanks at both ends.
pub fn read_token_ok(token: &str) -> bool {
    let t = token.trim();
    (32..=128).contains(&t.len()) && url_chars(t)
}

/// 2.4: the `X-Holm-Client` value for an app version (vectors V1 to V5).
pub fn client_version(app: &str) -> String {
    let core = app.split(['-', '+']).next().unwrap_or("");
    let groups: Vec<&str> = core.split('.').take(3).collect();
    let mut out = Vec::new();
    for i in 0..3 {
        let g = groups.get(i).copied().unwrap_or("0");
        if app.is_empty() || g.is_empty() || !g.bytes().all(|b| b.is_ascii_digit()) {
            return "holm/2".to_owned();
        }
        let digits = g.trim_start_matches('0');
        let n = if digits.len() > 3 {
            999
        } else {
            digits.parse().unwrap_or(0u32).min(999)
        };
        out.push(n.to_string());
    }
    if out[0] == "0" {
        return "holm/2".to_owned();
    }
    format!("holm/{}", out.join("."))
}

/// 2.4: a header value the relay would count as a fault.
pub fn header_value_ok(v: &str) -> bool {
    let l = v.to_ascii_lowercase();
    if l.contains("holynotch") || l.contains("elifox") {
        return false;
    }
    !["holmbridge", "holm-bridge", "holm_bridge", "holm bridge"]
        .iter()
        .any(|b| l.contains(b))
}

// ---------------------------------------------------------------- requests (3.1, 3.2, 7.2)

/// One request as new Holm writes it; the library adds `Host`, `Content-Length` and the WebSocket headers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    pub method: &'static str,
    /// Path and query, starting with `/`.
    pub path: String,
    pub headers: Vec<(&'static str, String)>,
    pub body: Option<String>,
}

/// 3.1: why a request is not sent. The sender shows it as an error.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refused {
    Topic,
    Note,
    Token,
    Header,
}

fn request(
    method: &'static str,
    path: String,
    version: &str,
    extra: Vec<(&'static str, String)>,
    body: Option<String>,
) -> Result<Request, Refused> {
    let mut headers = vec![
        ("User-Agent", USER_AGENT.to_owned()),
        ("X-Holm-Client", client_version(version)),
    ];
    headers.extend(extra);
    if headers.iter().any(|(_, v)| !header_value_ok(v)) {
        return Err(Refused::Header);
    }
    Ok(Request {
        method,
        path,
        headers,
        body,
    })
}

fn post_headers(live_only: bool) -> Vec<(&'static str, String)> {
    let mut h = vec![("Content-Type", "text/plain; charset=utf-8".to_owned())];
    if live_only {
        h.push(("Cache", "no".to_owned()));
    }
    h
}

/// 2.5: leave a note or an invite card at the relay. Never carries the read token.
pub fn post(topic: &str, note: &str, live_only: bool, version: &str) -> Result<Request, Refused> {
    let kind = topic_kind(topic).ok_or(Refused::Topic)?;
    if !note_ok(kind, note) {
        return Err(Refused::Note);
    }
    request(
        "POST",
        format!("/{topic}"),
        version,
        post_headers(live_only),
        Some(note.to_owned()),
    )
}

/// 2.6: poll an invite inbox; only invite inboxes are polled, without a token.
pub fn poll(invite: &str, version: &str) -> Result<Request, Refused> {
    if topic_kind(invite) != Some(TopicKind::Invite) {
        return Err(Refused::Topic);
    }
    request(
        "GET",
        format!("/{invite}/json?poll=1&since=12h"),
        version,
        vec![],
        None,
    )
}

/// 2.7: follow the own inbox over a WebSocket; the read token goes only here.
pub fn follow(inbox: &str, token: &str, since: i64, version: &str) -> Result<Request, Refused> {
    if topic_kind(inbox) != Some(TopicKind::Inbox) {
        return Err(Refused::Topic);
    }
    if !read_token_ok(token) {
        return Err(Refused::Token);
    }
    request(
        "GET",
        format!("/{inbox}/ws?since={since}"),
        version,
        vec![("X-Holm-Read-Token", token.trim().to_owned())],
        None,
    )
}

/// 7.2: a note to an own server or ntfy.sh. The topic is any inbox name of 1 to 64 characters; the note must
/// match the inbox pattern of 2.5 (so an invite card never goes there).
pub fn own_post(
    topic: &str,
    note: &str,
    live_only: bool,
    version: &str,
) -> Result<Request, Refused> {
    if !is_inbox_name(topic) {
        return Err(Refused::Topic);
    }
    if !note_ok(TopicKind::Inbox, note) {
        return Err(Refused::Note);
    }
    request(
        "POST",
        format!("/{topic}"),
        version,
        post_headers(live_only),
        Some(note.to_owned()),
    )
}

/// 7.2: follow an inbox on an own server, with `since` only when there is a catch-up point.
pub fn own_follow(topic: &str, since: Option<i64>, version: &str) -> Result<Request, Refused> {
    if !is_inbox_name(topic) {
        return Err(Refused::Topic);
    }
    let path = match since {
        Some(s) => format!("/{topic}/json?since={s}"),
        None => format!("/{topic}/json"),
    };
    request("GET", path, version, vec![], None)
}

/// 3.2: `Cache: no` for these kinds only (the kept `device` note of relay design Q2 aside).
pub fn live_only(kind: crate::note::Kind) -> bool {
    use crate::note::Kind;
    matches!(kind, Kind::Ping | Kind::Here | Kind::Device)
}

// ---------------------------------------------------------------- reading (2.8, 4.2, 4.3)

/// One line or message from the relay, read leniently (2.8).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Line {
    pub event: Option<String>,
    pub id: Option<String>,
    /// 0 when missing or not a whole number.
    pub time: i64,
    /// Only on `event` = `message`.
    pub message: Option<String>,
}

/// 2.8 on UTF-8 bytes; `None` skips the line (not an object, a JSON fault, a lone surrogate read).
pub fn read_line(bytes: &[u8]) -> Option<Line> {
    let node = parse(bytes, Source::Network).ok()?;
    let Value::Object(members) = node.value else {
        return None;
    };
    let last = |name: &str| members.iter().rev().find(|(n, _)| n.as_deref() == Ok(name));
    if members.iter().any(|(n, _)| n.is_err()) {
        return None;
    }
    // A text that is read: `Err` skips the line, a value of another type counts as missing.
    let text = |name: &str| -> Result<Option<String>, ()> {
        match last(name).map(|(_, v)| &v.value) {
            Some(Value::Text(Ok(s))) => Ok(Some(s.clone())),
            Some(Value::Text(Err(_))) => Err(()),
            _ => Ok(None),
        }
    };
    let event = text("event").ok()?;
    let id = text("id").ok()?.filter(|id| (1..=64).contains(&id.len()));
    let time = match last("time").map(|(_, v)| v) {
        Some(v) if v.value == Value::Number && !v.raw.contains(['.', 'e', 'E']) => {
            v.raw.parse().unwrap_or(0)
        }
        _ => 0,
    };
    let message = if event.as_deref() == Some("message") {
        text("message").ok()?
    } else {
        None
    };
    Some(Line {
        event,
        id,
        time,
        message,
    })
}

/// Poll lines and own-server follow lines: bad UTF-8 becomes U+FFFD first (4.2).
pub fn read_lossy_line(bytes: &[u8]) -> Option<Line> {
    read_line(String::from_utf8_lossy(bytes).as_bytes())
}

/// 4.2: the `error` text of a refusal body of at most 4 KiB that is a JSON object; `code` is not read.
pub fn refusal_text(body: &[u8]) -> Option<String> {
    if body.len() > MAX_ANSWER {
        return None;
    }
    let node = parse(body, Source::Network).ok()?;
    let Value::Object(members) = node.value else {
        return None;
    };
    match members
        .iter()
        .rev()
        .find(|(n, _)| n.as_deref() == Ok("error"))
    {
        Some((_, v)) => match &v.value {
            Value::Text(Ok(s)) => Some(s.clone()),
            _ => None,
        },
        None => None,
    }
}

/// Why a poll gave no card.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PollFail {
    /// A status that is not 2xx, with the `error` text when the body gives one.
    Status(u16, Option<String>),
    TooLarge,
    BrokenOff,
}

/// 4.2 poll: the cards, newest first. `complete` is false when the body broke off.
pub fn read_poll(
    status: u16,
    content_length: Option<u64>,
    body: &[u8],
    complete: bool,
) -> Result<Vec<String>, PollFail> {
    if !(200..300).contains(&status) {
        return Err(PollFail::Status(status, refusal_text(body)));
    }
    if content_length.is_some_and(|n| n > MAX_POLL as u64) || body.len() > MAX_POLL {
        return Err(PollFail::TooLarge);
    }
    if !complete || content_length.is_some_and(|n| (body.len() as u64) < n) {
        return Err(PollFail::BrokenOff);
    }
    let mut cards: Vec<String> = body
        .split(|&b| b == b'\n')
        .map(|l| l.strip_suffix(b"\r").unwrap_or(l))
        .filter_map(read_lossy_line)
        .filter(|l| l.event.as_deref() == Some("message"))
        .filter_map(|l| l.message)
        .filter(|m| m.starts_with("hinv1 "))
        .take(MAX_CARDS)
        .collect();
    cards.reverse();
    Ok(cards)
}

/// 4.2: the connection ends (TCP closed, no close frame) on this message.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EndConnection;

/// 4.2 WebSocket message: text only, at most 65,536 bytes and 32 frames, valid UTF-8; then read as 2.8
/// (`Ok(None)`: skipped).
pub fn ws_message(binary: bool, data: &[u8], frames: usize) -> Result<Option<Line>, EndConnection> {
    if binary
        || data.len() > MAX_MESSAGE
        || frames > MAX_FRAMES
        || std::str::from_utf8(data).is_err()
    {
        return Err(EndConnection);
    }
    Ok(read_line(data))
}

/// 4.3 step 1: `time` <= 0 counts as 0; more than 300 s after the computer's clock counts as clock + 300.
pub fn clamp(time: i64, now: i64) -> i64 {
    if time <= 0 { 0 } else { time.min(now + 300) }
}

/// A note that came through the relay (`RawNote` of `relay.md`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RawNote {
    pub relay_id: String,
    /// Age by the relay's clock, never below 0.
    pub age: i64,
    pub text: String,
}

/// 4.3 steps 2 and 3 for one connection: *relay now* is the largest clamped `time` seen.
#[derive(Clone, Debug, Default)]
pub struct Clock {
    relay_now: i64,
}

impl Clock {
    pub fn relay_now(&self) -> i64 {
        self.relay_now
    }

    /// Takes one line; gives a note for a `message` with an `id` whose text starts with `wnf1 `.
    pub fn line(&mut self, line: &Line, now: i64) -> Option<RawNote> {
        let t = clamp(line.time, now);
        self.relay_now = self.relay_now.max(t);
        if line.event.as_deref() != Some("message") {
            return None;
        }
        let text = line.message.as_ref().filter(|m| m.starts_with("wnf1 "))?;
        Some(RawNote {
            relay_id: line.id.clone()?,
            age: (self.relay_now - t).max(0),
            text: text.clone(),
        })
    }
}

fn stored_ok(stored: Option<i64>, now: i64) -> Option<i64> {
    stored.filter(|&s| s >= 1 && s <= now + 300)
}

/// 3.3: the `since` written on `/ws`, and the stored value to keep in memory (`None`: it is dropped).
pub fn relay_since(stored: Option<i64>, now: i64) -> (i64, Option<i64>) {
    match stored_ok(stored, now) {
        Some(s) => (s, Some(s)),
        None => (now - KEEP_SECS, None),
    }
}

/// 7.3: the `since` of an own server's follow: the stored `FriendsSince` when valid, else the largest clamped
/// `time` above 0 this run has received, else none.
pub fn own_since(stored: Option<i64>, now: i64, seen: Option<i64>) -> Option<i64> {
    stored_ok(stored, now).or(seen.filter(|&s| s > 0))
}

/// 7.3: splits an own server's follow body into lines of at most 64 KiB (the `\r` and `\n` not counted).
#[derive(Clone, Debug, Default)]
pub struct Lines {
    buf: Vec<u8>,
}

impl Lines {
    /// Whole lines in `bytes`; `Err` ends the connection (a line over the limit).
    pub fn push(&mut self, bytes: &[u8]) -> Result<Vec<Vec<u8>>, EndConnection> {
        let mut out = Vec::new();
        for &b in bytes {
            if b == b'\n' {
                let mut line = std::mem::take(&mut self.buf);
                if line.last() == Some(&b'\r') {
                    line.pop();
                }
                if line.len() > MAX_MESSAGE {
                    return Err(EndConnection);
                }
                out.push(line);
            } else {
                self.buf.push(b);
                // One byte over the limit may still be the `\r` before `\n`.
                if self.buf.len() > MAX_MESSAGE
                    && !(self.buf.len() == MAX_MESSAGE + 1 && b == b'\r')
                {
                    return Err(EndConnection);
                }
            }
        }
        Ok(out)
    }

    /// The body ended cleanly: bytes after the last `\n` are a line. (When it broke off, drop `self`.)
    pub fn end(self) -> Option<Vec<u8>> {
        let mut line = self.buf;
        if line.last() == Some(&b'\r') {
            line.pop();
        }
        (!line.is_empty() && line.len() <= MAX_MESSAGE).then_some(line)
    }
}

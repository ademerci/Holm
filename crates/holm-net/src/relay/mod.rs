//! The relay client of `docs/design/relay.md`: the gatekeeper (G1 to G4, C2), posting (P3, O1), invite polls (V2,
//! V3), the follower (R2 to R4, O2) and the reconnect values (R8, C1). Every relay request is built here from
//! `holm-wire`'s builders and passes one `Gate` behind one lock. The core's `Relay` area (state tables, tickets,
//! positions, the handled list) and the pacer of `holm-social` are not in this crate.
mod backoff;
mod gate;
mod http;

use std::{
    io::ErrorKind,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

pub use backoff::{IdleWatch, RetryWait, is_idle_close};
pub use gate::{Ask, Class, Gate, Kind, Outcome, Permit, Scope, reserved};
use holm_wire::relay::{self as wire, Clock, Lines, MAX_ANSWER, MAX_POLL, RawNote, Request};
use http::HttpConn;
use tungstenite::{
    Message, WebSocket,
    handshake::derive_accept_key,
    protocol::{CloseFrame, Role, WebSocketConfig, frame::coding::CloseCode as WsCode},
};

use crate::dialler::{DialError, Dialler, Service, Target};

const ANSWER: Duration = Duration::from_secs(wire::TIMEOUT_SECS);
const KEPT_IDLE: Duration = Duration::from_secs(60);
const RELAY_HOST: &str = "relay.holmnotch.ch";
const NTFY_HOST: &str = "ntfy.sh";

/// `Base` of relay contract 7.1.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Base {
    Relay,
    /// The accepted `FriendsServer` text.
    Own(String),
    Ntfy,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PostError {
    Network,
    Status(u16),
    Bug,
    Stopped,
}

/// The answers of a post or an invite poll (`Posted`/`Cards`, `Later`, `PostFailed`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Answer<T> {
    Done(T),
    /// Not before `at` (Mono ms). `scope` and `status` are set when the server's own 429 said so.
    Later {
        at: u64,
        scope: Option<Scope>,
        status: Option<u16>,
    },
    Failed(PostError),
}

/// What the follower reports while it runs (events `Opened`, `Note`, `Quiet`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FollowEvent {
    Opened { relay_now: i64 },
    Note { note: RawNote, relay_now: i64 },
    Quiet,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CloseCode {
    /// A close frame, or the close of our own `Unfollow` (1000).
    Code(u16, String),
    /// The opening was answered with this status and the refusal's `error` text.
    Refused(u16, Option<String>),
    Network(ErrorKind),
    /// The gatekeeper gave no permit; nothing was opened.
    NotYet(u64),
    /// A form check of G1 failed (our mistake); nothing was sent.
    Bug,
}

/// The event `Closed`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Closed {
    pub code: CloseCode,
    pub held_ms: u64,
    /// Set when a refusal started a pause (G3), for `RelayPauses`.
    pub pause: Option<(Scope, u64)>,
    /// The follow kind is stopped (G4): the close was a relay refusal of our request or a 1008.
    pub stopped: bool,
    /// The largest clamped `time` of any line of this connection, `open` and `keepalive` included (relay contract
    /// 4.3, 7.3); 0 without one.
    pub relay_now: i64,
}

impl Closed {
    fn code(code: CloseCode) -> Self {
        Closed {
            code,
            held_ms: 0,
            pause: None,
            stopped: false,
            relay_now: 0,
        }
    }
}

/// The follower's times (*Limits*); tests shorten them.
#[derive(Clone, Copy, Debug)]
pub struct FollowTimes {
    pub open: Duration,
    pub ping_after: Duration,
    pub pong: Duration,
    pub quiet: Duration,
    pub quiet_most: Duration,
    pub own_dead: Duration,
    /// How often the stop flag is looked at.
    pub tick: Duration,
}

impl Default for FollowTimes {
    fn default() -> Self {
        FollowTimes {
            open: ANSWER,
            ping_after: Duration::from_secs(wire::PING_SECS),
            pong: Duration::from_secs(wire::PING_SECS),
            quiet: Duration::from_secs(1),
            quiet_most: Duration::from_secs(30),
            own_dead: Duration::from_secs(wire::OWN_DEAD_SECS),
            tick: Duration::from_millis(200),
        }
    }
}

type Clock64 = Arc<dyn Fn() -> u64 + Send + Sync>;

/// The gatekeeper object of conflict 3: one lock, one kept HTTPS connection.
pub struct RelayClient {
    dialler: Arc<Dialler>,
    gate: Mutex<Gate>,
    kept: Mutex<Option<(Instant, HttpConn)>>,
    version: String,
    /// Mono ms.
    mono: Clock64,
    /// This computer's clock, Unix seconds (relay contract 4.3).
    wall: Arc<dyn Fn() -> i64 + Send + Sync>,
    /// One `error.log` line.
    log: Arc<dyn Fn(&str) + Send + Sync>,
}

fn dial_error(e: DialError) -> PostError {
    match e {
        // the sending area checks the server first
        DialError::Untrusted | DialError::NotListed => PostError::Bug,
        _ => PostError::Network,
    }
}

impl RelayClient {
    pub fn new(
        dialler: Arc<Dialler>,
        version: &str,
        mono: Clock64,
        wall: Arc<dyn Fn() -> i64 + Send + Sync>,
        log: Arc<dyn Fn(&str) + Send + Sync>,
    ) -> Self {
        RelayClient {
            dialler,
            gate: Mutex::new(Gate::new()),
            kept: Mutex::new(None),
            version: version.to_owned(),
            mono,
            wall,
            log,
        }
    }

    fn gate(&self) -> std::sync::MutexGuard<'_, Gate> {
        self.gate.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Effect `SeedGate` (times in Mono ms).
    pub fn seed(&self, sent: &[(u64, String)], pauses: &[(Scope, u64)]) {
        self.gate().seed(sent, pauses);
    }

    /// Effect `SetCutOff`.
    pub fn set_cut_off(&self, on: bool) {
        self.gate().set_cut_off(on);
    }

    /// The pauses still running, for `RelayPauses`.
    pub fn pauses(&self) -> Vec<(Scope, u64)> {
        let now = (self.mono)();
        self.gate().pauses(now)
    }

    fn target(&self, base: &Base) -> (Service, Target, String) {
        match base {
            Base::Relay => (
                Service::Relay,
                Target::host(RELAY_HOST, 443),
                RELAY_HOST.into(),
            ),
            Base::Ntfy => (
                Service::Ntfy,
                Target::host(NTFY_HOST, 443),
                NTFY_HOST.into(),
            ),
            Base::Own(text) => {
                let host = crate::dialler::server_host_port(text, None)
                    .map(|(h, p)| {
                        if p == 443 || p == 80 {
                            h
                        } else {
                            format!("{h}:{p}")
                        }
                    })
                    .unwrap_or_default();
                (Service::OwnInbox, Target::Inbox(text.clone()), host)
            }
        }
    }

    fn bug(&self, what: &str) -> PostError {
        (self.log)(&format!("relay: request refused before sending: {what}"));
        PostError::Bug
    }

    /// One request and its answer: status, `Content-Length`, the body up to `max`, whether it is complete. The relay's
    /// connection is kept for the next request (G2).
    fn exchange(
        &self,
        base: &Base,
        req: &Request,
        max: usize,
        cancel: &Arc<AtomicBool>,
    ) -> Result<(u16, Option<u64>, Vec<u8>, bool), PostError> {
        let until = Instant::now() + ANSWER;
        let (service, target, host) = self.target(base);
        let keep = *base == Base::Relay;
        let kept = if keep {
            self.kept
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .take()
                .filter(|(t, _)| t.elapsed() < KEPT_IDLE)
                .map(|(_, c)| c)
        } else {
            None
        };
        let mut c = match kept {
            Some(c) => c,
            None => HttpConn::new(
                self.dialler
                    .dial(service, &target, Some(until), cancel)
                    .map_err(dial_error)?,
            ),
        };
        c.send(&host, req, until).map_err(|_| PostError::Network)?;
        let head = c.head(until, req.method).map_err(|_| PostError::Network)?;
        let (body, complete) = c.read_body(max, until);
        if keep && complete && c.reusable() {
            let mut k = self.kept.lock().unwrap_or_else(|e| e.into_inner());
            // a second idle connection is closed (dropped)
            if k.is_none() {
                *k = Some((Instant::now(), c));
            }
        }
        Ok((head.status, head.length, body, complete))
    }

    /// Effect `Post` (P3, O1). Blocks a job thread for at most 20 s.
    pub fn post(
        &self,
        base: &Base,
        topic: &str,
        note: &str,
        live: bool,
        class: Class,
        cancel: &Arc<AtomicBool>,
    ) -> Answer<()> {
        if *base != Base::Relay {
            // O1: no gatekeeper windows, pauses or stops
            let req = match wire::own_post(topic, note, live, &self.version) {
                Ok(r) => r,
                Err(e) => return Answer::Failed(self.bug(&format!("{e:?}"))),
            };
            return match self.exchange(base, &req, MAX_ANSWER, cancel) {
                Ok((s, ..)) if (200..300).contains(&s) => Answer::Done(()),
                Ok((s, ..)) => Answer::Failed(PostError::Status(s)),
                Err(e) => Answer::Failed(e),
            };
        }
        let req = match wire::post(topic, note, live, &self.version) {
            Ok(r) => r,
            Err(e) => return Answer::Failed(self.bug(&format!("{e:?}"))),
        };
        let ask = Ask::Post { topic, live, class };
        match self.gated(ask, &req, MAX_ANSWER, cancel) {
            Answer::Done(_) => Answer::Done(()),
            Answer::Later { at, scope, status } => Answer::Later { at, scope, status },
            Answer::Failed(e) => Answer::Failed(e),
        }
    }

    /// Effect `PollInvite` (V2, V3): the cards, newest first.
    pub fn poll(&self, topic: &str, cancel: &Arc<AtomicBool>) -> Answer<Vec<String>> {
        let req = match wire::poll(topic, &self.version) {
            Ok(r) => r,
            Err(e) => return Answer::Failed(self.bug(&format!("{e:?}"))),
        };
        match self.gated(Ask::Poll { topic }, &req, MAX_POLL, cancel) {
            Answer::Done((status, length, body, complete)) => {
                match wire::read_poll(status, length, &body, complete) {
                    Ok(cards) => Answer::Done(cards),
                    Err(_) => Answer::Failed(PostError::Network),
                }
            }
            Answer::Later { at, scope, status } => Answer::Later { at, scope, status },
            Answer::Failed(e) => Answer::Failed(e),
        }
    }

    fn gated(
        &self,
        ask: Ask,
        req: &Request,
        max: usize,
        cancel: &Arc<AtomicBool>,
    ) -> Answer<(u16, Option<u64>, Vec<u8>, bool)> {
        match self.gate().permit(ask, (self.mono)()) {
            Permit::Go => {}
            Permit::Later { at, .. } => {
                return Answer::Later {
                    at,
                    scope: None,
                    status: None,
                };
            }
            Permit::Stopped => return Answer::Failed(PostError::Stopped),
            Permit::CutOff => return Answer::Failed(PostError::Network),
        }
        let (status, length, body, complete) = match self.exchange(&Base::Relay, req, max, cancel) {
            Ok(a) => a,
            Err(e) => return Answer::Failed(e),
        };
        let head = &body[..body.len().min(MAX_ANSWER)];
        match self.gate().answer(ask, Some(status), head, (self.mono)()) {
            Outcome::Posted => Answer::Done((status, length, body, complete)),
            Outcome::Later { at, scope } => Answer::Later {
                at,
                scope: Some(scope),
                status: Some(status),
            },
            Outcome::Stopped => {
                (self.log)(&format!(
                    "relay: request refused as malformed, status {status}"
                ));
                Answer::Failed(PostError::Stopped)
            }
            Outcome::Unauthorized => Answer::Failed(PostError::Status(401)),
            Outcome::Status(n) => Answer::Failed(PostError::Status(n)),
            Outcome::Network => Answer::Failed(PostError::Network),
        }
    }

    /// Effect `Follow`: runs the follower on the calling (relay) thread until it ends or `stop` is set, and
    /// gives the event `Closed`. `token` only for `Relay`; `since` is the inbox position (required on the relay).
    #[allow(clippy::too_many_arguments)]
    pub fn follow(
        &self,
        base: &Base,
        inbox: &str,
        token: Option<&str>,
        since: Option<i64>,
        stop: &Arc<AtomicBool>,
        times: &FollowTimes,
        on: &mut dyn FnMut(FollowEvent),
    ) -> Closed {
        if *base == Base::Relay {
            self.follow_relay(
                inbox,
                token.unwrap_or(""),
                since.unwrap_or(0),
                stop,
                times,
                on,
            )
        } else {
            self.follow_own(base, inbox, since, stop, times, on)
        }
    }

    fn follow_relay(
        &self,
        inbox: &str,
        token: &str,
        since: i64,
        stop: &Arc<AtomicBool>,
        times: &FollowTimes,
        on: &mut dyn FnMut(FollowEvent),
    ) -> Closed {
        let req = match wire::follow(inbox, token, since, &self.version) {
            Ok(r) => r,
            Err(e) => {
                self.bug(&format!("{e:?}"));
                return Closed::code(CloseCode::Bug);
            }
        };
        let ask = Ask::Follow { inbox };
        match self.gate().permit(ask, (self.mono)()) {
            Permit::Go => {}
            Permit::Later { at, .. } => return Closed::code(CloseCode::NotYet(at)),
            Permit::Stopped | Permit::CutOff => {
                let mut c = Closed::code(CloseCode::Refused(0, None));
                c.stopped = true;
                return c;
            }
        }
        let until = Instant::now() + times.open;
        let conn = match self.dialler.dial(
            Service::Relay,
            &Target::host(RELAY_HOST, 443),
            Some(until),
            stop,
        ) {
            Ok(c) => c,
            Err(DialError::Untrusted | DialError::NotListed) => {
                return Closed::code(CloseCode::Bug);
            }
            Err(e) => {
                return Closed::code(CloseCode::Network(e.kind().unwrap_or(ErrorKind::Other)));
            }
        };
        // The opening handshake by hand, so a refusal's body is read like any other answer (2.9).
        let key = tungstenite::handshake::client::generate_key();
        let mut up = req.clone();
        up.headers.extend([
            ("Connection", "Upgrade".to_owned()),
            ("Upgrade", "websocket".to_owned()),
            ("Sec-WebSocket-Version", "13".to_owned()),
            ("Sec-WebSocket-Key", key.clone()),
        ]);
        let mut c = HttpConn::new(conn);
        let head = match c
            .send(RELAY_HOST, &up, until)
            .and_then(|_| c.head_only(until))
        {
            Ok(h) => h,
            Err(e) => return Closed::code(CloseCode::Network(e.kind())),
        };
        if head.status != 101 {
            c.head_body(&head, "GET");
            let (body, _) = c.read_body(MAX_ANSWER, until);
            let text = wire::refusal_text(&body);
            let mut closed = Closed::code(CloseCode::Refused(head.status, text));
            match self
                .gate()
                .answer(ask, Some(head.status), &body, (self.mono)())
            {
                Outcome::Later { at, scope } => closed.pause = Some((scope, at)),
                Outcome::Stopped => closed.stopped = true,
                _ => {}
            }
            return closed;
        }
        if head.accept.as_deref() != Some(derive_accept_key(key.as_bytes()).as_str()) {
            return Closed::code(CloseCode::Network(ErrorKind::InvalidData));
        }
        let config = WebSocketConfig::default()
            .max_message_size(Some(wire::MAX_MESSAGE))
            .max_frame_size(Some(wire::MAX_MESSAGE));
        let (conn, rest) = c.into_parts();
        let mut ws = WebSocket::from_partially_read(conn, rest, Role::Client, Some(config));
        self.gate().answer(ask, Some(101), b"", (self.mono)());
        let opened = Instant::now();
        let _ = ws.get_ref().set_read_timeout(Some(times.tick));
        let mut clock = Clock::default();
        let mut last = Instant::now();
        let mut ping: Option<Instant> = None;
        let mut was_open = false;
        let mut quiet_sent = false;
        let end = |code: CloseCode, opened: Instant, clock: &Clock| Closed {
            code,
            held_ms: opened.elapsed().as_millis() as u64,
            pause: None,
            stopped: false,
            relay_now: clock.relay_now(),
        };
        loop {
            if stop.load(Ordering::Relaxed) {
                // Unfollow: close 1000, then the TCP connection without waiting for the echo
                let _ = ws.close(Some(CloseFrame {
                    code: WsCode::Normal,
                    reason: "".into(),
                }));
                let _ = ws.flush();
                if let Ok(c) = ws.get_ref().closer() {
                    c.close();
                }
                return end(CloseCode::Code(1000, String::new()), opened, &clock);
            }
            match ws.read() {
                Ok(msg) => {
                    last = Instant::now();
                    ping = None;
                    match msg {
                        Message::Text(t) => match wire::ws_message(false, t.as_bytes(), 1) {
                            Err(_) => {
                                return end(
                                    CloseCode::Network(ErrorKind::InvalidData),
                                    opened,
                                    &clock,
                                );
                            }
                            Ok(None) => {}
                            Ok(Some(line)) => {
                                let note = clock.line(&line, (self.wall)());
                                if line.event.as_deref() == Some("open") && !was_open {
                                    was_open = true;
                                    on(FollowEvent::Opened {
                                        relay_now: clock.relay_now(),
                                    });
                                }
                                if let Some(note) = note {
                                    on(FollowEvent::Note {
                                        note,
                                        relay_now: clock.relay_now(),
                                    });
                                }
                            }
                        },
                        Message::Binary(_) => {
                            return end(CloseCode::Network(ErrorKind::InvalidData), opened, &clock);
                        }
                        Message::Close(f) => {
                            let _ = ws.flush();
                            let (code, reason) = f
                                .map(|f| (u16::from(f.code), f.reason.as_str().to_owned()))
                                .unwrap_or((1005, String::new()));
                            let mut c = end(CloseCode::Code(code, reason), opened, &clock);
                            c.stopped = code == 1008;
                            return c;
                        }
                        _ => {
                            let _ = ws.flush(); // sends the pong a ping asked for
                        }
                    }
                }
                Err(tungstenite::Error::Io(e))
                    if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {}
                Err(tungstenite::Error::Io(e)) => {
                    return end(CloseCode::Network(e.kind()), opened, &clock);
                }
                Err(tungstenite::Error::ConnectionClosed | tungstenite::Error::AlreadyClosed) => {
                    return end(
                        CloseCode::Network(ErrorKind::ConnectionAborted),
                        opened,
                        &clock,
                    );
                }
                Err(_) => return end(CloseCode::Network(ErrorKind::InvalidData), opened, &clock),
            }
            // R4: one second quiet after `open`, or 30 s at the latest
            if was_open
                && !quiet_sent
                && (last.elapsed() >= times.quiet || opened.elapsed() >= times.quiet_most)
            {
                quiet_sent = true;
                on(FollowEvent::Quiet);
            }
            // R3: ping after 30 s without a message; no pong in 30 s ends it
            match ping {
                Some(p) if p.elapsed() >= times.pong => {
                    return end(CloseCode::Network(ErrorKind::TimedOut), opened, &clock);
                }
                None if last.elapsed() >= times.ping_after => {
                    if ws.send(Message::Ping(Default::default())).is_err() {
                        return end(CloseCode::Network(ErrorKind::BrokenPipe), opened, &clock);
                    }
                    ping = Some(Instant::now());
                }
                _ => {}
            }
        }
    }

    /// O2: an own server's (or ntfy.sh's) follow: one JSON line per message; no line for 100 s is a lost
    /// connection. Every answer that is not 2xx is a lost connection too.
    fn follow_own(
        &self,
        base: &Base,
        topic: &str,
        since: Option<i64>,
        stop: &Arc<AtomicBool>,
        times: &FollowTimes,
        on: &mut dyn FnMut(FollowEvent),
    ) -> Closed {
        let req = match wire::own_follow(topic, since, &self.version) {
            Ok(r) => r,
            Err(e) => {
                self.bug(&format!("{e:?}"));
                return Closed::code(CloseCode::Bug);
            }
        };
        let until = Instant::now() + times.open;
        let (service, target, host) = self.target(base);
        let conn = match self.dialler.dial(service, &target, Some(until), stop) {
            Ok(c) => c,
            Err(DialError::Untrusted | DialError::NotListed) => {
                return Closed::code(CloseCode::Bug);
            }
            Err(e) => {
                return Closed::code(CloseCode::Network(e.kind().unwrap_or(ErrorKind::Other)));
            }
        };
        let mut c = HttpConn::new(conn);
        let head = match c
            .send(&host, &req, until)
            .and_then(|_| c.head(until, "GET"))
        {
            Ok(h) => h,
            Err(e) => return Closed::code(CloseCode::Network(e.kind())),
        };
        if !(200..300).contains(&head.status) {
            return Closed::code(CloseCode::Refused(head.status, None));
        }
        let opened = Instant::now();
        on(FollowEvent::Opened { relay_now: 0 });
        let mut clock = Clock::default();
        let mut lines = Lines::default();
        let mut last = Instant::now();
        let mut quiet_sent = false;
        let end = |code, clock: &Clock| Closed {
            code,
            held_ms: opened.elapsed().as_millis() as u64,
            pause: None,
            stopped: false,
            relay_now: clock.relay_now(),
        };
        let handle = |bytes: &[u8], clock: &mut Clock, on: &mut dyn FnMut(FollowEvent)| {
            if let Some(line) = wire::read_lossy_line(bytes)
                && let Some(note) = clock.line(&line, (self.wall)())
            {
                on(FollowEvent::Note {
                    note,
                    relay_now: clock.relay_now(),
                });
            }
        };
        loop {
            if stop.load(Ordering::Relaxed) {
                if let Ok(cl) = c.conn.closer() {
                    cl.close();
                }
                return end(CloseCode::Code(1000, String::new()), &clock);
            }
            let mut buf = Vec::new();
            match c.body(&mut buf, Instant::now() + times.tick) {
                Ok(0) => {
                    if let Some(l) = std::mem::take(&mut lines).end() {
                        handle(&l, &mut clock, on);
                    }
                    return end(CloseCode::Network(ErrorKind::UnexpectedEof), &clock);
                }
                Ok(_) => match lines.push(&buf) {
                    Ok(ls) => {
                        if !ls.is_empty() {
                            last = Instant::now();
                        }
                        for l in ls {
                            handle(&l, &mut clock, on);
                        }
                    }
                    Err(_) => return end(CloseCode::Network(ErrorKind::InvalidData), &clock),
                },
                Err(e) if e.kind() == ErrorKind::TimedOut => {}
                Err(e) => return end(CloseCode::Network(e.kind()), &clock),
            }
            if !quiet_sent
                && (last.elapsed() >= times.quiet || opened.elapsed() >= times.quiet_most)
            {
                quiet_sent = true;
                on(FollowEvent::Quiet);
            }
            if last.elapsed() >= times.own_dead {
                return end(CloseCode::Network(ErrorKind::TimedOut), &clock);
            }
        }
    }

    pub fn version(&self) -> &str {
        &self.version
    }
}

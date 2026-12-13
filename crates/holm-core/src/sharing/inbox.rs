use std::future::Future;
use std::io;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use aws_lc_rs::digest;
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use rand::Rng;
use rustls::RootCertStore;
use rustls::pki_types::ServerName;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio_rustls::TlsConnector;
use url::{Host, Url};

use crate::security::{SafeDnsResolver, SecurityGuards};
use crate::settings::Friend;

use super::{CancelToken, SharingError};
use super::friend_invite::FriendInvite;
use super::friends::{FriendIdentity, FriendNotes, InboxEndpoints};
use super::peer_guard::SharingGuards;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InboxEvent {
    pub is_message: bool,
    pub time: i64,
    pub id: Option<String>,
    pub text: Option<String>,
}

pub type NoteReceivedFn =
    Arc<dyn Fn(String, i64, String) -> Pin<Box<dyn Future<Output = ()> + Send>> + Send + Sync>;
pub type TimeHandledFn = Arc<dyn Fn(i64) + Send + Sync>;
pub type ConnectedFn = Arc<dyn Fn() + Send + Sync>;
pub type LogFn = Arc<dyn Fn(&str) + Send + Sync>;

struct InboxEvents {
    received: NoteReceivedFn,
    handled: TimeHandledFn,
    server_now: i64,
    last_was_message: bool,
}

impl InboxEvents {
    fn new(received: NoteReceivedFn, handled: TimeHandledFn) -> Self {
        Self {
            received,
            handled,
            server_now: 0,
            last_was_message: false,
        }
    }

    async fn line_async(&mut self, line: &str) -> Option<i64> {
        self.last_was_message = false;
        if line.is_empty() {
            return None;
        }
        let ev = FriendInbox::try_parse_event(line)?;
        // A server time far in the future can't move the catch-up point past notes that are still to come.
        let max_allowed_time = jiff::Timestamp::now()
            .as_second()
            .saturating_add(FriendNotes::MAX_CLOCK_SKEW_SECONDS);
        let clamped_time = if ev.time <= 0 { 0 } else { ev.time.min(max_allowed_time) };
        self.server_now = self.server_now.max(clamped_time);
        if !ev.is_message {
            return Some(clamped_time);
        }
        let Some(id) = ev.id else {
            return Some(clamped_time);
        };
        self.last_was_message = true;
        if let Some(text) = ev.text
            && text.starts_with(FriendNotes::PREFIX)
        {
            let age = self.server_now.saturating_sub(clamped_time).max(0);
            (self.received)(id, age, text).await;
        }
        (self.handled)(clamped_time);
        Some(clamped_time)
    }
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct RelayWsConfig {
    pub connect_timeout: Duration,
    pub keepalive_interval: Duration,
    pub keepalive_timeout: Duration,
    pub min_backoff: Duration,
    pub max_backoff: Duration,
}

impl Default for RelayWsConfig {
    fn default() -> Self {
        Self {
            connect_timeout: FriendInbox::WS_CONNECT_TIMEOUT,
            keepalive_interval: FriendInbox::WS_KEEPALIVE_INTERVAL,
            keepalive_timeout: FriendInbox::WS_KEEPALIVE_TIMEOUT,
            min_backoff: FriendInbox::MIN_BACKOFF,
            max_backoff: FriendInbox::MAX_BACKOFF,
        }
    }
}

/// Leaving notes in a friend's inbox and following our own over HTTP NDJSON (ntfy) and WebSocket (Holm relay).
pub struct FriendInbox;

impl FriendInbox {
    pub const USER_AGENT: &'static str = "Holm-Friends/1";
    pub const POST_TIMEOUT: Duration = Duration::from_secs(20);
    pub const IDLE_LINE_TIMEOUT: Duration = Duration::from_secs(100);
    pub const WS_CONNECT_TIMEOUT: Duration = Duration::from_secs(20);
    pub const WS_KEEPALIVE_INTERVAL: Duration = Duration::from_secs(30);
    pub const WS_KEEPALIVE_TIMEOUT: Duration = Duration::from_secs(30);
    pub const WS_MAX_MESSAGE_BYTES: usize = 64 * 1024;
    pub const MIN_BACKOFF: Duration = Duration::from_secs(2);
    pub const MAX_BACKOFF: Duration = Duration::from_secs(120);
    pub const MAX_POLL_BYTES: usize = 256 * 1024;
    pub const MAX_INVITE_CARDS: usize = 32;
    pub const MAX_WS_FRAGMENTS: usize = 32;

    const MAX_LINE_BYTES: usize = 64 * 1024;
    const MAX_WS_HEAD_BYTES: usize = 16 * 1024;
    const WS_GUID: &'static str = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11";

    pub fn try_parse_event(line: &str) -> Option<InboxEvent> {
        let val: serde_json::Value = serde_json::from_str(line).ok()?;
        let obj = val.as_object()?;
        let time = obj.get("time").and_then(|v| v.as_i64()).unwrap_or(0);
        let is_message = obj
            .get("event")
            .and_then(|v| v.as_str())
            .is_some_and(|e| e == "message");
        let id = obj.get("id").and_then(|v| v.as_str()).map(str::to_string);
        let text = obj
            .get("message")
            .and_then(|v| v.as_str())
            .map(str::to_string);
        Some(InboxEvent {
            is_message,
            time,
            id,
            text,
        })
    }

    fn build_http_client(allow_loopback: bool) -> Result<reqwest::Client, SharingError> {
        crate::ensure_rustls_provider();
        let mut default_headers = reqwest::header::HeaderMap::new();
        default_headers.insert(
            reqwest::header::HeaderName::from_static("x-holm-client"),
            reqwest::header::HeaderValue::from_static(FriendIdentity::CLIENT_HEADER_VALUE),
        );
        reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .dns_resolver(Arc::new(SafeDnsResolver::with_loopback_allowed(
                allow_loopback,
            )))
            .user_agent(Self::USER_AGENT)
            .default_headers(default_headers)
            .build()
            .map_err(|e| SharingError::Io(io::Error::other(e.to_string())))
    }

    fn inbox_url(
        server: Option<&str>,
        topic: &str,
        endpoints: &InboxEndpoints,
        allow_loopback: bool,
    ) -> Result<(String, String), SharingError> {
        if !SharingGuards::is_valid_topic(Some(topic)) {
            return Err(SharingError::Io(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Invalid inbox topic.",
            )));
        }
        let normalized = endpoints.normalize_server(server);
        if FriendIdentity::is_blocked_server(Some(&normalized)) {
            return Err(SharingError::Io(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "Refused blocked server URL.",
            )));
        }
        if !SharingGuards::is_safe_inbox_server_uri(Some(&normalized), allow_loopback) {
            return Err(SharingError::Io(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "Refused unsafe inbox server URL.",
            )));
        }
        let host = Url::parse(&normalized)
            .ok()
            .and_then(|u| u.host_str().map(str::to_string))
            .unwrap_or_else(|| "the server".to_string());
        let escaped = escape_path_segment(topic);
        Ok((format!("{normalized}/{escaped}"), host))
    }

    /// Leaves a note in a friend's inbox. Fallback from Holm's relay to unauthenticated ntfy.sh is disabled by
    /// default (opt-in via `allow_legacy_fallback`) so relay security controls cannot be bypassed and metadata
    /// is never silently leaked to a public third-party topic. `keep` false is for presence notes.
    pub async fn post_async(
        to: &Friend,
        note: &str,
        keep: bool,
        allow_legacy_fallback: bool,
        endpoints: &InboxEndpoints,
        allow_loopback: bool,
        cancel: &CancelToken,
    ) -> Result<(), SharingError> {
        match Self::post_to_async(
            to.server.as_deref(),
            &to.topic,
            note,
            keep,
            endpoints,
            allow_loopback,
            cancel,
        )
        .await
        {
            Ok(()) => Ok(()),
            Err(SharingError::Io(_))
                if allow_legacy_fallback
                    && endpoints.is_relay(to.server.as_deref())
                    && !cancel.is_cancelled() =>
            {
                Self::post_to_async(
                    Some(&endpoints.default_server),
                    &to.topic,
                    note,
                    keep,
                    endpoints,
                    allow_loopback,
                    cancel,
                )
                .await
            }
            Err(e) => Err(e),
        }
    }

    async fn post_to_async(
        server: Option<&str>,
        topic: &str,
        note: &str,
        keep: bool,
        endpoints: &InboxEndpoints,
        allow_loopback: bool,
        cancel: &CancelToken,
    ) -> Result<(), SharingError> {
        if cancel.is_cancelled() {
            return Err(SharingError::Cancelled);
        }
        let (url, host) = Self::inbox_url(server, topic, endpoints, allow_loopback)?;
        let client = Self::build_http_client(allow_loopback)?;
        let mut req = client
            .post(&url)
            .header("Content-Type", "text/plain; charset=utf-8")
            .body(note.to_owned());
        if !keep {
            req = req.header("Cache", "no");
        }

        let resp = tokio::select! {
            _ = cancel.cancelled() => return Err(SharingError::Cancelled),
            _ = tokio::time::sleep(Self::POST_TIMEOUT) => {
                return Err(SharingError::Io(io::Error::new(
                    io::ErrorKind::TimedOut,
                    format!("Couldn't reach {host}"),
                )));
            }
            res = req.send() => {
                res.map_err(|e| SharingError::Io(io::Error::other(format!("Couldn't reach {host}: {e}"))))?
            }
        };

        let status = resp.status();
        if !status.is_success() {
            return Err(SharingError::Io(io::Error::other(format!(
                "{host} refused the note ({})",
                status.as_u16()
            ))));
        }
        Ok(())
    }

    pub async fn publish_invite_async(
        topic: &str,
        card: &str,
        endpoints: &InboxEndpoints,
        allow_loopback: bool,
        cancel: &CancelToken,
    ) -> Result<(), SharingError> {
        Self::post_to_async(
            Some(&endpoints.relay_server),
            topic,
            card,
            true,
            endpoints,
            allow_loopback,
            cancel,
        )
        .await
    }

    pub async fn fetch_invite_async(
        topic: &str,
        allow_legacy_ntfy: bool,
        endpoints: &InboxEndpoints,
        allow_loopback: bool,
        cancel: &CancelToken,
    ) -> Result<Vec<String>, SharingError> {
        if !allow_legacy_ntfy {
            let mut relay_cards = Self::fetch_invite_from_async(
                &endpoints.relay_server,
                topic,
                endpoints,
                allow_loopback,
                cancel,
            )
            .await?;
            relay_cards.reverse();
            return Ok(relay_cards);
        }

        let (relay_res, legacy_res) = tokio::join!(
            Self::fetch_invite_from_async(
                &endpoints.relay_server,
                topic,
                endpoints,
                allow_loopback,
                cancel,
            ),
            Self::fetch_invite_from_async(
                &endpoints.default_server,
                topic,
                endpoints,
                allow_loopback,
                cancel,
            )
        );

        let mut cards = Vec::new();
        match (relay_res, legacy_res) {
            (Err(relay_err), Err(_)) => return Err(relay_err),
            (relay_ok, legacy_ok) => {
                if let Ok(legacy) = legacy_ok {
                    cards.extend(legacy);
                }
                if let Ok(relay) = relay_ok {
                    cards.extend(relay);
                }
            }
        }
        cards.reverse();
        Ok(cards)
    }

    async fn fetch_invite_from_async(
        server: &str,
        topic: &str,
        endpoints: &InboxEndpoints,
        allow_loopback: bool,
        cancel: &CancelToken,
    ) -> Result<Vec<String>, SharingError> {
        if cancel.is_cancelled() {
            return Err(SharingError::Cancelled);
        }
        let (base_url, host) = Self::inbox_url(Some(server), topic, endpoints, allow_loopback)?;
        let url = format!("{base_url}/json?poll=1&since=12h");
        let client = Self::build_http_client(allow_loopback)?;

        let body = tokio::select! {
            _ = cancel.cancelled() => return Err(SharingError::Cancelled),
            _ = tokio::time::sleep(Self::POST_TIMEOUT) => {
                return Err(SharingError::Io(io::Error::new(
                    io::ErrorKind::TimedOut,
                    format!("Couldn't reach {host}"),
                )));
            }
            res = async {
                let mut resp = client
                    .get(&url)
                    .send()
                    .await
                    .map_err(|e| SharingError::Io(io::Error::other(format!("Couldn't reach {host}: {e}"))))?;
                let status = resp.status();
                if !status.is_success() {
                    return Err(SharingError::Io(io::Error::other(format!(
                        "{host} answered {}",
                        status.as_u16()
                    ))));
                }
                let mut buf = Vec::new();
                while let Some(chunk) = resp
                    .chunk()
                    .await
                    .map_err(|e| SharingError::Io(io::Error::other(format!("Couldn't reach {host}: {e}"))))?
                {
                    if buf.len().saturating_add(chunk.len()) > Self::MAX_POLL_BYTES {
                        return Err(SharingError::Io(io::Error::new(
                            io::ErrorKind::InvalidData,
                            "Invite poll response too large",
                        )));
                    }
                    buf.extend_from_slice(&chunk);
                }
                Ok(String::from_utf8_lossy(&buf).into_owned())
            } => res?,
        };

        let mut cards = Vec::new();
        for line in body.split('\n') {
            let trimmed = line.trim_end_matches('\r');
            if let Some(ev) = Self::try_parse_event(trimmed)
                && ev.is_message
                && let Some(text) = ev.text
                && text.starts_with(FriendInvite::PREFIX)
            {
                cards.push(text);
                if cards.len() >= Self::MAX_INVITE_CARDS {
                    break;
                }
            }
        }
        Ok(cards)
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn follow_async(
        server: Option<String>,
        topic: String,
        mut since: Option<i64>,
        endpoints: InboxEndpoints,
        allow_loopback: bool,
        received: NoteReceivedFn,
        handled: TimeHandledFn,
        log: Option<LogFn>,
        cancel: CancelToken,
    ) {
        let mut delay = Self::MIN_BACKOFF;
        while !cancel.is_cancelled() {
            let res: Result<(), SharingError> = async {
                let (base_url, host) = Self::inbox_url(
                    server.as_deref(),
                    &topic,
                    &endpoints,
                    allow_loopback,
                )?;
                let url = match since {
                    Some(s) => format!("{base_url}/json?since={s}"),
                    None => format!("{base_url}/json"),
                };
                let client = Self::build_http_client(allow_loopback)?;
                let mut resp = tokio::select! {
                    _ = cancel.cancelled() => return Err(SharingError::Cancelled),
                    _ = tokio::time::sleep(Self::POST_TIMEOUT) => {
                        return Err(SharingError::Io(io::Error::new(
                            io::ErrorKind::TimedOut,
                            format!("Couldn't reach {host}"),
                        )));
                    }
                    res = client.get(&url).send() => {
                        res.map_err(|e| SharingError::Io(io::Error::other(e.to_string())))?
                    }
                };
                let status = resp.status();
                if !status.is_success() {
                    return Err(SharingError::Io(io::Error::other(format!(
                        "{host} answered {}",
                        status.as_u16()
                    ))));
                }
                if let Some(ref log_fn) = log {
                    log_fn(&format!("Friends inbox connected: {host}"));
                }
                delay = Self::MIN_BACKOFF;

                let mut events = InboxEvents::new(Arc::clone(&received), Arc::clone(&handled));
                let mut line_buf: Vec<u8> = Vec::new();
                loop {
                    let chunk_opt = tokio::select! {
                        _ = cancel.cancelled() => return Err(SharingError::Cancelled),
                        _ = tokio::time::sleep(Self::IDLE_LINE_TIMEOUT) => break,
                        res = resp.chunk() => {
                            res.map_err(|e| SharingError::Io(io::Error::other(e.to_string())))?
                        }
                    };
                    let Some(chunk) = chunk_opt else {
                        break;
                    };
                    for &b in chunk.as_ref() {
                        if b == b'\n' {
                            let line = String::from_utf8_lossy(&line_buf)
                                .trim_end_matches('\r')
                                .to_string();
                            line_buf.clear();
                            if let Some(time) = events.line_async(&line).await
                                && time > 0
                            {
                                since = Some(time);
                            }
                        } else {
                            if line_buf.len() >= Self::MAX_LINE_BYTES {
                                return Err(SharingError::Io(io::Error::new(
                                    io::ErrorKind::InvalidData,
                                    "Inbox line too large",
                                )));
                            }
                            line_buf.push(b);
                        }
                    }
                }
                Ok(())
            }
            .await;

            if cancel.is_cancelled() {
                return;
            }
            if let Err(err) = res
                && !matches!(err, SharingError::Cancelled)
                && let Some(ref log_fn) = log
            {
                let host = Url::parse(&endpoints.normalize_server(server.as_deref()))
                    .ok()
                    .and_then(|u| u.host_str().map(str::to_string))
                    .unwrap_or_else(|| "the server".to_string());
                log_fn(&format!("Friends inbox ({host}): {err}"));
            }

            tokio::select! {
                _ = cancel.cancelled() => return,
                _ = tokio::time::sleep(delay) => {}
            }
            delay = (delay * 2).min(Self::MAX_BACKOFF);
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn follow_relay_async(
        topic: String,
        since: Option<i64>,
        read_token: Option<String>,
        endpoints: InboxEndpoints,
        allow_loopback: bool,
        received: NoteReceivedFn,
        handled: TimeHandledFn,
        connected: Option<ConnectedFn>,
        log: Option<LogFn>,
        cancel: CancelToken,
    ) {
        Self::follow_relay_with_config(
            topic,
            since,
            read_token,
            endpoints,
            allow_loopback,
            RelayWsConfig::default(),
            received,
            handled,
            connected,
            log,
            cancel,
        )
        .await;
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) async fn follow_relay_with_config(
        topic: String,
        mut since: Option<i64>,
        read_token: Option<String>,
        endpoints: InboxEndpoints,
        allow_loopback: bool,
        cfg: RelayWsConfig,
        received: NoteReceivedFn,
        handled: TimeHandledFn,
        connected: Option<ConnectedFn>,
        log: Option<LogFn>,
        cancel: CancelToken,
    ) {
        let mut delay = cfg.min_backoff;
        while !cancel.is_cancelled() {
            let res: Result<(), SharingError> = async {
                let relay_norm = endpoints.normalize_server(Some(&endpoints.relay_server));
                if FriendIdentity::is_blocked_server(Some(&relay_norm)) {
                    return Err(SharingError::Io(io::Error::new(
                        io::ErrorKind::PermissionDenied,
                        "Refused blocked relay server URL.",
                    )));
                }
                if !SecurityGuards::is_safe_public_https_uri_with_loopback(
                    Some(&relay_norm),
                    allow_loopback,
                ) {
                    return Err(SharingError::Io(io::Error::new(
                        io::ErrorKind::PermissionDenied,
                        "Refused unsafe relay server URL.",
                    )));
                }
                let uri = Url::parse(&relay_norm).map_err(|_| {
                    SharingError::Io(io::Error::new(
                        io::ErrorKind::InvalidInput,
                        "Invalid relay URL.",
                    ))
                })?;
                let use_tls = uri.scheme() == "https";
                let port = uri.port_or_known_default().ok_or_else(|| {
                    SharingError::Io(io::Error::new(
                        io::ErrorKind::InvalidInput,
                        "Missing relay port.",
                    ))
                })?;
                let host_str = uri
                    .host_str()
                    .ok_or_else(|| {
                        SharingError::Io(io::Error::new(
                            io::ErrorKind::InvalidInput,
                            "Missing relay host.",
                        ))
                    })?
                    .to_string();
                let connect_host = match uri.host() {
                    Some(Host::Ipv6(v6)) => v6.to_string(),
                    _ => host_str.clone(),
                };
                let host_header = if (use_tls && port == 443) || (!use_tls && port == 80) {
                    host_str.clone()
                } else {
                    format!("{host_str}:{port}")
                };

                let base_path = uri.path().trim_end_matches('/');
                let escaped_topic = escape_path_segment(&topic);
                let ws_path = match since {
                    Some(s) => format!("{base_path}/{escaped_topic}/ws?since={s}"),
                    None => format!("{base_path}/{escaped_topic}/ws"),
                };

                let mut stream = tokio::select! {
                    _ = cancel.cancelled() => return Err(SharingError::Cancelled),
                    _ = tokio::time::sleep(cfg.connect_timeout) => {
                        return Err(SharingError::Io(io::Error::new(
                            io::ErrorKind::TimedOut,
                            "WebSocket connect timed out",
                        )));
                    }
                    res = ws_connect_and_upgrade(
                        &connect_host,
                        &connect_host,
                        port,
                        use_tls,
                        allow_loopback,
                        &host_header,
                        &ws_path,
                        read_token.as_deref(),
                    ) => res?,
                };

                if let Some(ref log_fn) = log {
                    log_fn(&format!("Friends inbox connected: {host_str}"));
                }
                delay = cfg.min_backoff;
                if let Some(ref conn_fn) = connected {
                    conn_fn();
                }

                let mut events = InboxEvents::new(Arc::clone(&received), Arc::clone(&handled));
                let mut ping_interval = tokio::time::interval(cfg.keepalive_interval);
                ping_interval.tick().await;
                let mut awaiting_pong_since: Option<tokio::time::Instant> = None;
                let mut assembled: Vec<u8> = Vec::new();
                let mut fragments = 0usize;

                loop {
                    let pong_sleep = async {
                        if let Some(sent_at) = awaiting_pong_since {
                            tokio::time::sleep_until(sent_at + cfg.keepalive_timeout).await;
                        } else {
                            std::future::pending::<()>().await;
                        }
                    };

                    tokio::select! {
                        _ = cancel.cancelled() => return Err(SharingError::Cancelled),
                        _ = pong_sleep => {
                            return Err(SharingError::Io(io::Error::new(
                                io::ErrorKind::TimedOut,
                                "WebSocket pong timed out",
                            )));
                        }
                        _ = ping_interval.tick() => {
                            if awaiting_pong_since.is_some() {
                                return Err(SharingError::Io(io::Error::new(
                                    io::ErrorKind::TimedOut,
                                    "WebSocket pong timed out",
                                )));
                            }
                            stream.write_frame(0x9, &[]).await?;
                            awaiting_pong_since = Some(tokio::time::Instant::now());
                        }
                        frame_res = stream.read_frame(Self::WS_MAX_MESSAGE_BYTES) => {
                            let frame = frame_res?;
                            match frame.opcode {
                                0x8 => break, // Close
                                0x9 => {
                                    // Ping -> Pong
                                    stream.write_frame(0xA, &frame.payload).await?;
                                }
                                0xA => {
                                    awaiting_pong_since = None;
                                }
                                0x2 => {
                                    return Err(SharingError::Io(io::Error::new(
                                        io::ErrorKind::InvalidData,
                                        "Unexpected binary WebSocket frame",
                                    )));
                                }
                                0x0 | 0x1 => {
                                    fragments += 1;
                                    if fragments > Self::MAX_WS_FRAGMENTS {
                                        return Err(SharingError::Io(io::Error::new(
                                            io::ErrorKind::InvalidData,
                                            "Too many WebSocket fragments for a note",
                                        )));
                                    }
                                    if assembled.len() + frame.payload.len() > Self::WS_MAX_MESSAGE_BYTES {
                                        return Err(SharingError::Io(io::Error::new(
                                            io::ErrorKind::InvalidData,
                                            "A message too large for a note",
                                        )));
                                    }
                                    assembled.extend_from_slice(&frame.payload);
                                    if frame.fin {
                                        fragments = 0;
                                        let line = String::from_utf8(std::mem::take(&mut assembled))
                                            .map_err(|_| SharingError::Io(io::Error::new(
                                                io::ErrorKind::InvalidData,
                                                "Invalid UTF-8 WebSocket message",
                                            )))?;
                                        if let Some(time) = events.line_async(&line).await
                                            && time > 0
                                            && (events.last_was_message || since.is_none())
                                        {
                                            since = Some(time);
                                        }
                                    }
                                }
                                _ => {}
                            }
                        }
                    }
                }
                Ok(())
            }
            .await;

            if cancel.is_cancelled() {
                return;
            }
            if let Err(err) = res
                && !matches!(err, SharingError::Cancelled)
                && let Some(ref log_fn) = log
            {
                let host = Url::parse(&endpoints.normalize_server(Some(&endpoints.relay_server)))
                    .ok()
                    .and_then(|u| u.host_str().map(str::to_string))
                    .unwrap_or_else(|| "the server".to_string());
                log_fn(&format!("Friends inbox ({host}): {err}"));
            }

            tokio::select! {
                _ = cancel.cancelled() => return,
                _ = tokio::time::sleep(delay) => {}
            }
            delay = (delay * 2).min(cfg.max_backoff);
        }
    }
}

trait AsyncReadWrite: AsyncRead + AsyncWrite + Unpin + Send {}
impl<T: AsyncRead + AsyncWrite + Unpin + Send> AsyncReadWrite for T {}

struct WsFrame {
    fin: bool,
    opcode: u8,
    payload: Vec<u8>,
}

struct WsClientStream {
    inner: Box<dyn AsyncReadWrite>,
    leftover: Vec<u8>,
    pos: usize,
}

impl WsClientStream {
    fn try_decode_frame(
        data: &[u8],
        max_payload: usize,
    ) -> Result<Option<(WsFrame, usize)>, SharingError> {
        if data.len() < 2 {
            return Ok(None);
        }
        let fin = (data[0] & 0x80) != 0;
        let rsv = data[0] & 0x70;
        let opcode = data[0] & 0x0F;
        if rsv != 0 {
            return Err(SharingError::Io(io::Error::new(
                io::ErrorKind::InvalidData,
                "Unexpected WebSocket RSV bits",
            )));
        }
        let masked = (data[1] & 0x80) != 0;
        let len7 = data[1] & 0x7F;
        let mut offset = 2usize;

        let payload_len: usize = match len7 {
            0..=125 => len7 as usize,
            126 => {
                if data.len() < offset + 2 {
                    return Ok(None);
                }
                let ext = [data[offset], data[offset + 1]];
                offset += 2;
                u16::from_be_bytes(ext) as usize
            }
            _ => {
                if data.len() < offset + 8 {
                    return Ok(None);
                }
                let ext: [u8; 8] = data[offset..offset + 8].try_into().unwrap();
                offset += 8;
                let raw = u64::from_be_bytes(ext);
                if raw > max_payload as u64 {
                    return Err(SharingError::Io(io::Error::new(
                        io::ErrorKind::InvalidData,
                        "A message too large for a note",
                    )));
                }
                raw as usize
            }
        };

        if payload_len > max_payload {
            return Err(SharingError::Io(io::Error::new(
                io::ErrorKind::InvalidData,
                "A message too large for a note",
            )));
        }
        if opcode >= 0x8 && (!fin || payload_len > 125) {
            return Err(SharingError::Io(io::Error::new(
                io::ErrorKind::InvalidData,
                "Invalid WebSocket control frame",
            )));
        }

        let mask_key = if masked {
            if data.len() < offset + 4 {
                return Ok(None);
            }
            let k: [u8; 4] = data[offset..offset + 4].try_into().unwrap();
            offset += 4;
            Some(k)
        } else {
            None
        };

        let total_len = offset.checked_add(payload_len).ok_or_else(|| {
            SharingError::Io(io::Error::new(
                io::ErrorKind::InvalidData,
                "A message too large for a note",
            ))
        })?;
        if data.len() < total_len {
            return Ok(None);
        }

        let mut payload = data[offset..total_len].to_vec();
        if let Some(mask) = mask_key {
            for (i, b) in payload.iter_mut().enumerate() {
                *b ^= mask[i & 3];
            }
        }

        Ok(Some((
            WsFrame {
                fin,
                opcode,
                payload,
            },
            total_len,
        )))
    }

    async fn read_frame(&mut self, max_payload: usize) -> Result<WsFrame, SharingError> {
        loop {
            if let Some((frame, consumed)) =
                Self::try_decode_frame(&self.leftover[self.pos..], max_payload)?
            {
                self.pos += consumed;
                if self.pos == self.leftover.len() {
                    self.leftover.clear();
                    self.pos = 0;
                }
                return Ok(frame);
            }

            if self.pos > 0 {
                self.leftover.drain(..self.pos);
                self.pos = 0;
            }
            if self.leftover.capacity() - self.leftover.len() < 4096 {
                self.leftover.reserve(4096);
            }
            let n = self.inner.read_buf(&mut self.leftover).await?;
            if n == 0 {
                return Err(SharingError::Io(io::Error::new(
                    io::ErrorKind::UnexpectedEof,
                    "WebSocket stream closed",
                )));
            }
        }
    }

    async fn write_frame(&mut self, opcode: u8, payload: &[u8]) -> Result<(), SharingError> {
        let len = payload.len();
        let mut frame = Vec::with_capacity(14 + len);
        frame.push(0x80 | (opcode & 0x0F));
        if len <= 125 {
            frame.push(0x80 | (len as u8));
        } else if len <= u16::MAX as usize {
            frame.push(0x80 | 126);
            frame.extend_from_slice(&(len as u16).to_be_bytes());
        } else {
            frame.push(0x80 | 127);
            frame.extend_from_slice(&(len as u64).to_be_bytes());
        }
        let mut mask = [0u8; 4];
        rand::rng().fill_bytes(&mut mask);
        frame.extend_from_slice(&mask);
        for (i, &b) in payload.iter().enumerate() {
            frame.push(b ^ mask[i & 3]);
        }
        self.inner.write_all(&frame).await?;
        self.inner.flush().await?;
        Ok(())
    }
}

#[allow(clippy::too_many_arguments)]
async fn ws_connect_and_upgrade(
    connect_host: &str,
    tls_server_name: &str,
    port: u16,
    use_tls: bool,
    allow_loopback: bool,
    host_header: &str,
    ws_path: &str,
    read_token: Option<&str>,
) -> Result<WsClientStream, SharingError> {
    let resolver = SafeDnsResolver::with_loopback_allowed(allow_loopback);
    let addrs = resolver.resolve_and_validate(connect_host).await?;
    let mut last_err = None;
    let mut tcp_opt = None;
    for mut addr in addrs {
        addr.set_port(port);
        match TcpStream::connect(addr).await {
            Ok(s) => {
                tcp_opt = Some(s);
                break;
            }
            Err(e) => last_err = Some(e),
        }
    }
    let tcp = tcp_opt.ok_or_else(|| {
        SharingError::Io(
            last_err.unwrap_or_else(|| io::Error::other("Unable to connect to relay")),
        )
    })?;
    let _ = tcp.set_nodelay(true);

    let mut io_stream: Box<dyn AsyncReadWrite> = if use_tls {
        crate::ensure_rustls_provider();
        let mut roots = RootCertStore::empty();
        roots.add_parsable_certificates(webpki_root_certs::TLS_SERVER_ROOT_CERTS.iter().cloned());
        let cfg = rustls::ClientConfig::builder()
            .with_root_certificates(roots)
            .with_no_client_auth();
        let connector = TlsConnector::from(Arc::new(cfg));
        let server_name = ServerName::try_from(tls_server_name.to_string()).map_err(|_| {
            SharingError::Io(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Invalid TLS server name",
            ))
        })?;
        let tls = connector.connect(server_name, tcp).await?;
        Box::new(tls)
    } else {
        Box::new(tcp)
    };

    let mut key_bytes = [0u8; 16];
    rand::rng().fill_bytes(&mut key_bytes);
    let ws_key = STANDARD.encode(key_bytes);

    let mut req = format!(
        "GET {ws_path} HTTP/1.1\r\n\
         Host: {host_header}\r\n\
         Upgrade: websocket\r\n\
         Connection: Upgrade\r\n\
         Sec-WebSocket-Key: {ws_key}\r\n\
         Sec-WebSocket-Version: 13\r\n\
         User-Agent: {}\r\n\
         {}: {}\r\n",
        FriendInbox::USER_AGENT,
        FriendIdentity::CLIENT_HEADER_NAME,
        FriendIdentity::CLIENT_HEADER_VALUE
    );
    if let Some(tok) = read_token
        && !tok.is_empty()
    {
        req.push_str(&format!("X-Holm-Read-Token: {tok}\r\n"));
    }
    req.push_str("\r\n");
    io_stream.write_all(req.as_bytes()).await?;
    io_stream.flush().await?;

    let mut buf = vec![0u8; FriendInbox::MAX_WS_HEAD_BYTES];
    let mut filled = 0usize;
    let head_len = loop {
        if filled >= buf.len() {
            return Err(SharingError::Io(io::Error::new(
                io::ErrorKind::InvalidData,
                "WebSocket handshake headers too large",
            )));
        }
        let n = io_stream.read(&mut buf[filled..]).await?;
        if n == 0 {
            return Err(SharingError::Io(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "WebSocket handshake closed early",
            )));
        }
        let start = filled.saturating_sub(3);
        filled += n;
        if let Some(pos) = buf[start..filled].windows(4).position(|w| w == b"\r\n\r\n") {
            break start + pos + 4;
        }
    };

    let mut headers = [httparse::EMPTY_HEADER; 64];
    let mut resp = httparse::Response::new(&mut headers);
    let status = resp.parse(&buf[..head_len]).map_err(|_| {
        SharingError::Io(io::Error::new(
            io::ErrorKind::InvalidData,
            "Invalid HTTP WebSocket upgrade response",
        ))
    })?;
    if !status.is_complete() || resp.code != Some(101) {
        return Err(SharingError::Io(io::Error::other(format!(
            "Relay WebSocket handshake failed ({})",
            resp.code.unwrap_or(0)
        ))));
    }

    let mut has_upgrade = false;
    let mut has_connection = false;
    let mut accept_ok = false;

    let mut sha = digest::Context::new(&digest::SHA1_FOR_LEGACY_USE_ONLY);
    sha.update(ws_key.as_bytes());
    sha.update(FriendInbox::WS_GUID.as_bytes());
    let expected_accept = STANDARD.encode(sha.finish().as_ref());

    for h in resp.headers.iter() {
        let val = std::str::from_utf8(h.value).unwrap_or("").trim();
        if h.name.eq_ignore_ascii_case("upgrade") && val.eq_ignore_ascii_case("websocket") {
            has_upgrade = true;
        } else if h.name.eq_ignore_ascii_case("connection")
            && val
                .split(',')
                .any(|tok| tok.trim().eq_ignore_ascii_case("upgrade"))
        {
            has_connection = true;
        } else if h.name.eq_ignore_ascii_case("sec-websocket-accept") && val == expected_accept {
            accept_ok = true;
        }
    }

    if !has_upgrade || !has_connection || !accept_ok {
        return Err(SharingError::Io(io::Error::new(
            io::ErrorKind::InvalidData,
            "WebSocket upgrade validation failed",
        )));
    }

    let leftover = buf[head_len..filled].to_vec();
    Ok(WsClientStream {
        inner: io_stream,
        leftover,
        pos: 0,
    })
}

fn escape_path_segment(input: &str) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = String::with_capacity(input.len());
    for &b in input.as_bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push('%');
            out.push(HEX[(b >> 4) as usize] as char);
            out.push(HEX[(b & 0x0F) as usize] as char);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;
    use tokio::net::TcpListener;

    use crate::sharing::friends::FriendIdentity;

    #[test]
    fn try_parse_event_cases() {
        let msg = r#"{"id":"abc123","time":1700000000,"event":"message","topic":"wnf-x","message":"wnf1 hello"}"#;
        let ev = FriendInbox::try_parse_event(msg).unwrap();
        assert!(ev.is_message);
        assert_eq!(ev.time, 1_700_000_000);
        assert_eq!(ev.id.as_deref(), Some("abc123"));
        assert_eq!(ev.text.as_deref(), Some("wnf1 hello"));

        let open = r#"{"id":"o","time":1700000001,"event":"open","topic":"wnf-x"}"#;
        let ev_open = FriendInbox::try_parse_event(open).unwrap();
        assert!(!ev_open.is_message);
        assert_eq!(ev_open.time, 1_700_000_001);

        let keepalive = r#"{"id":"k","time":1700000002,"event":"keepalive"}"#;
        let ev_ka = FriendInbox::try_parse_event(keepalive).unwrap();
        assert!(!ev_ka.is_message);
        assert_eq!(ev_ka.time, 1_700_000_002);

        assert!(FriendInbox::try_parse_event("{bad json").is_none());
        assert!(FriendInbox::try_parse_event("[1,2,3]").is_none());
    }

    async fn read_http_req(sock: &mut TcpStream) -> (String, String, String) {
        let mut buf = vec![0u8; 8192];
        let mut filled = 0;
        let head_end = loop {
            let n = sock.read(&mut buf[filled..]).await.unwrap();
            assert!(n > 0);
            filled += n;
            if let Some(pos) = buf[..filled].windows(4).position(|w| w == b"\r\n\r\n") {
                break pos + 4;
            }
        };
        let head_str = String::from_utf8_lossy(&buf[..head_end]).into_owned();
        let content_len = head_str
            .lines()
            .find_map(|l| {
                let (k, v) = l.split_once(':')?;
                if k.trim().eq_ignore_ascii_case("content-length") {
                    v.trim().parse::<usize>().ok()
                } else {
                    None
                }
            })
            .unwrap_or(0);
        while filled < head_end + content_len {
            let n = sock.read(&mut buf[filled..]).await.unwrap();
            assert!(n > 0);
            filled += n;
        }
        let body = String::from_utf8_lossy(&buf[head_end..head_end + content_len]).into_owned();
        let path = head_str
            .lines()
            .next()
            .unwrap()
            .split_whitespace()
            .nth(1)
            .unwrap()
            .to_string();
        (path, head_str, body)
    }

    #[tokio::test]
    async fn post_relay_503_falls_back_to_ntfy_while_ntfy_429_does_not() {
        let relay_l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let ntfy_l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let ep = InboxEndpoints {
            default_server: format!("http://127.0.0.1:{}", ntfy_l.local_addr().unwrap().port()),
            relay_server: format!("http://127.0.0.1:{}", relay_l.local_addr().unwrap().port()),
        };

        let ntfy_posts = Arc::new(Mutex::new(Vec::<(String, bool)>::new()));
        let ntfy_posts_cl = Arc::clone(&ntfy_posts);
        tokio::spawn(async move {
            // 1st request: fallback succeeds 200
            let (mut s1, _) = ntfy_l.accept().await.unwrap();
            let (path, head, body) = read_http_req(&mut s1).await;
            let keep = !head
                .lines()
                .any(|l| l.to_ascii_lowercase().starts_with("cache: no"));
            ntfy_posts_cl.lock().unwrap().push((format!("{path}:{body}"), keep));
            s1.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok")
                .await
                .unwrap();

            // 2nd request: returns 429 -> must NOT fall back to relay
            let (mut s2, _) = ntfy_l.accept().await.unwrap();
            let _ = read_http_req(&mut s2).await;
            s2.write_all(b"HTTP/1.1 429 Too Many Requests\r\nContent-Length: 0\r\n\r\n")
                .await
                .unwrap();
        });

        let relay_hits = Arc::new(Mutex::new(0usize));
        let relay_hits_cl = Arc::clone(&relay_hits);
        tokio::spawn(async move {
            // Both requests: 503
            for _ in 0..2 {
                let (mut s1, _) = relay_l.accept().await.unwrap();
                let _ = read_http_req(&mut s1).await;
                *relay_hits_cl.lock().unwrap() += 1;
                s1.write_all(b"HTTP/1.1 503 Service Unavailable\r\nContent-Length: 0\r\n\r\n")
                    .await
                    .unwrap();
            }
        });

        let lena = FriendIdentity::create_in("Lena", Some(&ep.relay_server), ep.clone()).unwrap();
        let cancel = CancelToken::new();

        // Default: never silently fall back from authenticated relay to unauthenticated ntfy.
        let refused =
            FriendInbox::post_async(&lena.as_friend(), "wnf1 ping", false, false, &ep, true, &cancel)
                .await
                .unwrap_err();
        assert!(matches!(refused, SharingError::Io(_)));
        assert_eq!(*relay_hits.lock().unwrap(), 1);
        assert!(ntfy_posts.lock().unwrap().is_empty());

        // Legacy opt-in fallback still reaches ntfy when explicitly requested, with Cache: no preserved.
        FriendInbox::post_async(&lena.as_friend(), "wnf1 ping", false, true, &ep, true, &cancel)
            .await
            .unwrap();
        assert_eq!(*relay_hits.lock().unwrap(), 2);
        assert_eq!(ntfy_posts.lock().unwrap().len(), 1);
        assert!(!ntfy_posts.lock().unwrap()[0].1);

        // ntfy 429 errors without hitting relay
        let mut lena_ntfy = lena.as_friend();
        lena_ntfy.server = None;
        let err = FriendInbox::post_async(&lena_ntfy, "wnf1 x", true, true, &ep, true, &cancel)
            .await
            .unwrap_err();
        assert!(err.to_string().contains("429"));
        assert_eq!(*relay_hits.lock().unwrap(), 2);
    }

    #[tokio::test]
    async fn invite_publish_relay_only_and_fetch_legacy_opt_in() {
        let relay_l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let ntfy_l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let ep = InboxEndpoints {
            default_server: format!("http://127.0.0.1:{}", ntfy_l.local_addr().unwrap().port()),
            relay_server: format!("http://127.0.0.1:{}", relay_l.local_addr().unwrap().port()),
        };

        let relay_posts = Arc::new(Mutex::new(Vec::<String>::new()));
        let ntfy_posts = Arc::new(Mutex::new(Vec::<String>::new()));
        let rp_cl = Arc::clone(&relay_posts);
        let np_cl = Arc::clone(&ntfy_posts);

        tokio::spawn(async move {
            // 1. publish_invite POST
            let (mut s1, _) = relay_l.accept().await.unwrap();
            let (_, _, body) = read_http_req(&mut s1).await;
            rp_cl.lock().unwrap().push(body);
            s1.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n")
                .await
                .unwrap();

            // 2. fetch_invite (relay returns 503)
            let (mut s2, _) = relay_l.accept().await.unwrap();
            let _ = read_http_req(&mut s2).await;
            s2.write_all(b"HTTP/1.1 503 Service Unavailable\r\nContent-Length: 0\r\n\r\n")
                .await
                .unwrap();

            // 3. fetch_invite with allow_legacy_ntfy = true (relay returns 200 with newer card)
            let (mut s3, _) = relay_l.accept().await.unwrap();
            let _ = read_http_req(&mut s3).await;
            let resp = "{\"id\":\"r1\",\"time\":200,\"event\":\"message\",\"message\":\"hinv1 relay_card\"}\n";
            let hdr = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{resp}",
                resp.len()
            );
            s3.write_all(hdr.as_bytes()).await.unwrap();
        });

        tokio::spawn(async move {
            let (mut s1, _) = ntfy_l.accept().await.unwrap();
            let (path, head, body) = read_http_req(&mut s1).await;
            if head.starts_with("POST") {
                np_cl.lock().unwrap().push(format!("{path}:{body}"));
            }
            let resp = "{\"id\":\"l1\",\"time\":100,\"event\":\"message\",\"message\":\"hinv1 legacy_card\"}\n";
            let hdr = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{resp}",
                resp.len()
            );
            s1.write_all(hdr.as_bytes()).await.unwrap();
        });

        let cancel = CancelToken::new();
        FriendInbox::publish_invite_async("holm-inv-abc", "hinv1 sealed", &ep, true, &cancel)
            .await
            .unwrap();
        assert_eq!(relay_posts.lock().unwrap().len(), 1);
        assert!(ntfy_posts.lock().unwrap().is_empty());

        // Relay 503 with allow_legacy_ntfy=false fails without touching ntfy
        assert!(
            FriendInbox::fetch_invite_async("holm-inv-abc", false, &ep, true, &cancel)
                .await
                .is_err()
        );
        // With allow_legacy_ntfy=true returns newest first: [relay_card, legacy_card]
        let cards = FriendInbox::fetch_invite_async("holm-inv-abc", true, &ep, true, &cancel)
            .await
            .unwrap();
        assert_eq!(cards, vec!["hinv1 relay_card", "hinv1 legacy_card"]);
    }

    #[tokio::test]
    async fn follow_async_ndjson_stream_and_reconnect_since() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let ep = InboxEndpoints {
            default_server: format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port()),
            relay_server: "https://relay.holmnotch.ch".to_string(),
        };

        let second_path = Arc::new(Mutex::new(None::<String>));
        let sp_cl = Arc::clone(&second_path);
        let done_notify = Arc::new(tokio::sync::Notify::new());
        let dn_cl = Arc::clone(&done_notify);

        tokio::spawn(async move {
            // Connection 1: send open + 1 message then close to trigger reconnect
            let (mut s1, _) = listener.accept().await.unwrap();
            let _ = read_http_req(&mut s1).await;
            let body1 = concat!(
                "{\"id\":\"o1\",\"time\":1000,\"event\":\"open\"}\n",
                "{\"id\":\"m1\",\"time\":1005,\"event\":\"message\",\"message\":\"wnf1 payload1\"}\n"
            );
            s1.write_all(
                format!("HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n{:x}\r\n{body1}\r\n0\r\n\r\n", body1.len()).as_bytes()
            )
            .await
            .unwrap();
            drop(s1);

            // Connection 2: check ?since=1005 is sent
            let (mut s2, _) = listener.accept().await.unwrap();
            let (path2, _, _) = read_http_req(&mut s2).await;
            *sp_cl.lock().unwrap() = Some(path2);
            dn_cl.notify_one();
            tokio::time::sleep(Duration::from_millis(200)).await;
        });

        let got = Arc::new(Mutex::new(Vec::<(String, i64, String)>::new()));
        let got_cl = Arc::clone(&got);
        let cancel = CancelToken::new();
        let cancel_cl = cancel.clone();

        let h = tokio::spawn(async move {
            FriendInbox::follow_async(
                None,
                "wnf-testtopic".to_string(),
                None,
                ep,
                true,
                Arc::new(move |id, age, text| {
                    let g = Arc::clone(&got_cl);
                    Box::pin(async move {
                        g.lock().unwrap().push((id, age, text));
                    })
                }),
                Arc::new(|_| {}),
                None,
                cancel_cl,
            )
            .await;
        });

        tokio::time::timeout(Duration::from_secs(6), done_notify.notified())
            .await
            .unwrap();
        cancel.cancel();
        let _ = h.await;

        assert_eq!(
            got.lock().unwrap().as_slice(),
            &[("m1".to_string(), 0, "wnf1 payload1".to_string())]
        );
        assert_eq!(
            second_path.lock().unwrap().as_deref(),
            Some("/wnf-testtopic/json?since=1005")
        );
    }

    fn ws_server_frame(fin: bool, opcode: u8, payload: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        out.push((if fin { 0x80 } else { 0x00 }) | (opcode & 0x0F));
        if payload.len() <= 125 {
            out.push(payload.len() as u8);
        } else if payload.len() <= u16::MAX as usize {
            out.push(126);
            out.extend_from_slice(&(payload.len() as u16).to_be_bytes());
        } else {
            out.push(127);
            out.extend_from_slice(&(payload.len() as u64).to_be_bytes());
        }
        out.extend_from_slice(payload);
        out
    }

    async fn read_ws_client_frame(sock: &mut TcpStream) -> (u8, Vec<u8>) {
        let mut hdr = [0u8; 2];
        sock.read_exact(&mut hdr).await.unwrap();
        let opcode = hdr[0] & 0x0F;
        let masked = (hdr[1] & 0x80) != 0;
        let len = match hdr[1] & 0x7F {
            126 => {
                let mut b = [0u8; 2];
                sock.read_exact(&mut b).await.unwrap();
                u16::from_be_bytes(b) as usize
            }
            127 => {
                let mut b = [0u8; 8];
                sock.read_exact(&mut b).await.unwrap();
                u64::from_be_bytes(b) as usize
            }
            n => n as usize,
        };
        let mut mask = [0u8; 4];
        if masked {
            sock.read_exact(&mut mask).await.unwrap();
        }
        let mut payload = vec![0u8; len];
        sock.read_exact(&mut payload).await.unwrap();
        if masked {
            for (i, b) in payload.iter_mut().enumerate() {
                *b ^= mask[i & 3];
            }
        }
        (opcode, payload)
    }

    #[tokio::test]
    async fn follow_relay_async_ws_handshake_ping_pong_and_oversize_guard() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let ep = InboxEndpoints {
            default_server: "https://ntfy.sh".to_string(),
            relay_server: format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port()),
        };

        let got_token = Arc::new(Mutex::new(None::<String>));
        let got_token_cl = Arc::clone(&got_token);
        let pong_ok = Arc::new(Mutex::new(false));
        let pong_ok_cl = Arc::clone(&pong_ok);
        let oversize_reconnected = Arc::new(tokio::sync::Notify::new());
        let or_cl = Arc::clone(&oversize_reconnected);

        tokio::spawn(async move {
            // Connection 1: handshake + fragmented message + Ping/Pong + oversize frame (>64 KiB)
            let (mut s1, _) = listener.accept().await.unwrap();
            let (_, head, _) = read_http_req(&mut s1).await;
            let mut key = String::new();
            for line in head.lines() {
                if let Some((k, v)) = line.split_once(':') {
                    if k.trim().eq_ignore_ascii_case("sec-websocket-key") {
                        key = v.trim().to_string();
                    } else if k.trim().eq_ignore_ascii_case("x-holm-read-token") {
                        *got_token_cl.lock().unwrap() = Some(v.trim().to_string());
                    }
                }
            }
            let mut sha = digest::Context::new(&digest::SHA1_FOR_LEGACY_USE_ONLY);
            sha.update(key.as_bytes());
            sha.update(FriendInbox::WS_GUID.as_bytes());
            let accept = STANDARD.encode(sha.finish().as_ref());

            let open_ev = "{\"id\":\"o\",\"time\":2000,\"event\":\"open\"}\n";
            // Send 101 + first frame coalesced to verify leftover buffer handling
            let mut reply = format!(
                "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {accept}\r\n\r\n"
            )
            .into_bytes();
            reply.extend_from_slice(&ws_server_frame(false, 0x1, b"{\"id\":\"m1\",\"time\":2005,"));
            reply.extend_from_slice(&ws_server_frame(
                true,
                0x0,
                b"\"event\":\"message\",\"message\":\"wnf1 frag\"}",
            ));
            s1.write_all(&reply).await.unwrap();

            // Also send open event before/after, and send a Ping frame
            s1.write_all(&ws_server_frame(true, 0x1, open_ev.as_bytes()))
                .await
                .unwrap();
            s1.write_all(&ws_server_frame(true, 0x9, b"hi"))
                .await
                .unwrap();
            let (op, pl) = read_ws_client_frame(&mut s1).await;
            if op == 0xA && pl == b"hi" {
                *pong_ok_cl.lock().unwrap() = true;
            }

            // Now send an oversize >64 KiB frame -> client must reject and reconnect
            let big = vec![b'a'; FriendInbox::WS_MAX_MESSAGE_BYTES + 1];
            let _ = s1.write_all(&ws_server_frame(true, 0x1, &big)).await;

            // Wait for reconnect on Connection 2
            let (mut s2, _) = listener.accept().await.unwrap();
            let _ = read_http_req(&mut s2).await;
            or_cl.notify_one();
        });

        let connected_count = Arc::new(Mutex::new(0usize));
        let cc_cl = Arc::clone(&connected_count);
        let msgs = Arc::new(Mutex::new(Vec::<String>::new()));
        let msgs_cl = Arc::clone(&msgs);
        let cancel = CancelToken::new();
        let cancel_cl = cancel.clone();

        let ws_cfg = RelayWsConfig {
            connect_timeout: Duration::from_secs(5),
            keepalive_interval: Duration::from_secs(60),
            keepalive_timeout: Duration::from_secs(60),
            min_backoff: Duration::from_millis(50),
            max_backoff: Duration::from_millis(100),
        };

        let h = tokio::spawn(async move {
            FriendInbox::follow_relay_with_config(
                "wnf-ws".to_string(),
                None,
                Some("tok123".to_string()),
                ep,
                true,
                ws_cfg,
                Arc::new(move |_id, _age, text| {
                    let m = Arc::clone(&msgs_cl);
                    Box::pin(async move {
                        m.lock().unwrap().push(text);
                    })
                }),
                Arc::new(|_| {}),
                Some(Arc::new(move || {
                    *cc_cl.lock().unwrap() += 1;
                })),
                None,
                cancel_cl,
            )
            .await;
        });

        tokio::time::timeout(Duration::from_secs(5), oversize_reconnected.notified())
            .await
            .unwrap();
        cancel.cancel();
        let _ = h.await;

        assert_eq!(got_token.lock().unwrap().as_deref(), Some("tok123"));
        assert!(*pong_ok.lock().unwrap());
        assert_eq!(*connected_count.lock().unwrap(), 1);
        assert_eq!(msgs.lock().unwrap().as_slice(), &["wnf1 frag".to_string()]);
    }

    #[tokio::test]
    async fn ssrf_blocks_disallowed_loopback_and_private_ips() {
        let lena = FriendIdentity::create("Lena", None).unwrap();
        let mut f_loop = lena.as_friend();
        f_loop.server = Some("http://127.0.0.1:8080".into());
        let ep = InboxEndpoints::default();
        let cancel = CancelToken::new();

        assert!(matches!(
            FriendInbox::post_async(&f_loop, "wnf1 x", true, false, &ep, false, &cancel).await,
            Err(SharingError::Io(e)) if e.kind() == io::ErrorKind::PermissionDenied
        ));

        let mut f_priv = lena.as_friend();
        f_priv.server = Some("https://10.0.0.1".into());
        assert!(matches!(
            FriendInbox::post_async(&f_priv, "wnf1 x", true, false, &ep, false, &cancel).await,
            Err(SharingError::Io(e)) if e.kind() == io::ErrorKind::PermissionDenied
        ));
    }

    #[tokio::test]
    async fn follow_relay_split_frame_survives_mid_frame_ping_tick() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let ep = InboxEndpoints {
            default_server: "https://ntfy.sh".to_string(),
            relay_server: format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port()),
        };

        let ping_count = Arc::new(Mutex::new(0usize));
        let pc_cl = Arc::clone(&ping_count);
        let done_notify = Arc::new(tokio::sync::Notify::new());
        let dn_cl = Arc::clone(&done_notify);

        tokio::spawn(async move {
            let (mut s1, _) = listener.accept().await.unwrap();
            let (_, head, _) = read_http_req(&mut s1).await;
            let key = head
                .lines()
                .find_map(|line| {
                    let (k, v) = line.split_once(':')?;
                    k.trim()
                        .eq_ignore_ascii_case("sec-websocket-key")
                        .then(|| v.trim().to_string())
                })
                .unwrap();
            let mut sha = digest::Context::new(&digest::SHA1_FOR_LEGACY_USE_ONLY);
            sha.update(key.as_bytes());
            sha.update(FriendInbox::WS_GUID.as_bytes());
            let accept = STANDARD.encode(sha.finish().as_ref());

            let reply = format!(
                "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {accept}\r\n\r\n"
            );
            s1.write_all(reply.as_bytes()).await.unwrap();
            s1.write_all(&ws_server_frame(
                true,
                0x1,
                br#"{"id":"o","time":2000,"event":"open"}"#,
            ))
            .await
            .unwrap();

            let full_frame = ws_server_frame(
                true,
                0x1,
                br#"{"id":"m1","time":2005,"event":"message","message":"wnf1 split-ok"}"#,
            );
            let split_at = 12usize;
            s1.write_all(&full_frame[..split_at]).await.unwrap();
            s1.flush().await.unwrap();

            // Wait deterministically until client's keepalive Ping fires mid-frame.
            let (op1, pl1) = read_ws_client_frame(&mut s1).await;
            assert_eq!(op1, 0x9);
            *pc_cl.lock().unwrap() += 1;

            // Finish the interrupted frame and reply with Pong.
            s1.write_all(&full_frame[split_at..]).await.unwrap();
            s1.write_all(&ws_server_frame(true, 0xA, &pl1))
                .await
                .unwrap();
            s1.flush().await.unwrap();

            // Verify a second Ping/Pong + complete frame work cleanly with zero framing corruption.
            let (op2, pl2) = read_ws_client_frame(&mut s1).await;
            assert_eq!(op2, 0x9);
            *pc_cl.lock().unwrap() += 1;
            s1.write_all(&ws_server_frame(true, 0xA, &pl2))
                .await
                .unwrap();
            s1.write_all(&ws_server_frame(
                true,
                0x1,
                br#"{"id":"m2","time":2006,"event":"message","message":"wnf1 after-split"}"#,
            ))
            .await
            .unwrap();
            s1.flush().await.unwrap();

            dn_cl.notify_one();
            tokio::time::sleep(Duration::from_millis(200)).await;
        });

        let connected_count = Arc::new(Mutex::new(0usize));
        let cc_cl = Arc::clone(&connected_count);
        let msgs = Arc::new(Mutex::new(Vec::<String>::new()));
        let msgs_cl = Arc::clone(&msgs);
        let cancel = CancelToken::new();
        let cancel_cl = cancel.clone();

        let ws_cfg = RelayWsConfig {
            connect_timeout: Duration::from_secs(5),
            keepalive_interval: Duration::from_millis(80),
            keepalive_timeout: Duration::from_secs(2),
            min_backoff: Duration::from_millis(50),
            max_backoff: Duration::from_millis(100),
        };

        let h = tokio::spawn(async move {
            FriendInbox::follow_relay_with_config(
                "wnf-ws-split".to_string(),
                None,
                None,
                ep,
                true,
                ws_cfg,
                Arc::new(move |_id, _age, text| {
                    let m = Arc::clone(&msgs_cl);
                    Box::pin(async move {
                        m.lock().unwrap().push(text);
                    })
                }),
                Arc::new(|_| {}),
                Some(Arc::new(move || {
                    *cc_cl.lock().unwrap() += 1;
                })),
                None,
                cancel_cl,
            )
            .await;
        });

        tokio::time::timeout(Duration::from_secs(5), done_notify.notified())
            .await
            .unwrap();
        for _ in 0..40 {
            if msgs.lock().unwrap().len() >= 2 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        cancel.cancel();
        let _ = h.await;

        assert_eq!(*connected_count.lock().unwrap(), 1);
        assert!(*ping_count.lock().unwrap() >= 2);
        assert_eq!(
            msgs.lock().unwrap().as_slice(),
            &["wnf1 split-ok".to_string(), "wnf1 after-split".to_string()]
        );
    }

    #[tokio::test]
    async fn inbox_events_i64_min_time_saturates_without_overflow() {
        let got = Arc::new(Mutex::new(Vec::<(String, i64, String)>::new()));
        let got_cl = Arc::clone(&got);
        let mut events = InboxEvents::new(
            Arc::new(move |id, age, text| {
                let g = Arc::clone(&got_cl);
                Box::pin(async move {
                    g.lock().unwrap().push((id, age, text));
                })
            }),
            Arc::new(|_| {}),
        );

        assert_eq!(
            events
                .line_async(r#"{"id":"o1","time":1700000000,"event":"open"}"#)
                .await,
            Some(1_700_000_000)
        );
        assert_eq!(
            events
                .line_async(r#"{"id":"m1","time":-9223372036854775808,"event":"message","message":"wnf1 payload"}"#)
                .await,
            Some(0) // a time that can't be right counts as no time at all
        );
        assert_eq!(
            got.lock().unwrap().as_slice(),
            &[("m1".to_string(), 1_700_000_000, "wnf1 payload".to_string())]
        );
    }

    #[test]
    fn ipv6_tls_server_name_strips_brackets() {
        let uri = Url::parse("https://[::1]:8443/topic").unwrap();
        let host_str = uri.host_str().unwrap().to_string();
        assert_eq!(host_str, "[::1]");
        assert!(ServerName::try_from(host_str).is_err());

        let connect_host = match uri.host() {
            Some(Host::Ipv6(v6)) => v6.to_string(),
            _ => unreachable!(),
        };
        assert_eq!(connect_host, "::1");
        assert!(ServerName::try_from(connect_host).is_ok());
    }

    #[tokio::test]
    async fn blocked_fork_server_refused_before_connecting_and_client_header_sent() {
        let ep = InboxEndpoints::default();
        let cancel = CancelToken::new();
        let fork_friend = Friend {
            name: "Fork".into(),
            topic: "wnf-aaaaaaaaaaaaaaaaaaaaaaaaaa".into(),
            key: "k".into(),
            server: Some("https://holynotch.62-83-85-236.sslip.io".into()),
            ..Default::default()
        };
        let err = FriendInbox::post_async(&fork_friend, "wnf1 x", true, false, &ep, false, &cancel)
            .await
            .unwrap_err();
        assert!(err.to_string().to_ascii_lowercase().contains("blocked"));

        // Verify HTTP requests include X-Holm-Client header
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let ep_local = InboxEndpoints {
            default_server: format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port()),
            relay_server: format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port()),
        };
        let header_seen = Arc::new(Mutex::new(false));
        let hs_cl = Arc::clone(&header_seen);
        tokio::spawn(async move {
            let (mut s, _) = listener.accept().await.unwrap();
            let (_, head, _) = read_http_req(&mut s).await;
            let expected = format!(
                "{}: {}",
                FriendIdentity::CLIENT_HEADER_NAME.to_ascii_lowercase(),
                FriendIdentity::CLIENT_HEADER_VALUE.to_ascii_lowercase()
            );
            *hs_cl.lock().unwrap() = head.to_ascii_lowercase().contains(&expected);
            s.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n")
                .await
                .unwrap();
        });
        FriendInbox::publish_invite_async("holm-inv-hdr", "hinv1 hdr", &ep_local, true, &cancel)
            .await
            .unwrap();
        assert!(*header_seen.lock().unwrap());
    }
}

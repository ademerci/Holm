use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::io;
use std::net::{IpAddr, SocketAddr};
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use aws_lc_rs::constant_time::verify_slices_are_equal;
use rand::Rng;
use socket2::{Domain, Protocol, SockAddr, Socket, Type};
use tokio::fs::{self, File};
use tokio::io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{Mutex as AsyncMutex, Semaphore, watch};

use crate::diag::Diag;
use crate::security::SecurityGuards;

use super::crypto::base64url_encode;
use super::file_transfer::FileTransfer;
use super::peer_guard::SharingGuards;
use super::{CancelToken, LanCandidate, LanInterfaceType, NoopSharingSystem, SharingError, SharingSystem};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PhoneFile {
    pub path: PathBuf,
    pub name: String,
    pub length: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PhoneRequest {
    pub first_name: String,
    pub count: usize,
    pub bytes: i64,
    pub device: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RouteKind {
    NotFound,
    Page,
    Download,
    View,
    Script,
    Upload,
    Ask,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RouteResult {
    pub kind: RouteKind,
    pub file: Option<usize>,
}

pub type AskCallback =
    Arc<dyn Fn(PhoneRequest) -> Pin<Box<dyn Future<Output = bool> + Send>> + Send + Sync>;
pub type ReceivingCallback = Arc<dyn Fn(&str, u64, u64) + Send + Sync>;
pub type ReceivedCallback = Arc<dyn Fn(&Path) + Send + Sync>;

#[derive(Default, Clone)]
pub struct PhoneShareCallbacks {
    pub ask: Option<AskCallback>,
    pub on_visited: Option<Arc<dyn Fn() + Send + Sync>>,
    pub on_sending: Option<Arc<dyn Fn(usize, u64) + Send + Sync>>,
    pub on_delivered: Option<Arc<dyn Fn(usize) + Send + Sync>>,
    pub on_receiving: Option<ReceivingCallback>,
    pub on_received: Option<ReceivedCallback>,
}

struct SessionState {
    id: String,
    client_ip: IpAddr,
    answer_rx: watch::Receiver<Option<bool>>,
    approved_first_name: String,
    /// Every name the phone announced (keyed by [`name_key`]); `None` when it sent no usable list.
    approved_names: Option<HashSet<String>>,
    approved_files: usize,
    expires_at: Instant,
    retired_at: Option<Instant>,
    remaining_files: usize,
    remaining_bytes: i64,
    retired: bool,
}

impl SessionState {
    /// Answered no, or the question was dropped without an answer.
    fn declined(&self) -> bool {
        match *self.answer_rx.borrow() {
            Some(answer) => !answer,
            None => self.answer_rx.has_changed().is_err(),
        }
    }
}

struct UploadReservation<'a> {
    inner: &'a PhoneShareInner,
    session_id: String,
    expires_at: Instant,
    file_length: i64,
    saved: bool,
}

impl Drop for UploadReservation<'_> {
    fn drop(&mut self) {
        if self.saved {
            return;
        }
        let mut sessions = self.inner.sessions.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(state) = sessions.get_mut(&self.session_id)
            && state.expires_at == self.expires_at
        {
            state.remaining_files += 1;
            state.remaining_bytes = state.remaining_bytes.saturating_add(self.file_length);
        }
    }
}

impl UploadReservation<'_> {
    fn commit(mut self) {
        self.saved = true;
        let mut sessions = self.inner.sessions.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(state) = sessions.get_mut(&self.session_id)
            && state.expires_at == self.expires_at
            && state.remaining_files == 0
        {
            state.retired = true;
            state.retired_at = Some(Instant::now());
        }
    }
}

struct PhoneShareInner {
    token: String,
    url: String,
    authority: String,
    port: u16,
    is_loopback: bool,
    files: Vec<PhoneFile>,
    inbox: Option<PathBuf>,
    system: Arc<dyn SharingSystem>,
    callbacks: PhoneShareCallbacks,
    delivered: Mutex<Vec<bool>>,
    received: Mutex<Vec<PathBuf>>,
    sessions: Mutex<HashMap<String, SessionState>>,
    asking: Arc<AsyncMutex<()>>,
    /// Connections per address: before a valid token (`.0`) and in all (`.1`).
    clients_by_ip: Mutex<ClientsByIp>,
    /// Addresses with a question waiting on the computer; taken while `sessions` is locked.
    pending_ask_by_ip: Mutex<HashSet<IpAddr>>,
    slots: Arc<Semaphore>,
}

/// In-house LAN HTTP/1.1 server for sending files to or receiving files from a phone browser.
pub struct PhoneShare {
    inner: Arc<PhoneShareInner>,
    cancel: CancelToken,
}

impl Drop for PhoneShare {
    fn drop(&mut self) {
        self.cancel.cancel();
    }
}

impl PhoneShare {
    pub const MAX_HEADER: usize = 16 * 1024;
    pub const MAX_CLIENTS: usize = 16;
    pub const MAX_CLIENTS_PER_IP: usize = 4;
    pub const MAX_CLIENTS_PER_IP_POST_TOKEN: usize = 6;
    pub const MAX_SESSIONS: usize = 32;
    pub const MAX_SESSIONS_PER_IP: usize = 10;
    const RETIRED_SESSION_EVICT_AGE: Duration = Duration::from_secs(30);
    const SINGLE_VALUE_HEADERS: &'static [&'static str] = &[
        "Host", "Content-Length", "Transfer-Encoding", "Origin", "Sec-Fetch-Site", "X-Session",
        "X-Name", "X-Names", "X-Count", "X-Size", "Range",
    ];
    pub const HEADER_TIMEOUT: Duration = Duration::from_secs(5);
    pub const BODY_TIMEOUT: Duration = Duration::from_secs(60);
    pub const WRITE_TIMEOUT: Duration = Duration::from_secs(10);
    pub const RECEIVE_SESSION_LIFETIME: Duration = Duration::from_secs(10 * 60);
    pub const MAX_SERVER_LIFETIME: Duration = Duration::from_secs(30 * 60);

    pub async fn start(
        paths: &[PathBuf],
        address: IpAddr,
        callbacks: PhoneShareCallbacks,
    ) -> Result<Self, SharingError> {
        if paths.is_empty() {
            return Err(SharingError::InvalidInput("Nothing to offer.".into()));
        }
        let mut files = Vec::with_capacity(paths.len());
        for p in paths {
            let meta = fs::metadata(p).await?;
            if !meta.is_file() {
                return Err(SharingError::InvalidInput(format!(
                    "Not a file: {}",
                    p.display()
                )));
            }
            let name = p
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| "file".to_string());
            files.push(PhoneFile {
                path: p.clone(),
                name,
                length: meta.len(),
            });
        }
        Self::open(address, files, None, Arc::new(NoopSharingSystem), callbacks).await
    }

    pub async fn start_receiving(
        address: IpAddr,
        folder: PathBuf,
        system: Arc<dyn SharingSystem>,
        callbacks: PhoneShareCallbacks,
    ) -> Result<Self, SharingError> {
        Self::open(address, Vec::new(), Some(folder), system, callbacks).await
    }

    async fn open(
        address: IpAddr,
        files: Vec<PhoneFile>,
        inbox: Option<PathBuf>,
        system: Arc<dyn SharingSystem>,
        callbacks: PhoneShareCallbacks,
    ) -> Result<Self, SharingError> {
        let bind_addr = SocketAddr::new(address, 0);
        let sock = Socket::new(
            Domain::for_address(bind_addr),
            Type::STREAM,
            Some(Protocol::TCP),
        )?;
        sock.set_reuse_address(true)?;
        sock.set_nonblocking(true)?;
        sock.bind(&SockAddr::from(bind_addr))?;
        sock.listen(Self::MAX_CLIENTS as i32)?;
        let listener = TcpListener::from_std(sock.into())?;
        let port = listener.local_addr()?.port();

        let mut token_bytes = [0u8; 16];
        rand::rng().fill_bytes(&mut token_bytes);
        let token = base64url_encode(&token_bytes);

        let host = match address {
            IpAddr::V6(v6) => format!("[{v6}]"),
            IpAddr::V4(v4) => v4.to_string(),
        };
        let authority = format!("{host}:{port}");
        let url = format!("http://{authority}/{token}/");
        let delivered = vec![false; files.len()];

        let inner = Arc::new(PhoneShareInner {
            token,
            url,
            authority,
            port,
            is_loopback: address.is_loopback(),
            files,
            inbox,
            system,
            callbacks,
            delivered: Mutex::new(delivered),
            received: Mutex::new(Vec::new()),
            sessions: Mutex::new(HashMap::new()),
            asking: Arc::new(AsyncMutex::new(())),
            clients_by_ip: Mutex::new((HashMap::new(), HashMap::new())),
            pending_ask_by_ip: Mutex::new(HashSet::new()),
            slots: Arc::new(Semaphore::new(Self::MAX_CLIENTS)),
        });

        let cancel = CancelToken::new();

        // Enforce 30-minute maximum server lifetime.
        let c_life = cancel.clone();
        tokio::spawn(async move {
            tokio::select! {
                _ = c_life.cancelled() => {}
                _ = tokio::time::sleep(Self::MAX_SERVER_LIFETIME) => {
                    c_life.cancel();
                }
            }
        });

        let inner_cl = Arc::clone(&inner);
        let c_accept = cancel.clone();
        tokio::spawn(async move {
            Self::accept_loop(inner_cl, listener, c_accept).await;
        });

        Ok(Self { inner, cancel })
    }

    pub fn url(&self) -> &str {
        &self.inner.url
    }

    pub fn token(&self) -> &str {
        &self.inner.token
    }

    pub fn files(&self) -> &[PhoneFile] {
        &self.inner.files
    }

    pub fn is_receiving(&self) -> bool {
        self.inner.inbox.is_some()
    }

    pub fn all_delivered(&self) -> bool {
        self.inner
            .delivered
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .iter()
            .all(|&d| d)
    }

    pub fn received_files(&self) -> Vec<PathBuf> {
        self.inner
            .received
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone()
    }

    pub fn stop(&self) {
        self.cancel.cancel();
        self.inner
            .sessions
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clear();
    }

    async fn accept_loop(inner: Arc<PhoneShareInner>, listener: TcpListener, cancel: CancelToken) {
        loop {
            let (stream, remote) = tokio::select! {
                _ = cancel.cancelled() => return,
                res = listener.accept() => match res {
                    Ok(v) => v,
                    Err(_) => continue,
                },
            };

            let Ok(permit) = Arc::clone(&inner.slots).try_acquire_owned() else {
                drop(stream);
                continue;
            };
            let remote_ip = remote.ip();
            if !try_acquire_ip_slot(&inner.clients_by_ip, remote_ip) {
                drop(stream);
                drop(permit);
                continue;
            }

            let inner_cl = Arc::clone(&inner);
            let c_conn = cancel.clone();
            tokio::spawn(async move {
                let ip_guard = IpSlotGuard {
                    inner: Arc::clone(&inner_cl),
                    ip: remote_ip,
                    pre_token_released: AtomicBool::new(false),
                };
                let _permit = permit;
                if let Err(e) = Self::serve_conn(inner_cl, stream, remote_ip, &ip_guard, c_conn).await
                    && !matches!(e.kind(), io::ErrorKind::UnexpectedEof | io::ErrorKind::ConnectionReset | io::ErrorKind::BrokenPipe | io::ErrorKind::TimedOut)
                {
                    Diag::log(&format!("Phone link: {e}"));
                }
            });
        }
    }

    async fn serve_conn(
        inner: Arc<PhoneShareInner>,
        mut stream: TcpStream,
        remote_ip: IpAddr,
        ip_guard: &IpSlotGuard,
        cancel: CancelToken,
    ) -> io::Result<()> {
        let _ = stream.set_nodelay(true);
        let head_res = tokio::select! {
            _ = cancel.cancelled() => return Ok(()),
            _ = tokio::time::sleep(Self::HEADER_TIMEOUT) => return Ok(()),
            r = read_head(&mut stream) => r?,
        };
        let Some((head_bytes, rest)) = head_res else {
            return Ok(());
        };

        let mut headers_buf = [httparse::EMPTY_HEADER; 64];
        let mut req = httparse::Request::new(&mut headers_buf);
        let parsed = req.parse(&head_bytes);
        let (Some(method), Some(target), Some(ver)) = (
            req.method,
            req.path,
            req.version,
        ) else {
            Self::write_response(
                &mut stream,
                400,
                "Bad Request",
                "text/plain; charset=utf-8",
                b"Bad request",
                false,
                &cancel,
            )
            .await?;
            return Ok(());
        };
        if !matches!(parsed, Ok(httparse::Status::Complete(_))) || !matches!(ver, 0 | 1) {
            Self::write_response(
                &mut stream,
                400,
                "Bad Request",
                "text/plain; charset=utf-8",
                b"Bad request",
                false,
                &cancel,
            )
            .await?;
            return Ok(());
        }

        let Some(headers) = Self::try_parse_headers(req.headers) else {
            Self::write_response(
                &mut stream,
                400,
                "Bad Request",
                "text/plain; charset=utf-8",
                b"Bad request",
                false,
                &cancel,
            )
            .await?;
            return Ok(());
        };
        let host_header = header_val(&headers, "Host");
        let Some(host_header) = host_header.filter(|h| Self::is_allowed_host(&inner, h)) else {
            Self::write_response(
                &mut stream,
                400,
                "Bad Request",
                "text/plain; charset=utf-8",
                b"Bad host",
                false,
                &cancel,
            )
            .await?;
            return Ok(());
        };

        let head_only = method == "HEAD";
        if method == "POST" && !Self::is_allowed_post_origin(&headers, &host_header) {
            Self::write_response(
                &mut stream,
                403,
                "Forbidden",
                "text/plain; charset=utf-8",
                b"Cross-origin request rejected",
                false,
                &cancel,
            )
            .await?;
            return Ok(());
        }
        let route = Self::route(
            target,
            &inner.token,
            inner.files.len(),
            inner.inbox.is_some(),
        );
        if route.kind != RouteKind::NotFound {
            // Promote out of the stricter pre-token cap once token matches, while keeping the post-token per-IP cap active.
            ip_guard.release_pre_token();
        }

        if method == "POST" && route.kind == RouteKind::Ask {
            let yes = Self::ask_async(
                &inner,
                &mut stream,
                &headers,
                rest.is_empty(),
                remote_ip,
                &cancel,
            )
            .await;
            let (status, reason, body): (u16, &str, &[u8]) = if yes {
                (200, "OK", b"Accepted")
            } else {
                (403, "Forbidden", b"Declined on the computer")
            };
            Self::write_response(
                &mut stream,
                status,
                reason,
                "text/plain; charset=utf-8",
                body,
                false,
                &cancel,
            )
            .await?;
            return Ok(());
        }

        if method == "POST" && route.kind == RouteKind::Upload {
            Self::receive_file_async(&inner, &mut stream, &headers, &rest, remote_ip, &cancel)
                .await?;
            return Ok(());
        }

        if method != "GET" && !head_only {
            Self::write_response(
                &mut stream,
                405,
                "Method Not Allowed",
                "text/plain; charset=utf-8",
                b"Not allowed",
                false,
                &cancel,
            )
            .await?;
            return Ok(());
        }

        match route.kind {
            RouteKind::Page => {
                if let Some(ref cb) = inner.callbacks.on_visited {
                    cb();
                }
                let page = if inner.inbox.is_some() {
                    Self::receive_page_html(&inner.token)
                } else {
                    Self::page_html(&inner.files, &inner.token)
                };
                Self::write_response(
                    &mut stream,
                    200,
                    "OK",
                    "text/html; charset=utf-8",
                    page.as_bytes(),
                    head_only,
                    &cancel,
                )
                .await?;
            }
            RouteKind::Script => {
                Self::write_response(
                    &mut stream,
                    200,
                    "OK",
                    "text/javascript; charset=utf-8",
                    Self::send_script_js().as_bytes(),
                    head_only,
                    &cancel,
                )
                .await?;
            }
            RouteKind::Download | RouteKind::View => {
                let idx = route.file.unwrap_or(0);
                let range = header_val(&headers, "Range");
                Self::send_file_async(
                    &inner,
                    &mut stream,
                    idx,
                    route.kind == RouteKind::View,
                    range.as_deref(),
                    head_only,
                    &cancel,
                )
                .await?;
            }
            _ => {
                Self::write_response(
                    &mut stream,
                    404,
                    "Not Found",
                    "text/plain; charset=utf-8",
                    b"Not found",
                    head_only,
                    &cancel,
                )
                .await?;
            }
        }
        Ok(())
    }

    /// Splits duplicate headers the way C# `TryParseHeaders` does: a repeated single-value or `X-` header
    /// is a bad request, any other repeat keeps its first value.
    fn try_parse_headers(parsed: &[httparse::Header<'_>]) -> Option<Vec<(String, String)>> {
        let mut headers: Vec<(String, String)> = Vec::with_capacity(parsed.len());
        for h in parsed {
            let name = h.name.trim();
            if name.is_empty() || name.chars().any(|c| c.is_whitespace() || c.is_control()) {
                return None;
            }
            if headers.iter().any(|(k, _)| k.eq_ignore_ascii_case(name)) {
                if Self::SINGLE_VALUE_HEADERS.iter().any(|s| s.eq_ignore_ascii_case(name))
                    || name.as_bytes().get(..2).is_some_and(|x| x.eq_ignore_ascii_case(b"x-"))
                {
                    return None;
                }
                continue;
            }
            headers.push((
                name.to_string(),
                String::from_utf8_lossy(h.value).trim().to_string(),
            ));
        }
        Some(headers)
    }

    fn is_allowed_host(inner: &PhoneShareInner, host: &str) -> bool {
        if host.trim().is_empty() {
            return false;
        }
        if host.eq_ignore_ascii_case(&inner.authority) {
            return true;
        }
        let port = inner.port;
        inner.is_loopback
            && [
                format!("localhost:{port}"),
                format!("127.0.0.1:{port}"),
                format!("[::1]:{port}"),
            ]
            .iter()
            .any(|own| host.eq_ignore_ascii_case(own))
    }

    fn is_allowed_post_origin(headers: &[(String, String)], validated_host: &str) -> bool {
        if let Some(origin) = header_val(headers, "Origin").filter(|v| !v.is_empty())
            && !origin.eq_ignore_ascii_case(&format!("http://{validated_host}"))
        {
            return false;
        }
        if let Some(fetch_site) = header_val(headers, "Sec-Fetch-Site").filter(|v| !v.is_empty())
            && !fetch_site.eq_ignore_ascii_case("same-origin")
            && !fetch_site.eq_ignore_ascii_case("none")
        {
            return false;
        }
        true
    }

    async fn ask_async(
        inner: &Arc<PhoneShareInner>,
        stream: &mut TcpStream,
        headers: &[(String, String)],
        empty_body: bool,
        remote_ip: IpAddr,
        cancel: &CancelToken,
    ) -> bool {
        let session = header_val(headers, "X-Session");
        let Some(session_id) = session.filter(|s| is_session(Some(s))) else {
            return false;
        };
        let Some(ref ask_cb) = inner.callbacks.ask else {
            return false;
        };
        let raw_name = header_val(headers, "X-Name").unwrap_or_default();
        let count = header_val(headers, "X-Count")
            .and_then(|v| v.parse::<usize>().ok())
            .unwrap_or(0);
        let bytes = header_val(headers, "X-Size")
            .and_then(|v| v.parse::<i64>().ok())
            .unwrap_or(-1);
        if !(1..=FileTransfer::MAX_FILES).contains(&count)
            || !(0..=FileTransfer::MAX_TOTAL_BYTES).contains(&bytes)
        {
            return false;
        }

        let first_name = FileTransfer::safe_file_name(Some(&percent_decode(&raw_name)));
        let mut approved_names = None;
        if let Some(raw_names) = header_val(headers, "X-Names").filter(|v| !v.is_empty()) {
            let segments: Vec<&str> = raw_names.split(',').filter(|s| !s.is_empty()).collect();
            if segments.len() == count && count <= 32 {
                let parsed: HashSet<String> = segments
                    .iter()
                    .map(|seg| name_key(&FileTransfer::safe_file_name(Some(&percent_decode(seg)))))
                    .collect();
                if parsed.contains(&name_key(&first_name)) {
                    approved_names = Some(parsed);
                }
            }
        }

        let mut _own_pending = None;
        let (mut rx, expires_at) = {
            let mut sessions = inner.sessions.lock().unwrap_or_else(|p| p.into_inner());
            let now = Instant::now();
            Self::prune_expired_sessions(&mut sessions, now);
            if let Some(existing) = sessions.get(&session_id) {
                if existing.client_ip != remote_ip || existing.retired {
                    return false;
                }
                (existing.answer_rx.clone(), existing.expires_at)
            } else {
                let from_ip = sessions
                    .values()
                    .filter(|s| !s.retired && s.client_ip == remote_ip)
                    .count();
                if sessions.len() >= Self::MAX_SESSIONS || from_ip >= Self::MAX_SESSIONS_PER_IP {
                    return false;
                }
                // At most 1 pending /ask per IP.
                if !inner
                    .pending_ask_by_ip
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .insert(remote_ip)
                {
                    return false;
                }
                _own_pending = Some(PendingAskGuard {
                    inner: Arc::clone(inner),
                    ip: remote_ip,
                });
                let device = Self::device_name(header_val(headers, "User-Agent").as_deref());
                let request = PhoneRequest {
                    first_name: first_name.clone(),
                    count,
                    bytes,
                    device,
                };
                let (tx, rx) = watch::channel(None::<bool>);
                let expires_at = now + Self::RECEIVE_SESSION_LIFETIME;
                sessions.insert(
                    session_id.clone(),
                    SessionState {
                        id: session_id.clone(),
                        client_ip: remote_ip,
                        answer_rx: rx.clone(),
                        approved_first_name: first_name,
                        approved_names,
                        approved_files: count,
                        expires_at,
                        retired_at: None,
                        remaining_files: count,
                        remaining_bytes: bytes,
                        retired: false,
                    },
                );

                let asking = Arc::clone(&inner.asking);
                let cb = Arc::clone(ask_cb);
                let c = cancel.clone();
                tokio::spawn(async move {
                    let ans = tokio::select! {
                        _ = c.cancelled() => false,
                        _guard = asking.lock() => {
                            if c.is_cancelled() {
                                false
                            } else {
                                cb(request).await
                            }
                        }
                    };
                    let _ = tx.send(Some(ans));
                });
                (rx, expires_at)
            }
        };

        // The phone left (or the server stops) before anyone answered: the session is over.
        let retire_unanswered = || {
            let mut sessions = inner.sessions.lock().unwrap_or_else(|p| p.into_inner());
            if let Some(cur) = sessions.get_mut(&session_id)
                && cur.expires_at == expires_at
                && cur.answer_rx.borrow().is_none()
            {
                cur.retired = true;
                cur.retired_at = Some(Instant::now());
            }
        };
        let mut watch_disconnect = empty_body && rx.borrow().is_none();
        let mut probe = [0u8; 1];
        loop {
            let answered = *rx.borrow_and_update();
            if let Some(allowed) = answered {
                if !allowed {
                    let mut sessions = inner.sessions.lock().unwrap_or_else(|p| p.into_inner());
                    if let Some(cur) = sessions.get_mut(&session_id)
                        && cur.expires_at == expires_at
                    {
                        cur.retired_at.get_or_insert_with(Instant::now);
                    }
                }
                return allowed;
            }
            tokio::select! {
                _ = cancel.cancelled() => {
                    retire_unanswered();
                    return false;
                }
                res = rx.changed() => {
                    if res.is_err() {
                        return false;
                    }
                }
                read = stream.read(&mut probe), if watch_disconnect => {
                    if matches!(read, Ok(n) if n > 0) {
                        watch_disconnect = false;
                    } else {
                        retire_unanswered();
                        return false;
                    }
                }
            }
        }
    }

    fn prune_expired_sessions(sessions: &mut HashMap<String, SessionState>, now: Instant) {
        sessions.retain(|_, state| {
            state.expires_at > now
                && !(state.retired
                    && state.retired_at.is_some_and(|r| {
                        now.saturating_duration_since(r) >= Self::RETIRED_SESSION_EVICT_AGE
                    }))
        });
        // If still at capacity, evict the oldest retired or declined session so MaxSessions can't stay permanently full.
        if sessions.len() >= Self::MAX_SESSIONS {
            let evictable = sessions
                .values()
                .filter(|s| s.retired || s.declined())
                .min_by_key(|s| s.retired_at.unwrap_or(s.expires_at))
                .map(|s| s.id.clone());
            if let Some(id) = evictable {
                sessions.remove(&id);
            }
        }
    }

    fn is_allowed_follow_up_file(name: &str, state: &SessionState) -> bool {
        if let Some(names) = &state.approved_names
            && !names.contains(&name_key(name))
        {
            return false;
        }
        if !SharingGuards::is_dangerous_or_extensionless_file(Some(name)) {
            return true;
        }
        // Never allow sneaking a dangerous or extensionless file behind a safe approved first filename,
        // nor switching to a different dangerous extension (e.g. approving data.bin and uploading payload.exe).
        if !SharingGuards::is_dangerous_or_extensionless_file(Some(&state.approved_first_name)) {
            return false;
        }
        fn extension(name: &str) -> String {
            let name = name.trim_end_matches(['.', ' ']);
            name.rfind('.').map_or("", |dot| &name[dot..]).to_lowercase()
        }
        extension(&state.approved_first_name) == extension(name)
    }

    fn try_reserve_upload<'a>(
        inner: &'a PhoneShareInner,
        session: Option<&str>,
        remote_ip: IpAddr,
        file_length: i64,
        name: &str,
    ) -> Option<UploadReservation<'a>> {
        if !is_session(session) || !(0..=FileTransfer::MAX_TOTAL_BYTES).contains(&file_length) {
            return None;
        }
        let session_id = session.unwrap();
        let mut sessions = inner.sessions.lock().unwrap_or_else(|p| p.into_inner());
        Self::prune_expired_sessions(&mut sessions, Instant::now());
        let state = sessions.get_mut(session_id)?;
        if state.retired || state.client_ip != remote_ip {
            return None;
        }
        if *state.answer_rx.borrow() != Some(true) {
            return None;
        }
        if state.remaining_files == state.approved_files {
            let matches = if cfg!(windows) {
                name.to_lowercase() == state.approved_first_name.to_lowercase()
            } else {
                name == state.approved_first_name
            };
            if !matches {
                return None;
            }
        }
        if !Self::is_allowed_follow_up_file(name, state) {
            return None;
        }
        if state.remaining_files < 1 || state.remaining_bytes < file_length {
            return None;
        }
        state.remaining_files -= 1;
        state.remaining_bytes -= file_length;
        Some(UploadReservation {
            inner,
            session_id: state.id.clone(),
            expires_at: state.expires_at,
            file_length,
            saved: false,
        })
    }

    async fn receive_file_async(
        inner: &Arc<PhoneShareInner>,
        stream: &mut TcpStream,
        headers: &[(String, String)],
        rest: &[u8],
        remote_ip: IpAddr,
        cancel: &CancelToken,
    ) -> io::Result<()> {
        let len_opt = if header_val(headers, "Transfer-Encoding").is_some() {
            None
        } else {
            header_val(headers, "Content-Length").and_then(|v| v.parse::<u64>().ok())
        };
        let Some(length) = len_opt.filter(|&l| {
            l <= FileTransfer::MAX_TOTAL_BYTES as u64 && (rest.len() as u64) <= l
        }) else {
            Self::write_response(
                stream,
                411,
                "Length Required",
                "text/plain; charset=utf-8",
                b"The size of the file is missing",
                false,
                cancel,
            )
            .await?;
            return Ok(());
        };

        let raw_name = header_val(headers, "X-Name").unwrap_or_default();
        let name = FileTransfer::safe_file_name(Some(&percent_decode(&raw_name)));
        let session = header_val(headers, "X-Session");
        let Some(reservation) =
            Self::try_reserve_upload(inner, session.as_deref(), remote_ip, length as i64, &name)
        else {
            Self::write_response(
                stream,
                403,
                "Forbidden",
                "text/plain; charset=utf-8",
                b"Not accepted on the computer",
                false,
                cancel,
            )
            .await?;
            return Ok(());
        };

        let lifetime = cancel.child_token();
        let expires_at = reservation.expires_at;
        let deadline_cancel = lifetime.clone();
        let deadline_task = tokio::spawn(async move {
            tokio::select! {
                _ = deadline_cancel.cancelled() => {}
                _ = tokio::time::sleep_until(tokio::time::Instant::from_std(expires_at)) => {
                    deadline_cancel.cancel();
                }
            }
        });

        let folder = inner.inbox.as_ref().expect("upload only in receiving mode");
        if SecurityGuards::is_link(folder) {
            deadline_task.abort();
            Self::write_response(
                stream,
                403,
                "Forbidden",
                "text/plain; charset=utf-8",
                b"Invalid destination folder",
                false,
                cancel,
            )
            .await?;
            return Ok(());
        }
        if !FileTransfer::has_room(folder, length as i64, inner.system.as_ref()) {
            deadline_task.abort();
            Self::write_response(
                stream,
                507,
                "Insufficient Storage",
                "text/plain; charset=utf-8",
                b"Not enough space on the computer",
                false,
                &lifetime,
            )
            .await?;
            return Ok(());
        }

        let (path, std_file) = {
            let _lock = inner.received.lock().unwrap_or_else(|p| p.into_inner());
            std::fs::create_dir_all(folder)?;
            let path = FileTransfer::unique_path(folder, &name)?;
            if SecurityGuards::is_link(&path) {
                return Err(io::Error::other("Refusing to write through a symlink."));
            }
            let f = std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&path)?;
            (path, f)
        };

        let mut partial_guard = PartialFileGuard {
            path: Some(path.clone()),
        };
        let mut output = File::from_std(std_file);
        if !rest.is_empty() {
            output.write_all(rest).await?;
        }
        let mut got = rest.len() as u64;
        let mut reported = 0u64;
        let mut buf = vec![0u8; 64 * 1024];

        while got < length {
            let to_read = ((length - got) as usize).min(buf.len());
            let n = tokio::select! {
                _ = lifetime.cancelled() => {
                    deadline_task.abort();
                    return Ok(());
                }
                _ = tokio::time::sleep(Self::BODY_TIMEOUT) => {
                    deadline_task.abort();
                    return Ok(());
                }
                res = stream.read(&mut buf[..to_read]) => res?,
            };
            if n == 0 {
                deadline_task.abort();
                return Ok(());
            }
            output.write_all(&buf[..n]).await?;
            got += n as u64;
            if got - reported >= 256 * 1024 {
                reported = got;
                if let Some(ref cb) = inner.callbacks.on_receiving {
                    cb(&name, got, length);
                }
            }
        }
        output.flush().await?;
        drop(output);

        // Disarm cleanup guard only after full file is flushed to disk.
        partial_guard.path = None;
        FileTransfer::mark_from_internet(&path);
        {
            let mut rec = inner.received.lock().unwrap_or_else(|p| p.into_inner());
            rec.push(path.clone());
        }
        reservation.commit();
        if let Some(ref cb) = inner.callbacks.on_received {
            cb(&path);
        }
        let res = Self::write_response(
            stream,
            200,
            "OK",
            "text/plain; charset=utf-8",
            b"Saved",
            false,
            &lifetime,
        )
        .await;
        deadline_task.abort();
        res?;
        Ok(())
    }

    async fn send_file_async(
        inner: &Arc<PhoneShareInner>,
        stream: &mut TcpStream,
        index: usize,
        inline: bool,
        range: Option<&str>,
        head_only: bool,
        cancel: &CancelToken,
    ) -> io::Result<()> {
        let file = &inner.files[index];
        let Ok(mut source) = File::open(&file.path).await else {
            Self::write_response(
                stream,
                410,
                "Gone",
                "text/plain; charset=utf-8",
                b"This file is no longer there",
                head_only,
                cancel,
            )
            .await?;
            return Ok(());
        };

        let length = source.metadata().await?.len();
        let (from, to, partial) = if let Some(r_hdr) = range {
            if let Some((f, t)) = Self::try_parse_range(r_hdr, length) {
                (f, t, true)
            } else {
                let hdrs = [
                    ("Content-Range".to_string(), format!("bytes */{length}")),
                    ("Content-Length".to_string(), "0".to_string()),
                ];
                Self::write_headers(stream, 416, "Range Not Satisfiable", &hdrs, cancel).await?;
                return Ok(());
            }
        } else {
            (0, length.saturating_sub(1), false)
        };

        let content_type = if inline {
            Self::viewable_mime(&file.name).unwrap_or("application/octet-stream")
        } else {
            "application/octet-stream"
        };
        let content_len = if length == 0 { 0 } else { to - from + 1 };
        let mut hdrs = vec![
            ("Content-Type".to_string(), content_type.to_string()),
            ("Content-Length".to_string(), content_len.to_string()),
            (
                "Content-Disposition".to_string(),
                Self::disposition(&file.name, inline),
            ),
            ("Accept-Ranges".to_string(), "bytes".to_string()),
            (
                "Content-Security-Policy".to_string(),
                "default-src 'none'; sandbox".to_string(),
            ),
            ("Referrer-Policy".to_string(), "no-referrer".to_string()),
            (
                "Cross-Origin-Resource-Policy".to_string(),
                "same-origin".to_string(),
            ),
            ("X-Frame-Options".to_string(), "DENY".to_string()),
        ];
        if partial {
            hdrs.push((
                "Content-Range".to_string(),
                format!("bytes {from}-{to}/{length}"),
            ));
        }

        Self::write_headers(
            stream,
            if partial { 206 } else { 200 },
            if partial { "Partial Content" } else { "OK" },
            &hdrs,
            cancel,
        )
        .await?;

        if head_only || length == 0 {
            if !head_only && length == 0 {
                Self::mark_delivered(inner, index);
            }
            return Ok(());
        }

        source.seek(io::SeekFrom::Start(from)).await?;
        let mut buf = vec![0u8; 64 * 1024];
        let mut left = to - from + 1;
        let mut sent = 0u64;
        let mut reported = 0u64;
        while left > 0 {
            let to_read = (left as usize).min(buf.len());
            let n = source.read(&mut buf[..to_read]).await?;
            if n == 0 {
                break;
            }
            tokio::select! {
                _ = cancel.cancelled() => return Ok(()),
                _ = tokio::time::sleep(Self::WRITE_TIMEOUT) => {
                    return Err(io::Error::new(io::ErrorKind::TimedOut, "Write timed out"));
                }
                res = stream.write_all(&buf[..n]) => res?,
            }
            left -= n as u64;
            sent += n as u64;
            if sent - reported >= 256 * 1024 {
                reported = sent;
                if let Some(ref cb) = inner.callbacks.on_sending {
                    cb(index, from + sent);
                }
            }
        }
        stream.flush().await?;
        if left == 0 && from == 0 && to == length - 1 {
            Self::mark_delivered(inner, index);
        }
        Ok(())
    }

    fn mark_delivered(inner: &PhoneShareInner, index: usize) {
        {
            let mut del = inner.delivered.lock().unwrap_or_else(|p| p.into_inner());
            if index < del.len() {
                del[index] = true;
            }
        }
        if let Some(ref cb) = inner.callbacks.on_delivered {
            cb(index);
        }
    }

    async fn write_response(
        stream: &mut TcpStream,
        status: u16,
        reason: &str,
        content_type: &str,
        body: &[u8],
        head_only: bool,
        cancel: &CancelToken,
    ) -> io::Result<()> {
        let headers = [
            ("Content-Type".to_string(), content_type.to_string()),
            ("Content-Length".to_string(), body.len().to_string()),
            (
                "Content-Security-Policy".to_string(),
                "default-src 'none'; style-src 'unsafe-inline'; script-src 'self'; connect-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'".to_string(),
            ),
            ("Referrer-Policy".to_string(), "no-referrer".to_string()),
            (
                "Cross-Origin-Resource-Policy".to_string(),
                "same-origin".to_string(),
            ),
            ("X-Frame-Options".to_string(), "DENY".to_string()),
        ];
        Self::write_headers(stream, status, reason, &headers, cancel).await?;
        if !head_only && !body.is_empty() {
            tokio::select! {
                _ = cancel.cancelled() => return Ok(()),
                _ = tokio::time::sleep(Self::WRITE_TIMEOUT) => {
                    return Err(io::Error::new(io::ErrorKind::TimedOut, "Write timed out"));
                }
                res = stream.write_all(body) => res?,
            }
            stream.flush().await?;
        }
        Ok(())
    }

    async fn write_headers(
        stream: &mut TcpStream,
        status: u16,
        reason: &str,
        headers: &[(String, String)],
        cancel: &CancelToken,
    ) -> io::Result<()> {
        let mut text = format!("HTTP/1.1 {status} {reason}\r\n");
        for (name, val) in headers {
            text.push_str(name);
            text.push_str(": ");
            text.push_str(val);
            text.push_str("\r\n");
        }
        text.push_str(
            "Cache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nConnection: close\r\n\r\n",
        );
        tokio::select! {
            _ = cancel.cancelled() => Ok(()),
            _ = tokio::time::sleep(Self::WRITE_TIMEOUT) => {
                Err(io::Error::new(io::ErrorKind::TimedOut, "Write timed out"))
            }
            res = stream.write_all(text.as_bytes()) => res,
        }
    }

    // ───────────── Pure Helpers ─────────────

    pub fn route(target: &str, token: &str, file_count: usize, receiving: bool) -> RouteResult {
        let clean_target = match target.find(['?', '#']) {
            Some(idx) => &target[..idx],
            None => target,
        };
        let segs: Vec<&str> = clean_target.split('/').collect();
        if segs.len() < 2 || !segs[0].is_empty() || !same_token(segs[1], token) {
            return RouteResult {
                kind: RouteKind::NotFound,
                file: None,
            };
        }
        if segs.len() == 2 || (segs.len() == 3 && segs[2].is_empty()) {
            return RouteResult {
                kind: RouteKind::Page,
                file: None,
            };
        }
        if receiving && segs.len() == 3 {
            match segs[2] {
                "app.js" => {
                    return RouteResult {
                        kind: RouteKind::Script,
                        file: None,
                    };
                }
                "u" => {
                    return RouteResult {
                        kind: RouteKind::Upload,
                        file: None,
                    };
                }
                "ask" => {
                    return RouteResult {
                        kind: RouteKind::Ask,
                        file: None,
                    };
                }
                _ => {}
            }
        }
        if segs.len() == 4
            && (segs[2] == "f" || segs[2] == "v")
            && segs[3].bytes().all(|b| b.is_ascii_digit())
            && !segs[3].is_empty()
            && let Ok(index) = segs[3].parse::<usize>()
            && index < file_count
        {
            return RouteResult {
                kind: if segs[2] == "f" {
                    RouteKind::Download
                } else {
                    RouteKind::View
                },
                file: Some(index),
            };
        }
        RouteResult {
            kind: RouteKind::NotFound,
            file: None,
        }
    }

    pub fn try_parse_range(header: &str, length: u64) -> Option<(u64, u64)> {
        if length == 0 || !header.get(..6).is_some_and(|p| p.eq_ignore_ascii_case("bytes=")) {
            return None;
        }
        let spec = header[6..].trim();
        if spec.contains(',') {
            return None;
        }
        let (a_raw, b_raw) = spec.split_once('-')?;
        let a = a_raw.trim();
        let b = b_raw.trim();
        if a.is_empty() {
            if b.is_empty() || !b.bytes().all(|c| c.is_ascii_digit()) {
                return None;
            }
            let suffix: u64 = b.parse().ok()?;
            if suffix == 0 {
                return None;
            }
            let from = length.saturating_sub(suffix);
            return Some((from, length - 1));
        }
        if !a.bytes().all(|c| c.is_ascii_digit()) {
            return None;
        }
        let from: u64 = a.parse().ok()?;
        if from >= length {
            return None;
        }
        if b.is_empty() {
            return Some((from, length - 1));
        }
        if !b.bytes().all(|c| c.is_ascii_digit()) {
            return None;
        }
        let to_parsed: u64 = b.parse().ok()?;
        if to_parsed < from {
            return None;
        }
        Some((from, to_parsed.min(length - 1)))
    }

    pub fn device_name(user_agent: Option<&str>) -> String {
        let ua = user_agent.unwrap_or("");
        if ua.contains("iPhone") {
            return "iPhone".to_string();
        }
        if ua.contains("iPad") {
            return "iPad".to_string();
        }
        if let Some(android) = ua.find("Android") {
            let slice_end = ua[android..]
                .find(')')
                .map(|off| android + off)
                .unwrap_or(ua.len());
            let parts: Vec<&str> = ua[android..slice_end]
                .split(';')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .collect();
            let mut model = parts.get(1).copied().unwrap_or("").to_string();
            if model.starts_with("Mobile") || model.starts_with("wv") {
                model.clear();
            }
            let cleaned: String = model
                .chars()
                .filter(|c| c.is_ascii_alphanumeric() || matches!(c, ' ' | '-' | '_' | '.'))
                .collect();
            let trimmed = cleaned.trim();
            let final_model: String = trimmed.chars().take(24).collect();
            let tablet = !ua.contains("Mobile");
            let kind = if tablet {
                "Android tablet"
            } else {
                "Android phone"
            };
            return if final_model.len() > 1 {
                format!("{kind} ({final_model})")
            } else {
                kind.to_string()
            };
        }
        if ua.contains("Macintosh") {
            return "A Mac".to_string();
        }
        if ua.contains("Windows") {
            return "A Windows PC".to_string();
        }
        if ua.contains("Linux") || ua.contains("CrOS") {
            return "A computer".to_string();
        }
        "A phone".to_string()
    }

    pub fn disposition(name: &str, inline: bool) -> String {
        let ascii: String = name
            .chars()
            .map(|c| {
                if (' '..'\x7f').contains(&c) && c != '"' && c != '\\' {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        let kind = if inline { "inline" } else { "attachment" };
        format!(
            "{kind}; filename=\"{ascii}\"; filename*=UTF-8''{}",
            percent_encode_utf8(name)
        )
    }

    pub fn viewable_mime(name: &str) -> Option<&'static str> {
        let dot = name.rfind('.')?;
        let ext = &name[dot..];
        if ext.eq_ignore_ascii_case(".jpg") || ext.eq_ignore_ascii_case(".jpeg") {
            Some("image/jpeg")
        } else if ext.eq_ignore_ascii_case(".png") {
            Some("image/png")
        } else if ext.eq_ignore_ascii_case(".gif") {
            Some("image/gif")
        } else if ext.eq_ignore_ascii_case(".webp") {
            Some("image/webp")
        } else if ext.eq_ignore_ascii_case(".heic") {
            Some("image/heic")
        } else if ext.eq_ignore_ascii_case(".mp4") {
            Some("video/mp4")
        } else if ext.eq_ignore_ascii_case(".m4v") {
            Some("video/x-m4v")
        } else if ext.eq_ignore_ascii_case(".mov") {
            Some("video/quicktime")
        } else if ext.eq_ignore_ascii_case(".mp3") {
            Some("audio/mpeg")
        } else if ext.eq_ignore_ascii_case(".m4a") {
            Some("audio/mp4")
        } else if ext.eq_ignore_ascii_case(".pdf") {
            Some("application/pdf")
        } else if ext.eq_ignore_ascii_case(".txt") {
            Some("text/plain; charset=utf-8")
        } else {
            None
        }
    }

    pub fn size_string(bytes: u64) -> String {
        const KB: u64 = 1024;
        const MB: u64 = 1024 * 1024;
        const GB: u64 = 1024 * 1024 * 1024;
        if bytes < KB {
            format!("{bytes} B")
        } else if bytes < MB {
            format!("{} KB", format_trimmed(bytes as f64 / KB as f64, 1))
        } else if bytes < GB {
            format!("{} MB", format_trimmed(bytes as f64 / MB as f64, 1))
        } else {
            format!("{} GB", format_trimmed(bytes as f64 / GB as f64, 2))
        }
    }

    pub fn page_html(files: &[PhoneFile], token: &str) -> String {
        let total: u64 = files.iter().map(|f| f.length).sum();
        let count_str = if files.len() == 1 {
            "1 file".to_string()
        } else {
            format!("{} files", files.len())
        };
        let mut html = String::new();
        html.push_str("<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\">");
        html.push_str("<meta name=\"viewport\" content=\"width=device-width,initial-scale=1\"><meta name=\"robots\" content=\"noindex\">");
        html.push_str("<title>Holm</title><style>");
        html.push_str(":root{color-scheme:dark}body{margin:0;padding:28px 16px;background:#000;color:#fff;");
        html.push_str("font:16px -apple-system,system-ui,'Segoe UI',Roboto,sans-serif}h1{font-size:24px;margin:0 0 4px}");
        html.push_str("p{color:#a6a6a6;margin:0 0 22px}ul{list-style:none;margin:0;padding:0}");
        html.push_str("li{display:flex;align-items:center;gap:10px;background:#1c1c1e;border-radius:16px;padding:14px 14px 14px 16px;margin-bottom:10px}");
        html.push_str(".n{flex:1;min-width:0;overflow-wrap:anywhere}.s{display:block;color:#a6a6a6;font-size:13px;margin-top:2px}");
        html.push_str("a{background:#0a84ff;color:#fff;text-decoration:none;border-radius:18px;padding:8px 14px;font-weight:600;font-size:14px;white-space:nowrap}");
        html.push_str("a.o{background:#3a3a3c}.note{margin:22px 0 0;font-size:13px}");
        html.push_str("</style></head><body><h1>Files from Holm</h1><p>");
        html.push_str(&count_str);
        html.push_str(" · ");
        html.push_str(&Self::size_string(total));
        html.push_str("</p><ul>");
        for (i, file) in files.iter().enumerate() {
            html.push_str("<li><span class=\"n\">");
            html.push_str(&html_encode(&file.name));
            html.push_str("<span class=\"s\">");
            html.push_str(&Self::size_string(file.length));
            html.push_str("</span></span>");
            if Self::viewable_mime(&file.name).is_some() {
                html.push_str("<a class=\"o\" href=\"/");
                html.push_str(token);
                html.push_str("/v/");
                html.push_str(&i.to_string());
                html.push_str("\">Open</a>");
            }
            html.push_str("<a href=\"/");
            html.push_str(token);
            html.push_str("/f/");
            html.push_str(&i.to_string());
            html.push_str("\" download>Download</a></li>");
        }
        html.push_str("</ul><p class=\"note\">This page only works on the same Wi-Fi as the PC, and only until you're done there.</p></body></html>");
        html
    }

    pub fn receive_page_html(token: &str) -> String {
        format!(
            "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\">\
            <meta name=\"viewport\" content=\"width=device-width,initial-scale=1\"><meta name=\"robots\" content=\"noindex\">\
            <title>Holm</title><style>\
            :root{{color-scheme:dark}}body{{margin:0;padding:28px 16px;background:#000;color:#fff;\
            font:16px -apple-system,system-ui,'Segoe UI',Roboto,sans-serif}}h1{{font-size:24px;margin:0 0 4px}}\
            p{{color:#a6a6a6;margin:0 0 22px}}ul{{list-style:none;margin:22px 0 0;padding:0}}\
            li{{background:#1c1c1e;border-radius:16px;padding:14px 16px;margin-bottom:10px;overflow-wrap:anywhere}}\
            .s{{display:block;color:#a6a6a6;font-size:13px;margin-top:2px}}\
            label{{display:block;text-align:center;background:#0a84ff;color:#fff;border-radius:22px;padding:14px;font-weight:600;font-size:17px}}\
            input{{position:absolute;opacity:0;width:1px;height:1px}}.note{{margin:22px 0 0;font-size:13px}}\
            </style></head><body><h1>Send to your computer</h1><p>Photos, videos and files go to its Downloads folder.</p>\
            <label>Choose photos or files<input id=\"f\" type=\"file\" multiple></label><ul id=\"l\"></ul>\
            <p class=\"note\">This page only works on the same Wi-Fi as the computer, and only until you're done there.</p>\
            <script src=\"/{token}/app.js\"></script></body></html>"
        )
    }

    pub fn send_script_js() -> &'static str {
        r#"const input = document.getElementById('f'), list = document.getElementById('l');
const base = location.pathname.replace(/\/?$/, '/');
function newSession() {
  return Array.from(crypto.getRandomValues(new Uint8Array(16)), b => b.toString(16).padStart(2, '0')).join('');
}
let queue = Promise.resolve();
input.addEventListener('change', () => {
  const files = Array.from(input.files), rows = [];
  for (const file of files) {
    const row = document.createElement('li'), state = document.createElement('span');
    row.textContent = file.name;
    state.className = 's';
    state.textContent = 'Waiting for OK on the computer';
    row.appendChild(state);
    list.appendChild(row);
    rows.push(state);
  }
  input.value = '';
  if (files.length === 0) return;
  queue = queue.then(async () => {
    const session = newSession();
    if (!await ask(session, files)) { for (const state of rows) state.textContent = 'Declined on the computer'; return; }
    for (let i = 0; i < files.length; i++) await send(session, files[i], rows[i]);
  });
});
async function ask(session, files) {
  try {
    const headers = {
      'X-Session': session, 'X-Name': encodeURIComponent(files[0].name),
      'X-Count': String(files.length), 'X-Size': String(files.reduce((sum, f) => sum + f.size, 0))
    };
    if (files.length <= 32) headers['X-Names'] = files.map(f => encodeURIComponent(f.name)).join(',');
    const answer = await fetch(base + 'ask', { method: 'POST', headers });
    return answer.status === 200;
  } catch { return false; }
}
function send(session, file, state) {
  return new Promise(done => {
    const request = new XMLHttpRequest();
    request.open('POST', base + 'u');
    request.setRequestHeader('X-Session', session);
    request.setRequestHeader('X-Name', encodeURIComponent(file.name));
    request.upload.onprogress = e => { if (e.lengthComputable) state.textContent = Math.floor(e.loaded * 100 / e.total) + ' %'; };
    request.onload = () => { state.textContent = request.status === 200 ? 'On the computer ✓' : (request.responseText || 'Not sent'); done(); };
    request.onerror = () => { state.textContent = 'Not sent. Still on the same Wi-Fi?'; done(); };
    request.send(file);
  });
}"#
    }
}

/// Picks the best Wi-Fi or Ethernet LAN IPv4 address for PhoneShare.
pub struct LanAddress;

impl LanAddress {
    const VIRTUAL: &'static [&'static str] = &[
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

    /// A virtual, VPN or loopback adapter by its name or description: never a way to the phone or the LAN.
    pub fn is_virtual_adapter(name: &str, description: &str) -> bool {
        let combined = format!("{name} {description}").to_ascii_lowercase();
        Self::VIRTUAL.iter().any(|v| combined.contains(v))
    }

    fn is_physical(kind: LanInterfaceType) -> bool {
        matches!(
            kind,
            LanInterfaceType::Wireless80211
                | LanInterfaceType::Ethernet
                | LanInterfaceType::GigabitEthernet
                | LanInterfaceType::FastEthernetT
                | LanInterfaceType::FastEthernetFx
                | LanInterfaceType::Ethernet3Megabit
        )
    }

    pub fn pick(candidates: &[LanCandidate]) -> Option<IpAddr> {
        let mut wifi_match = None;
        let mut eth_match = None;
        for c in candidates {
            if !c.up || !c.has_gateway || !Self::is_physical(c.kind) {
                continue;
            }
            let IpAddr::V4(v4) = c.address else {
                continue;
            };
            if v4.is_loopback() || v4.octets()[0] == 169 && v4.octets()[1] == 254 {
                continue;
            }
            if Self::is_virtual_adapter(&c.name, &c.description) {
                continue;
            }
            if c.kind == LanInterfaceType::Wireless80211 {
                if wifi_match.is_none() {
                    wifi_match = Some(c.address);
                }
            } else if eth_match.is_none() {
                eth_match = Some(c.address);
            }
        }
        wifi_match.or(eth_match)
    }

    pub fn find(system: &dyn SharingSystem) -> Option<IpAddr> {
        Self::pick(&system.lan_candidates())
    }
}

struct PartialFileGuard {
    path: Option<PathBuf>,
}

impl Drop for PartialFileGuard {
    fn drop(&mut self) {
        if let Some(ref path) = self.path {
            let _ = std::fs::remove_file(path);
        }
    }
}

/// One connection's share of its address's two caps: the stricter one until its token matched, and the total.
struct IpSlotGuard {
    inner: Arc<PhoneShareInner>,
    ip: IpAddr,
    pre_token_released: AtomicBool,
}

fn release_ip_count(map: &mut HashMap<IpAddr, usize>, ip: IpAddr) {
    if let Some(cur) = map.get_mut(&ip) {
        if *cur <= 1 {
            map.remove(&ip);
        } else {
            *cur -= 1;
        }
    }
}

impl IpSlotGuard {
    fn release_pre_token(&self) {
        if self.pre_token_released.swap(true, Ordering::AcqRel) {
            return;
        }
        let mut maps = self.inner.clients_by_ip.lock().unwrap_or_else(|p| p.into_inner());
        release_ip_count(&mut maps.0, self.ip);
    }
}

impl Drop for IpSlotGuard {
    fn drop(&mut self) {
        self.release_pre_token();
        let mut maps = self.inner.clients_by_ip.lock().unwrap_or_else(|p| p.into_inner());
        release_ip_count(&mut maps.1, self.ip);
    }
}

type ClientsByIp = (HashMap<IpAddr, usize>, HashMap<IpAddr, usize>);

fn try_acquire_ip_slot(clients_by_ip: &Mutex<ClientsByIp>, ip: IpAddr) -> bool {
    let mut maps = clients_by_ip.lock().unwrap_or_else(|p| p.into_inner());
    let pre = maps.0.get(&ip).copied().unwrap_or(0);
    let total = maps.1.get(&ip).copied().unwrap_or(0);
    if pre >= PhoneShare::MAX_CLIENTS_PER_IP || total >= PhoneShare::MAX_CLIENTS_PER_IP_POST_TOKEN {
        return false;
    }
    maps.0.insert(ip, pre + 1);
    maps.1.insert(ip, total + 1);
    true
}

/// Frees an address's one waiting question when its request ends.
struct PendingAskGuard {
    inner: Arc<PhoneShareInner>,
    ip: IpAddr,
}

impl Drop for PendingAskGuard {
    fn drop(&mut self) {
        self.inner
            .pending_ask_by_ip
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .remove(&self.ip);
    }
}

/// How a file name is compared with the approved ones: without case on Windows.
fn name_key(name: &str) -> String {
    if cfg!(windows) {
        name.to_lowercase()
    } else {
        name.to_string()
    }
}

async fn read_head(stream: &mut TcpStream) -> io::Result<Option<(Vec<u8>, Vec<u8>)>> {
    let mut buf = vec![0u8; PhoneShare::MAX_HEADER];
    let mut filled = 0usize;
    while filled < buf.len() {
        let n = stream.read(&mut buf[filled..]).await?;
        if n == 0 {
            return Ok(None);
        }
        let start = filled.saturating_sub(3);
        filled += n;
        if let Some(pos) = buf[start..filled].windows(4).position(|w| w == b"\r\n\r\n") {
            let head_end = start + pos + 4;
            return Ok(Some((
                buf[..head_end].to_vec(),
                buf[head_end..filled].to_vec(),
            )));
        }
    }
    Ok(None)
}

fn header_val(headers: &[(String, String)], name: &str) -> Option<String> {
    headers
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(name))
        .map(|(_, v)| v.clone())
}

fn same_token(given: &str, token: &str) -> bool {
    verify_slices_are_equal(given.as_bytes(), token.as_bytes()).is_ok()
}

fn is_session(id: Option<&str>) -> bool {
    let Some(s) = id else {
        return false;
    };
    (16..=64).contains(&s.len())
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

fn format_trimmed(val: f64, decimals: usize) -> String {
    let s = format!("{val:.decimals$}");
    if s.contains('.') {
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    } else {
        s
    }
}

fn html_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for c in input.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(c),
        }
    }
    out
}

fn percent_encode_utf8(input: &str) -> String {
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

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let (Some(hi), Some(lo)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2]))
        {
            out.push((hi << 4) | lo);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8(out).unwrap_or_else(|_| input.to_string())
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::{Ipv4Addr, SocketAddrV4};
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

    struct MockSystem {
        free_bytes: Option<u64>,
    }

    impl SharingSystem for MockSystem {
        fn available_free_bytes(&self, _folder: &Path) -> Option<u64> {
            self.free_bytes
        }
        fn lan_candidates(&self) -> Vec<LanCandidate> {
            Vec::new()
        }
        fn ipv4_broadcast_targets(&self, _port: u16) -> Vec<SocketAddrV4> {
            Vec::new()
        }
    }

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "holm-phone-test-{name}-{}-{}",
            std::process::id(),
            rand::random::<u64>()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn route_send_vs_receive_and_constant_time_token() {
        assert_eq!(
            PhoneShare::route("/tok", "tok", 2, false),
            RouteResult {
                kind: RouteKind::Page,
                file: None
            }
        );
        assert_eq!(
            PhoneShare::route("/tok/?foo=1#bar", "tok", 2, false),
            RouteResult {
                kind: RouteKind::Page,
                file: None
            }
        );
        assert_eq!(
            PhoneShare::route("/tok/f/1", "tok", 2, false),
            RouteResult {
                kind: RouteKind::Download,
                file: Some(1)
            }
        );
        assert_eq!(
            PhoneShare::route("/tok/v/0", "tok", 2, false),
            RouteResult {
                kind: RouteKind::View,
                file: Some(0)
            }
        );
        assert_eq!(
            PhoneShare::route("/tok/f/99", "tok", 2, false).kind,
            RouteKind::NotFound
        );
        assert_eq!(
            PhoneShare::route("/wrong/f/0", "tok", 2, false).kind,
            RouteKind::NotFound
        );
        assert_eq!(
            PhoneShare::route("/tok/u", "tok", 0, false).kind,
            RouteKind::NotFound
        );
        assert_eq!(
            PhoneShare::route("/tok/u", "tok", 0, true).kind,
            RouteKind::Upload
        );
        assert_eq!(
            PhoneShare::route("/tok/app.js", "tok", 0, true).kind,
            RouteKind::Script
        );
        assert_eq!(
            PhoneShare::route("/tok/ask", "tok", 0, true).kind,
            RouteKind::Ask
        );
    }

    #[test]
    fn try_parse_range_and_size_and_disposition_and_device_name() {
        assert_eq!(PhoneShare::try_parse_range("bytes=0-99", 1000), Some((0, 99)));
        assert_eq!(
            PhoneShare::try_parse_range("bytes=100-", 1000),
            Some((100, 999))
        );
        assert_eq!(
            PhoneShare::try_parse_range("bytes=-500", 1000),
            Some((500, 999))
        );
        assert_eq!(PhoneShare::try_parse_range("bytes=-500", 200), Some((0, 199)));
        assert!(PhoneShare::try_parse_range("bytes=0-0", 0).is_none());
        assert!(PhoneShare::try_parse_range("bytes=0-10,20-30", 100).is_none());
        assert!(PhoneShare::try_parse_range("bytes=100-50", 200).is_none());
        assert!(PhoneShare::try_parse_range("bytes=-0", 200).is_none());
        // Multi-byte text from a LAN device must not panic
        assert!(PhoneShare::try_parse_range("bytéés=0-1", 200).is_none());
        assert!(PhoneShare::try_parse_range("日本語", 200).is_none());
        assert!(PhoneShare::try_parse_range("bytes", 200).is_none());

        assert_eq!(PhoneShare::size_string(0), "0 B");
        assert_eq!(PhoneShare::size_string(1024), "1 KB");
        assert_eq!(PhoneShare::size_string(1536), "1.5 KB");
        assert_eq!(
            PhoneShare::size_string(1024 * 1024 * 1024 + 256 * 1024 * 1024),
            "1.25 GB"
        );

        let disp = PhoneShare::disposition("Ferien äöü.jpg", false);
        assert!(disp.starts_with("attachment; filename=\"Ferien ___.jpg\"; filename*=UTF-8''"));
        assert!(disp.contains("Ferien%20%C3%A4%C3%B6%C3%BC.jpg"));

        // All 7 DeviceName UAs from PhoneReceiveTests.cs:92-98
        assert_eq!(
            PhoneShare::device_name(Some(
                "Mozilla/5.0 (iPhone; CPU iPhone OS 18_1 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.1 Mobile/15E148 Safari/604.1"
            )),
            "iPhone"
        );
        assert_eq!(
            PhoneShare::device_name(Some("Mozilla/5.0 (iPad; CPU OS 17_0 like Mac OS X) AppleWebKit/605.1.15")),
            "iPad"
        );
        assert_eq!(
            PhoneShare::device_name(Some(
                "Mozilla/5.0 (Linux; Android 14; SM-S911B) AppleWebKit/537.36 (KHTML, like Gecko) SamsungBrowser/25.0 Chrome/121.0 Mobile Safari/537.36"
            )),
            "Android phone (SM-S911B)"
        );
        assert_eq!(
            PhoneShare::device_name(Some(
                "Mozilla/5.0 (Linux; Android 10; K) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Mobile Safari/537.36"
            )),
            "Android phone"
        );
        assert_eq!(
            PhoneShare::device_name(Some(
                "Mozilla/5.0 (Android 14; Mobile; rv:132.0) Gecko/132.0 Firefox/132.0"
            )),
            "Android phone"
        );
        assert_eq!(
            PhoneShare::device_name(Some(
                "Mozilla/5.0 (Linux; Android 13; SM-X710) AppleWebKit/537.36 Chrome/120.0 Safari/537.36"
            )),
            "Android tablet (SM-X710)"
        );
        assert_eq!(PhoneShare::device_name(None), "A phone");
    }

    #[test]
    fn lan_address_pick_prefers_wifi_and_excludes_virtual_and_apipa() {
        let candidates = vec![
            LanCandidate {
                name: "vEthernet (WSL)".into(),
                description: "Hyper-V Virtual Ethernet".into(),
                kind: LanInterfaceType::Ethernet,
                up: true,
                address: IpAddr::V4(Ipv4Addr::new(172, 20, 0, 1)),
                has_gateway: true,
            },
            LanCandidate {
                name: "Ethernet".into(),
                description: "Realtek PCIe".into(),
                kind: LanInterfaceType::Ethernet,
                up: true,
                address: IpAddr::V4(Ipv4Addr::new(169, 254, 1, 2)),
                has_gateway: true,
            },
            LanCandidate {
                name: "Ethernet 2".into(),
                description: "Realtek PCIe".into(),
                kind: LanInterfaceType::GigabitEthernet,
                up: true,
                address: IpAddr::V4(Ipv4Addr::new(192, 168, 1, 50)),
                has_gateway: true,
            },
            LanCandidate {
                name: "Wi-Fi".into(),
                description: "Intel Wi-Fi 6".into(),
                kind: LanInterfaceType::Wireless80211,
                up: true,
                address: IpAddr::V4(Ipv4Addr::new(192, 168, 1, 77)),
                has_gateway: true,
            },
        ];
        assert_eq!(
            LanAddress::pick(&candidates),
            Some(IpAddr::V4(Ipv4Addr::new(192, 168, 1, 77)))
        );
    }

    async fn raw_http(bind_ip: IpAddr, port: u16, req: &[u8]) -> (String, Vec<u8>) {
        let mut s = if bind_ip == IpAddr::V4(Ipv4Addr::LOCALHOST) {
            TcpStream::connect((Ipv4Addr::LOCALHOST, port))
                .await
                .unwrap()
        } else {
            let sock = Socket::new(Domain::IPV4, Type::STREAM, Some(Protocol::TCP)).unwrap();
            sock.bind(&SockAddr::from(SocketAddr::new(bind_ip, 0)))
                .unwrap();
            sock.set_nonblocking(true).unwrap();
            let std_sock: std::net::TcpStream = sock.into();
            let _ = std_sock;
            // Use socket2 TcpSocket via tokio::net::TcpSocket
            let ts = tokio::net::TcpSocket::new_v4().unwrap();
            ts.bind(SocketAddr::new(bind_ip, 0)).unwrap();
            ts.connect(SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), port))
                .await
                .unwrap()
        };
        s.write_all(req).await.unwrap();
        s.flush().await.unwrap();
        let mut resp = Vec::new();
        s.read_to_end(&mut resp).await.unwrap();
        let split = resp.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
        let head = String::from_utf8_lossy(&resp[..split]).into_owned();
        let body = resp[split + 4..].to_vec();
        (head, body)
    }

    #[tokio::test]
    async fn download_range_206_416_head_410_and_all_delivered() {
        let dir = temp_dir("dl");
        let photo = dir.join("cat.png");
        let content: Vec<u8> = (0..1000u32).map(|i| (i % 251) as u8).collect();
        std::fs::write(&photo, &content).unwrap();

        let visited = Arc::new(AtomicBool::new(false));
        let vis_cl = Arc::clone(&visited);
        let share = PhoneShare::start(
            std::slice::from_ref(&photo),
            IpAddr::V4(Ipv4Addr::LOCALHOST),
            PhoneShareCallbacks {
                on_visited: Some(Arc::new(move || vis_cl.store(true, Ordering::SeqCst))),
                ..Default::default()
            },
        )
        .await
        .unwrap();

        let url = url::Url::parse(share.url()).unwrap();
        let port = url.port().unwrap();
        let base = url.path();
        let host = format!("127.0.0.1:{port}");

        // Page GET
        let (h_page, b_page) = raw_http(
            IpAddr::V4(Ipv4Addr::LOCALHOST),
            port,
            format!("GET {base} HTTP/1.1\r\nHost: {host}\r\n\r\n").as_bytes(),
        )
        .await;
        assert!(h_page.starts_with("HTTP/1.1 200"));
        assert!(String::from_utf8_lossy(&b_page).contains("cat.png"));
        assert!(visited.load(Ordering::SeqCst));

        // Missing token 404 & bad method 405
        let (h_404, _) = raw_http(
            IpAddr::V4(Ipv4Addr::LOCALHOST),
            port,
            format!("GET /badtoken/ HTTP/1.1\r\nHost: {host}\r\n\r\n").as_bytes(),
        )
        .await;
        assert!(h_404.starts_with("HTTP/1.1 404"));
        let (h_405, _) = raw_http(
            IpAddr::V4(Ipv4Addr::LOCALHOST),
            port,
            format!("DELETE {base} HTTP/1.1\r\nHost: {host}\r\n\r\n").as_bytes(),
        )
        .await;
        assert!(h_405.starts_with("HTTP/1.1 405"));

        // Range 206 -> !all_delivered
        let (h_206, b_206) = raw_http(
            IpAddr::V4(Ipv4Addr::LOCALHOST),
            port,
            format!("GET {base}v/0 HTTP/1.1\r\nHost: {host}\r\nRange: bytes=10-19\r\n\r\n")
                .as_bytes(),
        )
        .await;
        assert!(h_206.starts_with("HTTP/1.1 206"));
        assert!(h_206.contains("Content-Type: image/png"));
        assert!(h_206.contains("Content-Range: bytes 10-19/1000"));
        assert_eq!(b_206, content[10..20]);
        assert!(!share.all_delivered());

        // Invalid range -> 416
        let (h_416, _) = raw_http(
            IpAddr::V4(Ipv4Addr::LOCALHOST),
            port,
            format!("GET {base}f/0 HTTP/1.1\r\nHost: {host}\r\nRange: bytes=2000-3000\r\n\r\n")
                .as_bytes(),
        )
        .await;
        assert!(h_416.starts_with("HTTP/1.1 416"));

        // HEAD -> 200, empty body, !all_delivered
        let (h_head, b_head) = raw_http(
            IpAddr::V4(Ipv4Addr::LOCALHOST),
            port,
            format!("HEAD {base}f/0 HTTP/1.1\r\nHost: {host}\r\n\r\n").as_bytes(),
        )
        .await;
        assert!(h_head.starts_with("HTTP/1.1 200"));
        assert!(b_head.is_empty());
        assert!(!share.all_delivered());

        // Full download -> all_delivered == true
        let (h_full, b_full) = raw_http(
            IpAddr::V4(Ipv4Addr::LOCALHOST),
            port,
            format!("GET {base}f/0 HTTP/1.1\r\nHost: {host}\r\n\r\n").as_bytes(),
        )
        .await;
        assert!(h_full.starts_with("HTTP/1.1 200"));
        assert_eq!(b_full, content);
        assert!(share.all_delivered());

        // Deleted source file -> 410 Gone
        std::fs::remove_file(&photo).unwrap();
        let (h_410, _) = raw_http(
            IpAddr::V4(Ipv4Addr::LOCALHOST),
            port,
            format!("GET {base}f/0 HTTP/1.1\r\nHost: {host}\r\n\r\n").as_bytes(),
        )
        .await;
        assert!(h_410.starts_with("HTTP/1.1 410"));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn upload_ask_quotas_ip_pinning_per_ip_4_cap_and_partial_cleanup() {
        let dir = temp_dir("ul");
        let asked_count = Arc::new(AtomicUsize::new(0));
        let ac_cl = Arc::clone(&asked_count);
        let allow_ask = Arc::new(AtomicBool::new(true));
        let aa_cl = Arc::clone(&allow_ask);

        let share = PhoneShare::start_receiving(
            IpAddr::V4(Ipv4Addr::LOCALHOST),
            dir.clone(),
            Arc::new(MockSystem {
                free_bytes: Some(50 * 1024 * 1024 + 500),
            }),
            PhoneShareCallbacks {
                ask: Some(Arc::new(move |_req| {
                    ac_cl.fetch_add(1, Ordering::SeqCst);
                    let yes = aa_cl.load(Ordering::SeqCst);
                    Box::pin(async move { yes })
                })),
                ..Default::default()
            },
        )
        .await
        .unwrap();

        let url = url::Url::parse(share.url()).unwrap();
        let port = url.port().unwrap();
        let base = url.path();
        let host = format!("127.0.0.1:{port}");
        let lo1 = IpAddr::V4(Ipv4Addr::LOCALHOST);
        let lo2 = IpAddr::V4(Ipv4Addr::new(127, 0, 0, 2));

        // Upload without Ask -> 403
        let (h_no_ask, _) = raw_http(
            lo1,
            port,
            format!(
                "POST {base}u HTTP/1.1\r\nHost: {host}\r\nX-Session: 1111222233334444\r\nX-Name: x.txt\r\nContent-Length: 1\r\n\r\nx"
            )
            .as_bytes(),
        )
        .await;
        assert!(h_no_ask.starts_with("HTTP/1.1 403"));

        // Session 1: 1 file of 10 bytes — 11 rejected, 10 accepted, extra rejected, second ask retired
        let s1 = "1111222233334444";
        let (h_a1, _) = raw_http(
            lo1,
            port,
            format!(
                "POST {base}ask HTTP/1.1\r\nHost: {host}\r\nX-Session: {s1}\r\nX-Name: a.txt\r\nX-Count: 1\r\nX-Size: 10\r\nContent-Length: 0\r\n\r\n"
            )
            .as_bytes(),
        )
        .await;
        assert!(h_a1.starts_with("HTTP/1.1 200"));
        assert!(
            raw_http(
                lo1,
                port,
                format!(
                    "POST {base}u HTTP/1.1\r\nHost: {host}\r\nX-Session: {s1}\r\nX-Name: big.txt\r\nContent-Length: 11\r\n\r\n12345678901"
                )
                .as_bytes()
            )
            .await
            .0
            .starts_with("HTTP/1.1 403")
        );
        assert!(
            raw_http(
                lo1,
                port,
                format!(
                    "POST {base}u HTTP/1.1\r\nHost: {host}\r\nX-Session: {s1}\r\nX-Name: a.txt\r\nContent-Length: 10\r\n\r\n0123456789"
                )
                .as_bytes()
            )
            .await
            .0
            .starts_with("HTTP/1.1 200")
        );
        assert!(
            raw_http(
                lo1,
                port,
                format!(
                    "POST {base}u HTTP/1.1\r\nHost: {host}\r\nX-Session: {s1}\r\nX-Name: extra.txt\r\nContent-Length: 1\r\n\r\nx"
                )
                .as_bytes()
            )
            .await
            .0
            .starts_with("HTTP/1.1 403")
        );
        assert!(
            raw_http(
                lo1,
                port,
                format!(
                    "POST {base}ask HTTP/1.1\r\nHost: {host}\r\nX-Session: {s1}\r\nX-Name: a.txt\r\nX-Count: 1\r\nX-Size: 10\r\nContent-Length: 0\r\n\r\n"
                )
                .as_bytes()
            )
            .await
            .0
            .starts_with("HTTP/1.1 403")
        );

        // 507 Insufficient Storage when size >= 500 (free = 50 MiB + 500 -> has_room requires free > size + 50 MiB)
        let s_507 = "2222333344445555";
        raw_http(
            lo1,
            port,
            format!(
                "POST {base}ask HTTP/1.1\r\nHost: {host}\r\nX-Session: {s_507}\r\nX-Name: big.bin\r\nX-Count: 1\r\nX-Size: 500\r\nContent-Length: 0\r\n\r\n"
            )
            .as_bytes(),
        )
        .await;
        let (h_507, _) = raw_http(
            lo1,
            port,
            format!(
                "POST {base}u HTTP/1.1\r\nHost: {host}\r\nX-Session: {s_507}\r\nX-Name: big.bin\r\nContent-Length: 500\r\n\r\n{}",
                "a".repeat(500)
            )
            .as_bytes(),
        )
        .await;
        assert!(h_507.starts_with("HTTP/1.1 507"));

        // IP pinning: 127.0.0.2 cannot hijack session approved for 127.0.0.1
        let s_pin = "aaaabbbbccccdddd";
        raw_http(
            lo1,
            port,
            format!(
                "POST {base}ask HTTP/1.1\r\nHost: {host}\r\nX-Session: {s_pin}\r\nX-Name: a.txt\r\nX-Count: 1\r\nX-Size: 4\r\nContent-Length: 0\r\n\r\n"
            )
            .as_bytes(),
        )
        .await;
        let (h_hijack, _) = raw_http(
            lo2,
            port,
            format!(
                "POST {base}u HTTP/1.1\r\nHost: {host}\r\nX-Session: {s_pin}\r\nX-Name: evil.txt\r\nContent-Length: 4\r\n\r\nevil"
            )
            .as_bytes(),
        )
        .await;
        assert!(h_hijack.starts_with("HTTP/1.1 403"));
        assert!(!dir.join("evil.txt").exists());

        // Per-IP 4-socket cap: hold 4 idle sockets from 127.0.0.1, 5th rejected without HTTP, while 127.0.0.2 gets 200
        let mut held = Vec::new();
        for _ in 0..4 {
            held.push(TcpStream::connect((Ipv4Addr::LOCALHOST, port)).await.unwrap());
        }
        tokio::time::sleep(Duration::from_millis(100)).await;

        let mut fifth = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).await.unwrap();
        let _ = fifth
            .write_all(format!("GET {base} HTTP/1.1\r\nHost: {host}\r\n\r\n").as_bytes())
            .await;
        let mut b = [0u8; 32];
        let n = tokio::time::timeout(Duration::from_secs(2), fifth.read(&mut b))
            .await
            .unwrap()
            .unwrap_or(0);
        assert_eq!(n, 0);

        let (h_other, _) = raw_http(
            lo2,
            port,
            format!("GET {base} HTTP/1.1\r\nHost: {host}\r\n\r\n").as_bytes(),
        )
        .await;
        assert!(h_other.starts_with("HTTP/1.1 200"));
        drop(held);
        tokio::time::sleep(Duration::from_millis(50)).await;

        // Half-uploaded TCP disconnect deletes partial file
        let s_half = "9999888877776666";
        raw_http(
            lo1,
            port,
            format!(
                "POST {base}ask HTTP/1.1\r\nHost: {host}\r\nX-Session: {s_half}\r\nX-Name: half.bin\r\nX-Count: 1\r\nX-Size: 400\r\nContent-Length: 0\r\n\r\n"
            )
            .as_bytes(),
        )
        .await;
        let mut half_conn = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).await.unwrap();
        half_conn
            .write_all(
                format!(
                    "POST {base}u HTTP/1.1\r\nHost: {host}\r\nX-Session: {s_half}\r\nX-Name: half.bin\r\nContent-Length: 400\r\n\r\n"
                )
                .as_bytes(),
            )
            .await
            .unwrap();
        half_conn.write_all(&[0x55u8; 50]).await.unwrap();
        half_conn.flush().await.unwrap();
        for _ in 0..40 {
            if dir.join("half.bin").exists() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        drop(half_conn);
        for _ in 0..40 {
            if !dir.join("half.bin").exists() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        assert!(!dir.join("half.bin").exists());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn first_upload_name_matching_zero_count_reservation_rollback_and_parallel_quota() {
        let dir = temp_dir("ul_291");
        let share = PhoneShare::start_receiving(
            IpAddr::V4(Ipv4Addr::LOCALHOST),
            dir.clone(),
            Arc::new(MockSystem {
                free_bytes: Some(100_000_000),
            }),
            PhoneShareCallbacks {
                ask: Some(Arc::new(|_| Box::pin(async { true }))),
                ..Default::default()
            },
        )
        .await
        .unwrap();

        let url = url::Url::parse(share.url()).unwrap();
        let port = url.port().unwrap();
        let base = url.path();
        let host = format!("127.0.0.1:{port}");
        let lo1 = IpAddr::V4(Ipv4Addr::LOCALHOST);

        // Zero file count rejected
        let (h_zero, _) = raw_http(
            lo1,
            port,
            format!(
                "POST {base}ask HTTP/1.1\r\nHost: {host}\r\nX-Session: zero_count_01234\r\nX-Name: empty.bin\r\nX-Count: 0\r\nX-Size: 1\r\nContent-Length: 0\r\n\r\n"
            )
            .as_bytes(),
        )
        .await;
        assert!(h_zero.starts_with("HTTP/1.1 403"));

        // First upload must match approved first name; subsequent files may differ
        let s_name = "first_name_01234";
        assert!(
            raw_http(
                lo1,
                port,
                format!(
                    "POST {base}ask HTTP/1.1\r\nHost: {host}\r\nX-Session: {s_name}\r\nX-Name: Photo.JPG\r\nX-Count: 2\r\nX-Size: 2\r\nContent-Length: 0\r\n\r\n"
                )
                .as_bytes()
            )
            .await
            .0
            .starts_with("HTTP/1.1 200")
        );
        assert!(
            raw_http(
                lo1,
                port,
                format!(
                    "POST {base}u HTTP/1.1\r\nHost: {host}\r\nX-Session: {s_name}\r\nX-Name: other.jpg\r\nContent-Length: 1\r\n\r\nx"
                )
                .as_bytes()
            )
            .await
            .0
            .starts_with("HTTP/1.1 403")
        );
        let case_head = raw_http(
            lo1,
            port,
            format!(
                "POST {base}u HTTP/1.1\r\nHost: {host}\r\nX-Session: {s_name}\r\nX-Name: photo.jpg\r\nContent-Length: 1\r\n\r\nx"
            )
            .as_bytes(),
        )
        .await
        .0;
        if cfg!(windows) {
            assert!(case_head.starts_with("HTTP/1.1 200"));
        } else {
            assert!(case_head.starts_with("HTTP/1.1 403"));
            assert!(
                raw_http(
                    lo1,
                    port,
                    format!(
                        "POST {base}u HTTP/1.1\r\nHost: {host}\r\nX-Session: {s_name}\r\nX-Name: Photo.JPG\r\nContent-Length: 1\r\n\r\nx"
                    )
                    .as_bytes()
                )
                .await
                .0
                .starts_with("HTTP/1.1 200")
            );
        }
        assert!(
            raw_http(
                lo1,
                port,
                format!(
                    "POST {base}u HTTP/1.1\r\nHost: {host}\r\nX-Session: {s_name}\r\nX-Name: different.jpg\r\nContent-Length: 1\r\n\r\ny"
                )
                .as_bytes()
            )
            .await
            .0
            .starts_with("HTTP/1.1 200")
        );
        assert_eq!(share.received_files().len(), 2);

        // Failed half-upload returns reservation so the same approved session can retry
        let s_retry = "retry_half_01234";
        assert!(
            raw_http(
                lo1,
                port,
                format!(
                    "POST {base}ask HTTP/1.1\r\nHost: {host}\r\nX-Session: {s_retry}\r\nX-Name: half.bin\r\nX-Count: 1\r\nX-Size: 100\r\nContent-Length: 0\r\n\r\n"
                )
                .as_bytes()
            )
            .await
            .0
            .starts_with("HTTP/1.1 200")
        );
        let mut half_conn = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).await.unwrap();
        half_conn
            .write_all(
                format!(
                    "POST {base}u HTTP/1.1\r\nHost: {host}\r\nX-Session: {s_retry}\r\nX-Name: half.bin\r\nContent-Length: 100\r\n\r\n12345"
                )
                .as_bytes(),
            )
            .await
            .unwrap();
        half_conn.flush().await.unwrap();
        for _ in 0..40 {
            if dir.join("half.bin").exists() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        drop(half_conn);
        for _ in 0..40 {
            if !dir.join("half.bin").exists() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        assert!(!dir.join("half.bin").exists());
        assert!(
            raw_http(
                lo1,
                port,
                format!(
                    "POST {base}u HTTP/1.1\r\nHost: {host}\r\nX-Session: {s_retry}\r\nX-Name: half.bin\r\nContent-Length: 5\r\n\r\nwhole"
                )
                .as_bytes()
            )
            .await
            .0
            .starts_with("HTTP/1.1 200")
        );
        assert_eq!(std::fs::read_to_string(dir.join("half.bin")).unwrap(), "whole");

        // Parallel uploads cannot oversubscribe byte quota
        let s_par = "parallel_ul_0123";
        assert!(
            raw_http(
                lo1,
                port,
                format!(
                    "POST {base}ask HTTP/1.1\r\nHost: {host}\r\nX-Session: {s_par}\r\nX-Name: a.bin\r\nX-Count: 2\r\nX-Size: 4\r\nContent-Length: 0\r\n\r\n"
                )
                .as_bytes()
            )
            .await
            .0
            .starts_with("HTTP/1.1 200")
        );
        let req_a = format!(
            "POST {base}u HTTP/1.1\r\nHost: {host}\r\nX-Session: {s_par}\r\nX-Name: a.bin\r\nContent-Length: 4\r\n\r\n1234"
        );
        let req_b = format!(
            "POST {base}u HTTP/1.1\r\nHost: {host}\r\nX-Session: {s_par}\r\nX-Name: b.bin\r\nContent-Length: 4\r\n\r\n5678"
        );
        let (r1, r2) = tokio::join!(
            raw_http(lo1, port, req_a.as_bytes()),
            raw_http(lo1, port, req_b.as_bytes()),
        );
        let mut heads = [r1.0, r2.0];
        heads.sort();
        assert!(heads[0].starts_with("HTTP/1.1 200"));
        assert!(heads[1].starts_with("HTTP/1.1 403"));

        share.stop();
        let _ = std::fs::remove_dir_all(&dir);
    }

    // C# SharingSecurityHardeningTests.PhoneShare_enforces_headers_origin_manifest_csp_and_post_token_cap
    #[tokio::test]
    async fn enforces_headers_origin_manifest_csp_and_follow_up_names() {
        let lo = IpAddr::V4(Ipv4Addr::LOCALHOST);
        let dir = temp_dir("hardening_send");
        let safe_file = dir.join("doc.txt");
        std::fs::write(&safe_file, b"hello world").unwrap();
        let send_share = PhoneShare::start(
            std::slice::from_ref(&safe_file),
            lo,
            PhoneShareCallbacks::default(),
        )
        .await
        .unwrap();
        let send_url = url::Url::parse(send_share.url()).unwrap();
        let send_port = send_url.port().unwrap();

        // A sent file carries the sandbox CSP, X-Frame-Options, CORP and Referrer-Policy.
        let (file_head, file_body) = raw_http(
            lo,
            send_port,
            format!("GET {}v/0 HTTP/1.1\r\nHost: 127.0.0.1:{send_port}\r\n\r\n", send_url.path())
                .as_bytes(),
        )
        .await;
        assert!(file_head.starts_with("HTTP/1.1 200"));
        assert_eq!(file_body, b"hello world");
        assert!(file_head.contains("Content-Security-Policy: default-src 'none'; sandbox\r\n"));
        assert!(file_head.contains("X-Frame-Options: DENY"));
        assert!(file_head.contains("Cross-Origin-Resource-Policy: same-origin"));
        assert!(file_head.contains("Referrer-Policy: no-referrer"));
        // The page forbids framing too, and "localhost" names a loopback link as well.
        let (page_head, _) = raw_http(
            lo,
            send_port,
            format!("GET {} HTTP/1.1\r\nHost: LOCALHOST:{send_port}\r\n\r\n", send_url.path()).as_bytes(),
        )
        .await;
        assert!(page_head.starts_with("HTTP/1.1 200"));
        assert!(page_head.contains("frame-ancestors 'none'"));
        assert!(page_head.contains("X-Frame-Options: DENY"));
        assert!(page_head.contains("Cross-Origin-Resource-Policy: same-origin"));

        // Receive mode security checks.
        let inbox = temp_dir("hardening_inbox");
        let recv = PhoneShare::start_receiving(
            lo,
            inbox.clone(),
            Arc::new(MockSystem { free_bytes: None }),
            PhoneShareCallbacks {
                ask: Some(Arc::new(|_req| Box::pin(async { true }))),
                ..Default::default()
            },
        )
        .await
        .unwrap();
        let url = url::Url::parse(recv.url()).unwrap();
        let port = url.port().unwrap();
        let base = url.path();
        let host = format!("127.0.0.1:{port}");
        let status = |head: String| head[..12].to_string();
        let request = |text: String| async move { status(raw_http(lo, port, text.as_bytes()).await.0) };

        // Duplicate X-Session or Content-Length rejected with 400.
        assert_eq!(
            request(format!("POST {base}ask HTTP/1.1\r\nHost: {host}\r\nX-Session: 1111222233334444\r\nX-Session: 5555666677778888\r\nContent-Length: 0\r\n\r\n")).await,
            "HTTP/1.1 400"
        );
        assert_eq!(
            request(format!("GET {base} HTTP/1.1\r\nHost: {host}\r\nContent-Length: 0\r\ncontent-length: 0\r\n\r\n")).await,
            "HTTP/1.1 400"
        );
        // Any other repeated header keeps its first value.
        assert_eq!(
            request(format!("GET {base} HTTP/1.1\r\nHost: {host}\r\nAccept: a\r\nAccept: b\r\n\r\n")).await,
            "HTTP/1.1 200"
        );

        // Wrong or missing Host header rejected with 400.
        assert_eq!(
            request(format!("GET {base} HTTP/1.1\r\nHost: evil.example\r\n\r\n")).await,
            "HTTP/1.1 400"
        );
        assert_eq!(request(format!("GET {base} HTTP/1.1\r\n\r\n")).await, "HTTP/1.1 400");

        // Cross-origin POST rejected with 403; the page's own origin passes.
        let ask = |extra: &str, session: &str, name: &str, count: usize| {
            format!("POST {base}ask HTTP/1.1\r\nHost: {host}\r\n{extra}X-Session: {session}\r\nX-Name: {name}\r\nX-Count: {count}\r\nX-Size: 10\r\nContent-Length: 0\r\n\r\n")
        };
        let upload = |session: &str, name: &str, body: &str| {
            format!("POST {base}u HTTP/1.1\r\nHost: {host}\r\nX-Session: {session}\r\nX-Name: {name}\r\nContent-Length: {}\r\n\r\n{body}", body.len())
        };
        assert_eq!(
            request(ask("Origin: http://evil.example\r\n", "1111222233334444", "a.jpg", 1)).await,
            "HTTP/1.1 403"
        );
        assert_eq!(
            request(ask("Sec-Fetch-Site: cross-site\r\n", "1111222233334444", "a.jpg", 1)).await,
            "HTTP/1.1 403"
        );
        assert_eq!(
            request(ask(
                &format!("Origin: http://{host}\r\nSec-Fetch-Site: same-origin\r\n"),
                "9999222233334444",
                "a.jpg",
                1
            ))
            .await,
            "HTTP/1.1 200"
        );

        // Approving photo.jpg + 1 more blocks sneaking evil.exe or extensionless payload as file #2.
        let sess = "aaaa1111bbbb2222";
        assert_eq!(request(ask("", sess, "photo.jpg", 2)).await, "HTTP/1.1 200");
        assert_eq!(request(upload(sess, "photo.jpg", "abc")).await, "HTTP/1.1 200");
        assert_eq!(request(upload(sess, "evil.exe", "MZ")).await, "HTTP/1.1 403");
        assert_eq!(request(upload(sess, "payload", "#!/bin/sh")).await, "HTTP/1.1 403");
        assert!(inbox.join("photo.jpg").exists());
        assert!(!inbox.join("evil.exe").exists() && !inbox.join("payload").exists());

        // A name list (X-Names) pins every follow-up file to a name the computer was shown the count for.
        let listed = "cccc1111dddd2222";
        assert_eq!(
            request(ask("X-Names: one.jpg,two%20b.jpg\r\n", listed, "one.jpg", 2)).await,
            "HTTP/1.1 200"
        );
        assert_eq!(request(upload(listed, "one.jpg", "1")).await, "HTTP/1.1 200");
        assert_eq!(request(upload(listed, "other.jpg", "2")).await, "HTTP/1.1 403");
        assert_eq!(request(upload(listed, "two%20b.jpg", "2")).await, "HTTP/1.1 200");
        assert!(inbox.join("two b.jpg").exists());

        // The same dangerous extension as the approved first file may follow; another one may not.
        let bins = "eeee1111ffff2222";
        assert_eq!(request(ask("", bins, "setup.exe", 3)).await, "HTTP/1.1 200");
        assert_eq!(request(upload(bins, "setup.exe", "1")).await, "HTTP/1.1 200");
        assert_eq!(request(upload(bins, "more.EXE", "2")).await, "HTTP/1.1 200");
        assert_eq!(request(upload(bins, "run.bat", "3")).await, "HTTP/1.1 403");

        send_share.stop();
        recv.stop();
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(&inbox);
    }

    #[tokio::test]
    async fn ask_ends_when_the_phone_leaves_and_one_question_per_address() {
        let inbox = temp_dir("ask_leave");
        let lo = IpAddr::V4(Ipv4Addr::LOCALHOST);
        let recv = PhoneShare::start_receiving(
            lo,
            inbox.clone(),
            Arc::new(MockSystem { free_bytes: None }),
            PhoneShareCallbacks {
                // Nobody answers on the computer.
                ask: Some(Arc::new(|_req| Box::pin(std::future::pending::<bool>()))),
                ..Default::default()
            },
        )
        .await
        .unwrap();
        let url = url::Url::parse(recv.url()).unwrap();
        let port = url.port().unwrap();
        let base = url.path();
        let ask = |session: &str| {
            format!("POST {base}ask HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nX-Session: {session}\r\nX-Name: a.jpg\r\nX-Count: 1\r\nX-Size: 1\r\nContent-Length: 0\r\n\r\n")
        };

        let mut waiting = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).await.unwrap();
        waiting.write_all(ask("1111aaaa2222bbbb").as_bytes()).await.unwrap();
        tokio::time::sleep(Duration::from_millis(150)).await;
        // A second question from the same address is refused while the first one waits.
        let (second, _) = raw_http(lo, port, ask("3333cccc4444dddd").as_bytes()).await;
        assert!(second.starts_with("HTTP/1.1 403"));

        // The phone leaves: its session is retired and the address may ask again.
        drop(waiting);
        let mut retired = false;
        for _ in 0..100 {
            tokio::time::sleep(Duration::from_millis(20)).await;
            let sessions = recv.inner.sessions.lock().unwrap();
            if sessions.get("1111aaaa2222bbbb").is_some_and(|s| s.retired && s.retired_at.is_some())
                && recv.inner.pending_ask_by_ip.lock().unwrap().is_empty()
            {
                retired = true;
                break;
            }
        }
        assert!(retired);
        recv.stop();
        let _ = std::fs::remove_dir_all(&inbox);
    }

    #[tokio::test]
    async fn start_rejects_directory_path() {
        let dir = temp_dir("dir_reject");
        let res = PhoneShare::start(
            std::slice::from_ref(&dir),
            IpAddr::V4(Ipv4Addr::LOCALHOST),
            PhoneShareCallbacks::default(),
        )
        .await;
        assert!(matches!(res, Err(SharingError::InvalidInput(_))));
        let _ = std::fs::remove_dir_all(&dir);
    }
}

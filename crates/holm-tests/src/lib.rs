//! Shared opaque-box test harness for `holm-tests`.
//!
//! Provides RAII temp directories, global-state locks, golden vector loaders,
//! DER SPKI builders, loopback HTTP/TCP/UDP servers, raw HTTP probes, and
//! synthetic PE32+/ZIP fixture builders using only offline-cached crates.

use std::collections::VecDeque;
use std::ffi::{OsStr, OsString};
use std::fs;
use std::io::{self, Cursor, Write};
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use aws_lc_rs::agreement::{ECDH_P256, ECDH_P384, EphemeralPrivateKey};
use aws_lc_rs::rand::SystemRandom;
use der::{Decode, Encode};
use holm_core::diag::Diag;
use holm_core::security::SecurityGuards;
use holm_core::settings::AppSettings;
use holm_core::spring::Spring;
use holm_core::updates::VersionTuple;
use spki::{AlgorithmIdentifierRef, ObjectIdentifier};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream, UdpSocket};
use tokio::sync::Notify;
use tokio::task::JoinHandle;
use zip::ZipWriter;
use zip::write::SimpleFileOptions;

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(1);
static SPRING_LOCK: Mutex<()> = Mutex::new(());
static DIAG_LOG_LOCK: Mutex<()> = Mutex::new(());

/// Returns the repository workspace root (`.../Holm`).
pub fn workspace_root() -> PathBuf {
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    manifest_dir
        .join("../..")
        .canonicalize()
        .unwrap_or_else(|_| manifest_dir.join("../.."))
}

/// Loads `crates/holm-tests/vectors/golden_core_vectors.json`.
pub fn load_golden_core() -> serde_json::Value {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("vectors/golden_core_vectors.json");
    let raw = fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("failed to read {}: {e}", path.display()));
    serde_json::from_str(&raw)
        .unwrap_or_else(|e| panic!("failed to parse {}: {e}", path.display()))
}

/// Loads `crates/holm-tests/vectors/golden_crypto_vectors.json`.
pub fn load_golden_crypto() -> serde_json::Value {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("vectors/golden_crypto_vectors.json");
    let raw = fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("failed to read {}: {e}", path.display()));
    serde_json::from_str(&raw)
        .unwrap_or_else(|e| panic!("failed to parse {}: {e}", path.display()))
}

/// RAII temporary directory under `std::env::temp_dir()`, cleaned up on `Drop`.
pub struct TempDir {
    path: PathBuf,
}

impl TempDir {
    /// Creates a unique temporary directory `<temp_dir>/holm-e2e-<label>-<pid>-<seq>`.
    pub fn new(label: &str) -> Self {
        let seq = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
        let safe_label: String = label
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
            .collect();
        let path = std::env::temp_dir().join(format!(
            "holm-e2e-{safe_label}-{}-{seq}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path)
            .unwrap_or_else(|e| panic!("failed to create TempDir {}: {e}", path.display()));
        Self { path }
    }

    /// Creates a unique temporary directory with `0700` private permissions via `SecurityGuards`.
    pub fn new_private(label: &str) -> Self {
        let seq = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
        let safe_label: String = label
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
            .collect();
        let path = std::env::temp_dir().join(format!(
            "holm-e2e-priv-{safe_label}-{}-{seq}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&path);
        SecurityGuards::ensure_private_directory(&path)
            .unwrap_or_else(|e| panic!("failed to create private TempDir {}: {e}", path.display()));
        Self { path }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn join(&self, rel: impl AsRef<Path>) -> PathBuf {
        self.path.join(rel)
    }
}

impl AsRef<Path> for TempDir {
    fn as_ref(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

/// RAII guard serializing process environment variable mutations via `Diag::test_env_lock()`.
pub struct EnvVarGuard {
    _lock: MutexGuard<'static, ()>,
    saved: Vec<(OsString, Option<OsString>)>,
}

impl EnvVarGuard {
    pub fn new() -> Self {
        let lock = Diag::test_env_lock()
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        Self {
            _lock: lock,
            saved: Vec::new(),
        }
    }

    pub fn with_holm_data(path: &Path) -> Self {
        let mut guard = Self::new();
        guard.set("HOLM_DATA", path.as_os_str());
        guard
    }

    fn record_original(&mut self, key: &OsStr) {
        if !self.saved.iter().any(|(k, _)| k.as_os_str() == key) {
            self.saved.push((key.to_os_string(), std::env::var_os(key)));
        }
    }

    pub fn set(&mut self, key: impl AsRef<OsStr>, value: impl AsRef<OsStr>) {
        let key_ref = key.as_ref();
        self.record_original(key_ref);
        // SAFETY: serialized across tests via `Diag::test_env_lock()`.
        unsafe {
            std::env::set_var(key_ref, value.as_ref());
        }
    }

    pub fn remove(&mut self, key: impl AsRef<OsStr>) {
        let key_ref = key.as_ref();
        self.record_original(key_ref);
        // SAFETY: serialized across tests via `Diag::test_env_lock()`.
        unsafe {
            std::env::remove_var(key_ref);
        }
    }
}

impl Default for EnvVarGuard {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for EnvVarGuard {
    fn drop(&mut self) {
        for (key, orig) in self.saved.iter().rev() {
            // SAFETY: serialized across tests via `Diag::test_env_lock()`.
            unsafe {
                match orig {
                    Some(v) => std::env::set_var(key, v),
                    None => std::env::remove_var(key),
                }
            }
        }
    }
}

/// RAII guard for `AppSettings::set_read_only`, holding `AppSettings::test_read_only_lock()`.
pub struct ReadOnlyGuard {
    _lock: MutexGuard<'static, ()>,
}

impl ReadOnlyGuard {
    pub fn new(read_only: bool) -> Self {
        let lock = AppSettings::test_read_only_lock()
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        AppSettings::set_read_only(read_only);
        Self { _lock: lock }
    }

    pub fn enabled() -> Self {
        Self::new(true)
    }
}

impl Drop for ReadOnlyGuard {
    fn drop(&mut self) {
        AppSettings::set_read_only(false);
    }
}

/// RAII guard for `SecurityGuards::set_allow_loopback_for_tests`, holding `SecurityGuards::test_loopback_lock()`.
pub struct LoopbackGuard {
    _lock: MutexGuard<'static, ()>,
}

impl LoopbackGuard {
    pub fn new(allow: bool) -> Self {
        let lock = SecurityGuards::test_loopback_lock()
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        SecurityGuards::set_allow_loopback_for_tests(allow);
        Self { _lock: lock }
    }

    pub fn enabled() -> Self {
        Self::new(true)
    }
}

impl Drop for LoopbackGuard {
    fn drop(&mut self) {
        SecurityGuards::set_allow_loopback_for_tests(false);
    }
}

/// RAII guard for global `Spring::set_bounce` and `Spring::set_jelly`.
pub struct SpringGlobalGuard {
    _lock: MutexGuard<'static, ()>,
}

impl SpringGlobalGuard {
    pub fn new() -> Self {
        Self::with(1.0, false)
    }

    pub fn with(bounce: f64, jelly: bool) -> Self {
        let lock = SPRING_LOCK.lock().unwrap_or_else(|p| p.into_inner());
        Spring::set_bounce(bounce);
        Spring::set_jelly(jelly);
        Self { _lock: lock }
    }
}

impl Default for SpringGlobalGuard {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for SpringGlobalGuard {
    fn drop(&mut self) {
        Spring::set_bounce(1.0);
        Spring::set_jelly(false);
    }
}

/// RAII guard for global `Diag::set_enabled`.
pub struct DiagLogGuard {
    _lock: MutexGuard<'static, ()>,
}

impl DiagLogGuard {
    pub fn new(enabled: bool) -> Self {
        let lock = DIAG_LOG_LOCK.lock().unwrap_or_else(|p| p.into_inner());
        Diag::set_enabled(enabled);
        Self { _lock: lock }
    }
}

impl Drop for DiagLogGuard {
    fn drop(&mut self) {
        Diag::set_enabled(false);
    }
}

/// Encodes a DER `SubjectPublicKeyInfo` for an EC curve OID and uncompressed point bytes.
pub fn make_ec_spki(curve_oid_str: &str, pub_point_bytes: &[u8]) -> Vec<u8> {
    let alg = ObjectIdentifier::new_unwrap("1.2.840.10045.2.1");
    let curve = ObjectIdentifier::new(curve_oid_str)
        .unwrap_or_else(|e| panic!("invalid curve OID {curve_oid_str}: {e}"));
    let mut curve_buf = [0u8; 64];
    let curve_der = curve
        .encode_to_slice(&mut curve_buf)
        .expect("encode curve OID");
    let params = der::AnyRef::from_der(curve_der).expect("curve DER AnyRef");
    let bit_str = der::asn1::BitStringRef::from_bytes(pub_point_bytes)
        .expect("valid EC point bit string");
    let info = spki::SubjectPublicKeyInfoRef {
        algorithm: AlgorithmIdentifierRef {
            oid: alg,
            parameters: Some(params),
        },
        subject_public_key: bit_str,
    };
    let mut out = [0u8; 512];
    info.encode_to_slice(&mut out)
        .expect("encode SubjectPublicKeyInfo")
        .to_vec()
}

/// Generates a fresh ephemeral NIST P-256 keypair and returns `(spki_der, uncompressed_point)`.
pub fn generate_p256_spki() -> (Vec<u8>, Vec<u8>) {
    let rng = SystemRandom::new();
    let priv_key = EphemeralPrivateKey::generate(&ECDH_P256, &rng).expect("P-256 keygen");
    let pub_bytes = priv_key.compute_public_key().expect("P-256 pubkey");
    let spki = make_ec_spki(SecurityGuards::NIST_P256_OID, pub_bytes.as_ref());
    (spki, pub_bytes.as_ref().to_vec())
}

/// Generates a fresh ephemeral NIST P-384 keypair and returns its DER SPKI.
pub fn generate_p384_spki() -> Vec<u8> {
    let rng = SystemRandom::new();
    let priv_key = EphemeralPrivateKey::generate(&ECDH_P384, &rng).expect("P-384 keygen");
    let pub_bytes = priv_key.compute_public_key().expect("P-384 pubkey");
    make_ec_spki("1.3.132.0.34", pub_bytes.as_ref())
}

/// Returns a deterministic valid `secp256k1` (`1.3.132.0.10`) DER SPKI using generator point G.
pub fn secp256k1_sample_spki() -> Vec<u8> {
    let point: [u8; 65] = [
        0x04,
        0x79, 0xBE, 0x66, 0x7E, 0xF9, 0xDC, 0xBB, 0xAC, 0x55, 0xA0, 0x62, 0x95, 0xCE, 0x87, 0x0B, 0x07,
        0x02, 0x9B, 0xFC, 0xDB, 0x2D, 0xCE, 0x28, 0xD9, 0x59, 0xF2, 0x81, 0x5B, 0x16, 0xF8, 0x17, 0x98,
        0x48, 0x3A, 0xDA, 0x77, 0x26, 0xA3, 0xC4, 0x65, 0x5D, 0xA4, 0xFB, 0xFC, 0x0E, 0x11, 0x08, 0xA8,
        0xFD, 0x17, 0xB4, 0x48, 0xA6, 0x85, 0x54, 0x19, 0x9C, 0x47, 0xD0, 0x8F, 0xFB, 0x10, 0xD4, 0xB8,
    ];
    make_ec_spki("1.3.132.0.10", &point)
}

/// One HTTP/1.1 request captured by [`LoopbackHttpServer`].
#[derive(Debug, Clone)]
pub struct RecordedRequest {
    pub method: String,
    pub raw_target: String,
    pub path: String,
    pub query: Option<String>,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl RecordedRequest {
    /// Case-insensitive header lookup.
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }
}

/// Programmable HTTP/1.1 response returned by [`LoopbackHttpServer`].
#[derive(Debug, Clone)]
pub struct ScriptedResponse {
    pub status: u16,
    pub reason: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
    pub delay: Option<Duration>,
    pub body_delay: Option<Duration>,
    pub abrupt_drop: bool,
    pub partial_body_len: Option<usize>,
    pub override_content_length: Option<usize>,
    pub omit_content_length: bool,
}

impl ScriptedResponse {
    pub fn status(status: u16) -> Self {
        let reason = http::StatusCode::from_u16(status)
            .ok()
            .and_then(|s| s.canonical_reason())
            .unwrap_or("Unknown")
            .to_string();
        Self {
            status,
            reason,
            headers: Vec::new(),
            body: Vec::new(),
            delay: None,
            body_delay: None,
            abrupt_drop: false,
            partial_body_len: None,
            override_content_length: None,
            omit_content_length: false,
        }
    }

    pub fn ok(body: impl Into<Vec<u8>>) -> Self {
        let mut resp = Self::status(200);
        resp.body = body.into();
        resp
    }

    pub fn json(status: u16, json: impl Into<String>) -> Self {
        let mut resp = Self::status(status);
        resp.headers
            .push(("Content-Type".to_string(), "application/json".to_string()));
        resp.body = json.into().into_bytes();
        resp
    }

    pub fn abrupt_drop() -> Self {
        let mut resp = Self::status(200);
        resp.abrupt_drop = true;
        resp
    }

    pub fn with_header(mut self, name: impl Into<String>, value: impl Into<String>) -> Self {
        self.headers.push((name.into(), value.into()));
        self
    }

    pub fn with_body(mut self, body: impl Into<Vec<u8>>) -> Self {
        self.body = body.into();
        self
    }

    pub fn with_delay(mut self, delay: Duration) -> Self {
        self.delay = Some(delay);
        self
    }

    pub fn with_body_delay(mut self, delay: Duration) -> Self {
        self.body_delay = Some(delay);
        self
    }

    pub fn with_partial_body(mut self, send_len: usize) -> Self {
        self.partial_body_len = Some(send_len);
        self
    }

    pub fn with_content_length(mut self, len: usize) -> Self {
        self.override_content_length = Some(len);
        self
    }

    pub fn without_content_length(mut self) -> Self {
        self.omit_content_length = true;
        self
    }
}

type HandlerFn = Arc<dyn Fn(&RecordedRequest) -> ScriptedResponse + Send + Sync>;

enum ResponseSource {
    Queue(Mutex<VecDeque<ScriptedResponse>>),
    Handler(HandlerFn),
}

/// Async tokio HTTP/1.1 loopback server bound to `127.0.0.1:0`.
pub struct LoopbackHttpServer {
    port: u16,
    requests: Arc<Mutex<Vec<RecordedRequest>>>,
    count: Arc<AtomicUsize>,
    source: Arc<ResponseSource>,
    stop: Arc<Notify>,
    task: Option<JoinHandle<()>>,
}

impl LoopbackHttpServer {
    /// Starts a server returning queued `responses` in order (falling back to `500` when exhausted).
    pub async fn start_scripted(responses: Vec<ScriptedResponse>) -> Self {
        let source = Arc::new(ResponseSource::Queue(Mutex::new(VecDeque::from(responses))));
        Self::start_internal(source).await
    }

    /// Starts a server dispatching each parsed request to `handler`.
    pub async fn start_with_handler<F>(handler: F) -> Self
    where
        F: Fn(&RecordedRequest) -> ScriptedResponse + Send + Sync + 'static,
    {
        let source = Arc::new(ResponseSource::Handler(Arc::new(handler)));
        Self::start_internal(source).await
    }

    async fn start_internal(source: Arc<ResponseSource>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind loopback HTTP server");
        let port = listener.local_addr().expect("local_addr").port();
        let requests = Arc::new(Mutex::new(Vec::new()));
        let count = Arc::new(AtomicUsize::new(0));
        let stop = Arc::new(Notify::new());

        let reqs_bg = Arc::clone(&requests);
        let count_bg = Arc::clone(&count);
        let src_bg = Arc::clone(&source);
        let stop_bg = Arc::clone(&stop);

        let task = tokio::spawn(async move {
            loop {
                tokio::select! {
                    _ = stop_bg.notified() => break,
                    accepted = listener.accept() => {
                        let Ok((stream, _)) = accepted else { break };
                        let reqs_c = Arc::clone(&reqs_bg);
                        let count_c = Arc::clone(&count_bg);
                        let src_c = Arc::clone(&src_bg);
                        tokio::spawn(async move {
                            let _ = handle_http_connection(stream, reqs_c, count_c, src_c).await;
                        });
                    }
                }
            }
        });

        Self {
            port,
            requests,
            count,
            source,
            stop,
            task: Some(task),
        }
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    pub fn base_url(&self) -> String {
        format!("http://127.0.0.1:{}", self.port)
    }

    pub fn url(&self, path: &str) -> String {
        if path.starts_with('/') {
            format!("http://127.0.0.1:{}{path}", self.port)
        } else {
            format!("http://127.0.0.1:{}/{path}", self.port)
        }
    }

    pub fn push_response(&self, resp: ScriptedResponse) {
        if let ResponseSource::Queue(q) = self.source.as_ref() {
            q.lock().unwrap_or_else(|p| p.into_inner()).push_back(resp);
        }
    }

    pub fn recorded_requests(&self) -> Vec<RecordedRequest> {
        self.requests
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone()
    }

    pub fn request_count(&self) -> usize {
        self.count.load(Ordering::SeqCst)
    }

    pub fn shutdown(&mut self) {
        self.stop.notify_waiters();
        if let Some(handle) = self.task.take() {
            handle.abort();
        }
    }
}

impl Drop for LoopbackHttpServer {
    fn drop(&mut self) {
        self.shutdown();
    }
}

async fn handle_http_connection(
    mut stream: TcpStream,
    requests: Arc<Mutex<Vec<RecordedRequest>>>,
    count: Arc<AtomicUsize>,
    source: Arc<ResponseSource>,
) -> io::Result<()> {
    let mut buf = Vec::with_capacity(4096);
    let mut chunk = [0u8; 4096];
    let head_end;

    loop {
        if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            head_end = pos;
            break;
        }
        let n = stream.read(&mut chunk).await?;
        if n == 0 {
            return Ok(());
        }
        buf.extend_from_slice(&chunk[..n]);
        if buf.len() > 256 * 1024 {
            return Ok(());
        }
    }

    let mut headers_arr = [httparse::EMPTY_HEADER; 64];
    let mut req = httparse::Request::new(&mut headers_arr);
    let parsed = req.parse(&buf[..head_end + 4]);
    let Ok(httparse::Status::Complete(_)) = parsed else {
        let _ = stream
            .write_all(b"HTTP/1.1 400 Bad Request\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
            .await;
        return Ok(());
    };

    let method = req.method.unwrap_or("").to_string();
    let raw_target = req.path.unwrap_or("/").to_string();
    let (path, query) = match raw_target.split_once('?') {
        Some((p, q)) => (p.to_string(), Some(q.to_string())),
        None => (raw_target.clone(), None),
    };

    let mut hdrs = Vec::new();
    let mut content_length: Option<usize> = None;
    let mut is_chunked = false;
    let mut expects_100 = false;
    for h in req.headers.iter() {
        let val = String::from_utf8_lossy(h.value).trim().to_string();
        if h.name.eq_ignore_ascii_case("Content-Length") {
            content_length = val.parse::<usize>().ok();
        } else if h.name.eq_ignore_ascii_case("Transfer-Encoding")
            && val.to_ascii_lowercase().contains("chunked")
        {
            is_chunked = true;
        } else if h.name.eq_ignore_ascii_case("Expect")
            && val.eq_ignore_ascii_case("100-continue")
        {
            expects_100 = true;
        }
        hdrs.push((h.name.to_string(), val));
    }

    if expects_100 {
        let _ = stream.write_all(b"HTTP/1.1 100 Continue\r\n\r\n").await;
    }

    let mut body_buf = buf[head_end + 4..].to_vec();
    let body = if is_chunked {
        loop {
            if let Some(decoded) = try_decode_chunked(&body_buf) {
                break decoded;
            }
            let n = stream.read(&mut chunk).await?;
            if n == 0 {
                break body_buf;
            }
            body_buf.extend_from_slice(&chunk[..n]);
        }
    } else if let Some(len) = content_length {
        while body_buf.len() < len {
            let n = stream.read(&mut chunk).await?;
            if n == 0 {
                break;
            }
            body_buf.extend_from_slice(&chunk[..n]);
        }
        body_buf.truncate(len);
        body_buf
    } else {
        body_buf
    };

    let recorded = RecordedRequest {
        method,
        raw_target,
        path,
        query,
        headers: hdrs,
        body,
    };
    requests
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .push(recorded.clone());
    count.fetch_add(1, Ordering::SeqCst);

    let resp = match source.as_ref() {
        ResponseSource::Queue(q) => q
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .pop_front()
            .unwrap_or_else(|| ScriptedResponse::status(500)),
        ResponseSource::Handler(h) => h(&recorded),
    };

    if let Some(delay) = resp.delay {
        tokio::time::sleep(delay).await;
    }
    if resp.abrupt_drop {
        drop(stream);
        return Ok(());
    }

    let mut head = format!("HTTP/1.1 {} {}\r\n", resp.status, resp.reason);
    let mut has_cl = false;
    let mut has_conn = false;
    for (k, v) in &resp.headers {
        if k.eq_ignore_ascii_case("Content-Length") {
            has_cl = true;
        }
        if k.eq_ignore_ascii_case("Connection") {
            has_conn = true;
        }
        head.push_str(&format!("{k}: {v}\r\n"));
    }
    if !has_cl && !resp.omit_content_length {
        let cl = resp.override_content_length.unwrap_or(resp.body.len());
        head.push_str(&format!("Content-Length: {cl}\r\n"));
    }
    if !has_conn {
        head.push_str("Connection: close\r\n");
    }
    head.push_str("\r\n");

    stream.write_all(head.as_bytes()).await?;
    if let Some(delay) = resp.body_delay {
        stream.flush().await?;
        tokio::time::sleep(delay).await;
    }

    if let Some(partial) = resp.partial_body_len {
        let end = partial.min(resp.body.len());
        if end > 0 {
            stream.write_all(&resp.body[..end]).await?;
        }
        stream.flush().await?;
        drop(stream);
        return Ok(());
    }

    if !resp.body.is_empty() {
        stream.write_all(&resp.body).await?;
    }
    let _ = stream.shutdown().await;
    Ok(())
}

fn try_decode_chunked(buf: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let mut pos = 0usize;
    loop {
        let rel = buf[pos..].windows(2).position(|w| w == b"\r\n")?;
        let line = std::str::from_utf8(&buf[pos..pos + rel]).ok()?;
        let size_hex = line.split(';').next()?.trim();
        let size = usize::from_str_radix(size_hex, 16).ok()?;
        pos += rel + 2;
        if size == 0 {
            // Require trailing CRLF after last-chunk (or trailers ending in CRLFCRLF).
            if buf.len() >= pos + 2 && &buf[pos..pos + 2] == b"\r\n" {
                return Some(out);
            }
            if buf[pos..].windows(4).any(|w| w == b"\r\n\r\n") {
                return Some(out);
            }
            return None;
        }
        if buf.len() < pos + size + 2 {
            return None;
        }
        out.extend_from_slice(&buf[pos..pos + size]);
        if &buf[pos + size..pos + size + 2] != b"\r\n" {
            return None;
        }
        pos += size + 2;
    }
}

/// Minimal loopback TCP listener bound to `127.0.0.1:0`.
pub struct LoopbackTcpServer {
    listener: TcpListener,
    addr: SocketAddr,
}

impl LoopbackTcpServer {
    pub async fn bind() -> io::Result<Self> {
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let addr = listener.local_addr()?;
        Ok(Self { listener, addr })
    }

    pub fn port(&self) -> u16 {
        self.addr.port()
    }

    pub fn addr(&self) -> SocketAddr {
        self.addr
    }

    pub async fn accept(&self) -> io::Result<(TcpStream, SocketAddr)> {
        self.listener.accept().await
    }

    pub async fn accept_and_exchange(&self, reply: &[u8]) -> io::Result<Vec<u8>> {
        let (mut stream, _) = self.listener.accept().await?;
        let mut buf = vec![0u8; 4096];
        let n = stream.read(&mut buf).await?;
        buf.truncate(n);
        if !reply.is_empty() {
            stream.write_all(reply).await?;
        }
        let _ = stream.shutdown().await;
        Ok(buf)
    }
}

/// Minimal loopback UDP socket bound to `127.0.0.1:0`.
pub struct LoopbackUdpSocket {
    socket: UdpSocket,
    addr: SocketAddr,
}

impl LoopbackUdpSocket {
    pub async fn bind() -> io::Result<Self> {
        let socket = UdpSocket::bind("127.0.0.1:0").await?;
        let addr = socket.local_addr()?;
        Ok(Self { socket, addr })
    }

    pub fn port(&self) -> u16 {
        self.addr.port()
    }

    pub fn addr(&self) -> SocketAddr {
        self.addr
    }

    pub fn socket(&self) -> &UdpSocket {
        &self.socket
    }

    pub async fn send_to(&self, buf: &[u8], target: SocketAddr) -> io::Result<usize> {
        self.socket.send_to(buf, target).await
    }

    pub async fn recv_from(&self, buf: &mut [u8]) -> io::Result<(usize, SocketAddr)> {
        self.socket.recv_from(buf).await
    }
}

/// Sends raw HTTP bytes over TCP to `127.0.0.1:port` and collects the raw response bytes.
pub async fn send_raw_http(port: u16, raw_bytes: &[u8]) -> Vec<u8> {
    let mut stream = TcpStream::connect(("127.0.0.1", port))
        .await
        .expect("connect to loopback port");
    stream
        .write_all(raw_bytes)
        .await
        .expect("write raw HTTP request");
    let mut out = Vec::new();
    let _ = tokio::time::timeout(Duration::from_secs(5), stream.read_to_end(&mut out)).await;
    out
}

/// Independent opaque-box PE32+ executable fixture builder for `pe_check` / `UpdateService` tests.
#[derive(Debug, Clone)]
pub struct PeFixtureBuilder {
    machine: u16,
    characteristics: u16,
    opt_magic: u16,
    subsystem: u16,
    version: VersionTuple,
    product_name: String,
}

impl PeFixtureBuilder {
    const VS_FFI_SIGNATURE: u32 = 0xFEEF_04BD;
    const RT_VERSION: u32 = 16;

    pub fn new(version: VersionTuple, product_name: impl Into<String>) -> Self {
        Self {
            machine: 0x8664,
            characteristics: 0x0022,
            opt_magic: 0x020B,
            subsystem: 2,
            version,
            product_name: product_name.into(),
        }
    }

    pub fn for_holm(version: VersionTuple) -> Self {
        Self::new(version, "Holm")
    }

    pub fn machine(mut self, machine: u16) -> Self {
        self.machine = machine;
        self
    }

    pub fn characteristics(mut self, characteristics: u16) -> Self {
        self.characteristics = characteristics;
        self
    }

    pub fn opt_magic(mut self, opt_magic: u16) -> Self {
        self.opt_magic = opt_magic;
        self
    }

    pub fn subsystem(mut self, subsystem: u16) -> Self {
        self.subsystem = subsystem;
        self
    }

    pub fn product_name(mut self, name: impl Into<String>) -> Self {
        self.product_name = name.into();
        self
    }

    pub fn x86(mut self) -> Self {
        self.machine = 0x014C;
        self.opt_magic = 0x010B;
        self
    }

    pub fn dll(mut self) -> Self {
        self.characteristics |= 0x2000;
        self
    }

    pub fn console(mut self) -> Self {
        self.subsystem = 3;
        self
    }

    pub fn elf_stub() -> Vec<u8> {
        b"\x7fELF\x02\x01\x01\x00\x00\x00\x00\x00\x00\x00\x00\x00".to_vec()
    }

    pub fn build(&self) -> Vec<u8> {
        let mut fixed = Vec::with_capacity(52);
        push_u32_le(&mut fixed, Self::VS_FFI_SIGNATURE);
        push_u32_le(&mut fixed, 0x0001_0000);
        push_u32_le(
            &mut fixed,
            (self.version.major << 16) | (self.version.minor & 0xFFFF),
        );
        push_u32_le(
            &mut fixed,
            (self.version.build << 16) | (self.version.revision & 0xFFFF),
        );
        push_u32_le(
            &mut fixed,
            (self.version.major << 16) | (self.version.minor & 0xFFFF),
        );
        push_u32_le(
            &mut fixed,
            (self.version.build << 16) | (self.version.revision & 0xFFFF),
        );
        push_u32_le(&mut fixed, 0x3F);
        push_u32_le(&mut fixed, 0);
        push_u32_le(&mut fixed, 0x40004);
        push_u32_le(&mut fixed, 1);
        push_u32_le(&mut fixed, 0);
        push_u32_le(&mut fixed, 0);
        push_u32_le(&mut fixed, 0);

        let prod_bytes = encode_utf16_nul(&self.product_name);
        let prod_block = build_version_block("ProductName", &prod_bytes, true, 1, &[]);
        let str_table = build_version_block("040904b0", &[], false, 1, &[prod_block]);
        let str_file_info = build_version_block("StringFileInfo", &[], false, 1, &[str_table]);
        let vs_blob = build_version_block("VS_VERSION_INFO", &fixed, false, 0, &[str_file_info]);

        let rsrc_rva: u32 = 0x2000;
        let mut rsrc = Vec::new();
        rsrc.extend_from_slice(&[0u8; 14]);
        push_u16_le(&mut rsrc, 1);
        push_u32_le(&mut rsrc, Self::RT_VERSION);
        push_u32_le(&mut rsrc, 0x8000_0000 | 24);

        rsrc.extend_from_slice(&[0u8; 14]);
        push_u16_le(&mut rsrc, 1);
        push_u32_le(&mut rsrc, 1);
        push_u32_le(&mut rsrc, 0x8000_0000 | 48);

        rsrc.extend_from_slice(&[0u8; 14]);
        push_u16_le(&mut rsrc, 1);
        push_u32_le(&mut rsrc, 0x0409);
        push_u32_le(&mut rsrc, 72);

        let blob_rel = 88u32;
        push_u32_le(&mut rsrc, rsrc_rva + blob_rel);
        push_u32_le(&mut rsrc, vs_blob.len() as u32);
        push_u32_le(&mut rsrc, 1200);
        push_u32_le(&mut rsrc, 0);

        rsrc.extend_from_slice(&vs_blob);
        while rsrc.len() < 0x200 {
            rsrc.push(0);
        }

        let mut pe = vec![0u8; 0x400];
        pe[0..2].copy_from_slice(b"MZ");
        pe[0x3C..0x40].copy_from_slice(&0x80u32.to_le_bytes());

        let off = 0x80usize;
        pe[off..off + 4].copy_from_slice(b"PE\0\0");
        let coff = off + 4;
        pe[coff..coff + 2].copy_from_slice(&self.machine.to_le_bytes());
        pe[coff + 2..coff + 4].copy_from_slice(&1u16.to_le_bytes());
        let opt_size = 240u16;
        pe[coff + 16..coff + 18].copy_from_slice(&opt_size.to_le_bytes());
        pe[coff + 18..coff + 20].copy_from_slice(&self.characteristics.to_le_bytes());

        let opt = coff + 20;
        pe[opt..opt + 2].copy_from_slice(&self.opt_magic.to_le_bytes());
        pe[opt + 68..opt + 70].copy_from_slice(&self.subsystem.to_le_bytes());
        pe[opt + 108..opt + 112].copy_from_slice(&16u32.to_le_bytes());
        pe[opt + 112 + 2 * 8..opt + 112 + 2 * 8 + 4].copy_from_slice(&rsrc_rva.to_le_bytes());
        pe[opt + 112 + 2 * 8 + 4..opt + 112 + 2 * 8 + 8]
            .copy_from_slice(&(rsrc.len() as u32).to_le_bytes());

        let sec = opt + opt_size as usize;
        pe[sec..sec + 5].copy_from_slice(b".rsrc");
        pe[sec + 8..sec + 12].copy_from_slice(&(rsrc.len() as u32).to_le_bytes());
        pe[sec + 12..sec + 16].copy_from_slice(&rsrc_rva.to_le_bytes());
        pe[sec + 16..sec + 20].copy_from_slice(&(rsrc.len() as u32).to_le_bytes());
        pe[sec + 20..sec + 24].copy_from_slice(&0x400u32.to_le_bytes());

        pe.extend_from_slice(&rsrc);
        pe
    }

    pub fn build_missing_rsrc(&self) -> Vec<u8> {
        let mut pe = self.build();
        let opt = 0x80 + 4 + 20;
        pe[opt + 112 + 2 * 8..opt + 112 + 2 * 8 + 8].fill(0);
        pe
    }

    pub fn build_missing_rt_version(&self) -> Vec<u8> {
        let mut pe = self.build();
        // Level 1 resource directory entry starts at 0x400 + 16; replace RT_VERSION (16) with RT_ICON (3).
        pe[0x400 + 16..0x400 + 20].copy_from_slice(&3u32.to_le_bytes());
        pe
    }

    pub fn build_bad_ffi_signature(&self) -> Vec<u8> {
        let mut pe = self.build();
        let sig = Self::VS_FFI_SIGNATURE.to_le_bytes();
        let pos = pe
            .windows(4)
            .position(|w| w == sig)
            .expect("VS_FFI_SIGNATURE in PE fixture");
        pe[pos..pos + 4].copy_from_slice(&0xDEAD_BEEFu32.to_le_bytes());
        pe
    }

    pub fn build_bad_lfanew(&self) -> Vec<u8> {
        let mut pe = self.build();
        pe[0x3C..0x40].copy_from_slice(&0xFFFF_FFFFu32.to_le_bytes());
        pe
    }
}

fn push_u16_le(buf: &mut Vec<u8>, v: u16) {
    buf.extend_from_slice(&v.to_le_bytes());
}

fn push_u32_le(buf: &mut Vec<u8>, v: u32) {
    buf.extend_from_slice(&v.to_le_bytes());
}

fn pad4(buf: &mut Vec<u8>) {
    while !buf.len().is_multiple_of(4) {
        buf.push(0);
    }
}

fn encode_utf16_nul(s: &str) -> Vec<u8> {
    let mut out = Vec::new();
    for u in s.encode_utf16() {
        out.extend_from_slice(&u.to_le_bytes());
    }
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}

fn build_version_block(
    key: &str,
    value: &[u8],
    value_len_in_words: bool,
    w_type: u16,
    children: &[Vec<u8>],
) -> Vec<u8> {
    let mut buf = Vec::new();
    push_u16_le(&mut buf, 0);
    let vlen = if value_len_in_words {
        (value.len() / 2) as u16
    } else {
        value.len() as u16
    };
    push_u16_le(&mut buf, vlen);
    push_u16_le(&mut buf, w_type);
    buf.extend_from_slice(&encode_utf16_nul(key));
    pad4(&mut buf);
    buf.extend_from_slice(value);
    for child in children {
        pad4(&mut buf);
        buf.extend_from_slice(child);
    }
    let total = buf.len() as u16;
    buf[0..2].copy_from_slice(&total.to_le_bytes());
    buf
}

#[derive(Debug, Clone)]
enum ZipEntrySpec {
    File {
        name: String,
        data: Vec<u8>,
        mode: Option<u32>,
    },
    Symlink {
        name: String,
        target: String,
    },
}

/// ZIP fixture builder supporting valid archives, symlinks (`0xA000`), path traversal, and duplicates.
#[derive(Debug, Default, Clone)]
pub struct ZipFixtureBuilder {
    entries: Vec<ZipEntrySpec>,
    duplicate_patches: Vec<(String, String)>,
}

impl ZipFixtureBuilder {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add_file(mut self, name: impl Into<String>, data: impl Into<Vec<u8>>) -> Self {
        self.entries.push(ZipEntrySpec::File {
            name: name.into(),
            data: data.into(),
            mode: None,
        });
        self
    }

    pub fn add_file_with_mode(
        mut self,
        name: impl Into<String>,
        data: impl Into<Vec<u8>>,
        mode: u32,
    ) -> Self {
        self.entries.push(ZipEntrySpec::File {
            name: name.into(),
            data: data.into(),
            mode: Some(mode),
        });
        self
    }

    pub fn add_symlink(mut self, name: impl Into<String>, target: impl Into<String>) -> Self {
        self.entries.push(ZipEntrySpec::Symlink {
            name: name.into(),
            target: target.into(),
        });
        self
    }

    /// Adds an entry whose name will be patched in the raw ZIP bytes to match an earlier `target_name`,
    /// creating a duplicate-entry archive without failing `ZipWriter`'s duplicate check.
    pub fn add_duplicate_entry(
        mut self,
        target_name: impl Into<String>,
        data: impl Into<Vec<u8>>,
    ) -> Self {
        let target = target_name.into();
        let placeholder = self.make_same_len_placeholder(&target);
        self.entries.push(ZipEntrySpec::File {
            name: placeholder.clone(),
            data: data.into(),
            mode: None,
        });
        self.duplicate_patches.push((placeholder, target));
        self
    }

    fn make_same_len_placeholder(&self, target: &str) -> String {
        const ALPHABET: &[u8] = b"ZYXWVUTSRQPONMLKJIHGFEDCBAzyxwvutsrqponmlkjihgfedcba0123456789_";
        let target_len = target.len();
        assert!(target_len > 0, "duplicate target name must not be empty");
        let base = ALPHABET.len();
        let max_combos = base.checked_pow(target_len as u32).unwrap_or(usize::MAX);
        for counter in self.duplicate_patches.len()..max_combos {
            let mut buf = vec![ALPHABET[0]; target_len];
            let mut n = counter;
            for b in buf.iter_mut().rev() {
                *b = ALPHABET[n % base];
                n /= base;
            }
            let candidate = String::from_utf8(buf).expect("ASCII placeholder");
            let collides = candidate == target
                || self.entries.iter().any(|e| match e {
                    ZipEntrySpec::File { name, .. } | ZipEntrySpec::Symlink { name, .. } => {
                        name == &candidate
                    }
                });
            if !collides {
                return candidate;
            }
        }
        panic!("exhausted same-length ZIP placeholder space for {target:?}");
    }

    pub fn build(&self) -> Vec<u8> {
        let cursor = Cursor::new(Vec::new());
        let mut writer = ZipWriter::new(cursor);
        for entry in &self.entries {
            match entry {
                ZipEntrySpec::File { name, data, mode } => {
                    let mut opts = SimpleFileOptions::default();
                    if let Some(m) = mode {
                        opts = opts.unix_permissions(*m);
                    }
                    writer
                        .start_file(name.as_str(), opts)
                        .expect("start_file in ZipFixtureBuilder");
                    writer
                        .write_all(data)
                        .expect("write_all in ZipFixtureBuilder");
                }
                ZipEntrySpec::Symlink { name, target } => {
                    writer
                        .add_symlink(name.as_str(), target.as_str(), SimpleFileOptions::default())
                        .expect("add_symlink in ZipFixtureBuilder");
                }
            }
        }
        let mut bytes = writer
            .finish()
            .expect("finish ZipFixtureBuilder")
            .into_inner();
        if !self.duplicate_patches.is_empty() {
            patch_zip_entry_names(&mut bytes, &self.duplicate_patches);
        }
        bytes
    }

    pub fn write_to(&self, path: &Path) -> io::Result<()> {
        fs::write(path, self.build())
    }

    pub fn valid_holm_zip(pe_bytes: &[u8]) -> Vec<u8> {
        Self::new()
            .add_file("Holm.exe", pe_bytes.to_vec())
            .add_file("LICENSE", b"MIT License".to_vec())
            .add_file("README.txt", b"Holm".to_vec())
            .build()
    }

    pub fn zip_slip(pe_bytes: &[u8]) -> Vec<u8> {
        Self::new()
            .add_file("../Holm.exe", pe_bytes.to_vec())
            .build()
    }

    pub fn symlink_zip(name: &str, target: &str) -> Vec<u8> {
        Self::new().add_symlink(name, target).build()
    }

    pub fn too_many_entries(pe_bytes: &[u8], total_entries: usize) -> Vec<u8> {
        let mut b = Self::new().add_file("Holm.exe", pe_bytes.to_vec());
        for i in 0..total_entries.saturating_sub(1) {
            b = b.add_file(format!("extra_{i}.txt"), b"x".to_vec());
        }
        b.build()
    }
}

/// Patches entry names in a finished ZIP archive strictly within Central Directory (`PK\x01\x02`)
/// and matching Local File Header (`PK\x03\x04`) filename slices located via the EOCD (`PK\x05\x06`),
/// never touching compressed file payloads or unrelated metadata.
fn patch_zip_entry_names(bytes: &mut [u8], patches: &[(String, String)]) {
    let min_eocd = 22usize;
    assert!(bytes.len() >= min_eocd, "ZIP archive too small for EOCD");
    let min_pos = bytes.len().saturating_sub(min_eocd + 65535);
    let eocd = (min_pos..=bytes.len() - min_eocd)
        .rev()
        .find(|&pos| {
            &bytes[pos..pos + 4] == b"PK\x05\x06" && {
                let comment_len = u16::from_le_bytes([bytes[pos + 20], bytes[pos + 21]]) as usize;
                pos + min_eocd + comment_len == bytes.len()
            }
        })
        .expect("EOCD signature PK\\x05\\x06 not found");

    let cd_entries = u16::from_le_bytes([bytes[eocd + 10], bytes[eocd + 11]]) as usize;
    let cd_size = u32::from_le_bytes([
        bytes[eocd + 12],
        bytes[eocd + 13],
        bytes[eocd + 14],
        bytes[eocd + 15],
    ]) as usize;
    let cd_offset = u32::from_le_bytes([
        bytes[eocd + 16],
        bytes[eocd + 17],
        bytes[eocd + 18],
        bytes[eocd + 19],
    ]) as usize;
    let cd_end = cd_offset + cd_size;
    assert!(cd_end <= eocd, "Central Directory extends past EOCD");

    let mut offset = cd_offset;
    for _ in 0..cd_entries {
        assert!(offset + 46 <= cd_end, "Central Directory header truncated");
        assert_eq!(
            &bytes[offset..offset + 4],
            b"PK\x01\x02",
            "unexpected Central Directory signature"
        );
        let name_len = u16::from_le_bytes([bytes[offset + 28], bytes[offset + 29]]) as usize;
        let extra_len = u16::from_le_bytes([bytes[offset + 30], bytes[offset + 31]]) as usize;
        let comment_len = u16::from_le_bytes([bytes[offset + 32], bytes[offset + 33]]) as usize;
        let lh_offset = u32::from_le_bytes([
            bytes[offset + 42],
            bytes[offset + 43],
            bytes[offset + 44],
            bytes[offset + 45],
        ]) as usize;

        let cd_name_start = offset + 46;
        let cd_name_end = cd_name_start + name_len;
        let next_offset = cd_name_end + extra_len + comment_len;
        assert!(next_offset <= cd_end, "Central Directory entry truncated");

        assert!(lh_offset + 30 <= cd_offset, "Local File Header out of bounds");
        assert_eq!(
            &bytes[lh_offset..lh_offset + 4],
            b"PK\x03\x04",
            "unexpected Local File Header signature"
        );
        let lh_name_len =
            u16::from_le_bytes([bytes[lh_offset + 26], bytes[lh_offset + 27]]) as usize;
        let lh_name_start = lh_offset + 30;
        let lh_name_end = lh_name_start + lh_name_len;
        assert!(lh_name_end <= cd_offset, "Local File Header name out of bounds");

        for (placeholder, target) in patches {
            let p_bytes = placeholder.as_bytes();
            let t_bytes = target.as_bytes();
            assert_eq!(p_bytes.len(), t_bytes.len());
            if &bytes[cd_name_start..cd_name_end] == p_bytes {
                assert_eq!(
                    &bytes[lh_name_start..lh_name_end],
                    p_bytes,
                    "Local File Header filename diverged from Central Directory"
                );
                bytes[cd_name_start..cd_name_end].copy_from_slice(t_bytes);
                bytes[lh_name_start..lh_name_end].copy_from_slice(t_bytes);
                break;
            }
        }

        offset = next_offset;
    }
    assert_eq!(offset, cd_end, "Central Directory size mismatch");
}

#[cfg(test)]
mod tests {
    use super::ZipFixtureBuilder;
    use std::io::{Cursor, Read};
    use zip::ZipArchive;

    #[test]
    fn zip_duplicate_entry_short_name_and_matching_payload_stay_intact() {
        let payload = b"ZZZZZZZZZZZZZZZZZZZZ".to_vec();
        let bytes = ZipFixtureBuilder::new()
            .add_file("a", payload.clone())
            .add_duplicate_entry("a", payload.clone())
            .build();

        // Confirm raw Central Directory actually contains 2 entries named "a"
        let eocd = bytes
            .windows(4)
            .rposition(|w| w == b"PK\x05\x06")
            .expect("EOCD");
        let cd_entries = u16::from_le_bytes([bytes[eocd + 10], bytes[eocd + 11]]);
        assert_eq!(cd_entries, 2);

        let mut archive = ZipArchive::new(Cursor::new(bytes)).expect("valid ZIP archive");
        assert!(archive.has_duplicate_names());
        let mut entry = archive.by_index(0).unwrap();
        assert_eq!(entry.name().unwrap(), "a");
        let mut out = Vec::new();
        entry.read_to_end(&mut out).unwrap();
        assert_eq!(out, payload);
    }
}

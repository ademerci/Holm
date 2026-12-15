//! Shared opaque-box test harness for `holm-tests`.
//!
//! Provides RAII temp directories, global-state locks, golden vector loaders,
//! DER SPKI builders, loopback HTTP/TCP/UDP servers, raw HTTP probes, and
//! synthetic PE32+/ZIP fixture builders using only offline-cached crates.

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::ffi::{OsStr, OsString};
use std::fs;
use std::io::{self, BufReader, BufWriter, Cursor, Write};
use std::net::{SocketAddr, SocketAddrV4};
use std::path::{Path, PathBuf};
#[cfg(target_os = "linux")]
use std::process::Stdio;
use std::process::{Child, Command, ExitStatus};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

use aws_lc_rs::agreement::{ECDH_P256, ECDH_P384, EphemeralPrivateKey};
use aws_lc_rs::digest;
use aws_lc_rs::rand::SystemRandom;
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use der::{Decode, Encode};
use holm_app::host::headless::{HeadlessHostDriver, HeadlessSession};
use holm_app::host::{
    FilePickerOptions, HostBackendKind, HostClipboard, HostError, HostEvent, HostEventLoopDriver,
    HostSession, HostWaker, HostWindow, HostWindowSpec, MenuItemSpec, ScreenMonitorInfo,
};
use holm_core::account::FirebaseEndpoints;
use holm_core::diag::Diag;
use holm_core::security::SecurityGuards;
use holm_core::settings::AppSettings;
use holm_core::sharing::{IdentitySeal, LanCandidate, SharingError, SharingSystem};
use holm_core::spring::Spring;
use holm_core::updates::VersionTuple;
use holm_platform::{
    AppIcon, AppVolumeEntry, AppVolumePlatform, AudioOutput, AudioPlatform, BoxFuture, ClipPrivacy,
    ClipboardPlatform, ForegroundPlatform, ForegroundWindow, IdentityPlatform, MediaPlatform,
    MediaState, MediaTimeline, NativeWindow, ScreenGrabber, ScreenImage, ScreenPlatform,
    SensorActivity, SensorPlatform, SoundPlatform, Subscription, UnixIdentityPlatform,
};
use holm_ui::SurfaceRole;
use spki::{AlgorithmIdentifierRef, ObjectIdentifier};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream, UdpSocket};
use tokio::sync::{Notify, mpsc};
use tokio::task::JoinHandle;
use zip::ZipWriter;
use zip::write::SimpleFileOptions;

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(1);
static INBOX_EVENT_COUNTER: AtomicU64 = AtomicU64::new(1);
static SPRING_LOCK: Mutex<()> = Mutex::new(());
static DIAG_LOG_LOCK: Mutex<()> = Mutex::new(());
#[cfg(target_os = "linux")]
static XVFB_PROBE_LOCK: Mutex<()> = Mutex::new(());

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

// ============================================================================
// E2E-M3 Sharing, IdentitySeal, Inbox (HTTP/NDJSON/WS) & Firebase Harnesses
// ============================================================================

/// Configurable [`SharingSystem`] for disk-space, LAN candidate, and broadcast tests.
#[derive(Debug, Clone, Default)]
pub struct TestSharingSystem {
    pub free_bytes: Option<u64>,
    pub candidates: Vec<LanCandidate>,
    pub broadcast_targets: Vec<SocketAddrV4>,
}

impl TestSharingSystem {
    pub fn with_free_bytes(free_bytes: Option<u64>) -> Self {
        Self {
            free_bytes,
            candidates: Vec::new(),
            broadcast_targets: Vec::new(),
        }
    }

    pub fn with_candidates(candidates: Vec<LanCandidate>) -> Self {
        Self {
            free_bytes: None,
            candidates,
            broadcast_targets: Vec::new(),
        }
    }
}

impl SharingSystem for TestSharingSystem {
    fn available_free_bytes(&self, _folder: &Path) -> Option<u64> {
        self.free_bytes
    }

    fn lan_candidates(&self) -> Vec<LanCandidate> {
        self.candidates.clone()
    }

    fn ipv4_broadcast_targets(&self, port: u16) -> Vec<SocketAddrV4> {
        self.broadcast_targets
            .iter()
            .map(|t| SocketAddrV4::new(*t.ip(), if t.port() == 0 { port } else { t.port() }))
            .collect()
    }
}

/// [`IdentitySeal`] adapter backed by [`UnixIdentityPlatform`] (`0600` `secret.key`).
#[derive(Debug, Clone)]
pub struct UnixIdentitySeal {
    inner: UnixIdentityPlatform,
    device_name: String,
}

impl UnixIdentitySeal {
    pub fn new(folder: impl AsRef<Path>) -> Self {
        Self {
            inner: UnixIdentityPlatform::new(folder),
            device_name: "Test-PC".to_string(),
        }
    }

    pub fn with_device_name(mut self, device_name: impl Into<String>) -> Self {
        self.device_name = device_name.into();
        self
    }

    pub fn platform(&self) -> &UnixIdentityPlatform {
        &self.inner
    }
}

impl IdentitySeal for UnixIdentitySeal {
    fn protect(&self, data: &[u8], entropy: &[u8]) -> Result<Vec<u8>, SharingError> {
        self.inner
            .protect(data, entropy)
            .map_err(|e| SharingError::Identity(e.to_string()))
    }

    fn unprotect(&self, data: &[u8], entropy: &[u8]) -> Result<Vec<u8>, SharingError> {
        self.inner
            .unprotect(data, entropy)
            .map_err(|e| SharingError::Identity(e.to_string()))
    }

    fn account_name(&self) -> String {
        self.inner.account_name()
    }

    fn device_name(&self) -> String {
        self.device_name.clone()
    }
}

#[derive(Debug, Clone)]
struct InboxStoredEvent {
    id: String,
    time: i64,
    topic: String,
    message: String,
}

impl InboxStoredEvent {
    fn to_json_line(&self) -> String {
        serde_json::json!({
            "id": self.id,
            "time": self.time,
            "event": "message",
            "topic": self.topic,
            "message": self.message,
        })
        .to_string()
    }
}

#[derive(Debug, Clone)]
enum InboxStreamCmd {
    Event(InboxStoredEvent),
    CloseStream,
}

#[derive(Debug, Clone)]
struct PostOverride {
    topic: Option<String>,
    status: u16,
    body: String,
}

struct InboxServerState {
    topics: HashMap<String, Vec<InboxStoredEvent>>,
    subscribers: HashMap<String, Vec<mpsc::UnboundedSender<InboxStreamCmd>>>,
    post_overrides: VecDeque<PostOverride>,
    ws_oversize_next: bool,
    required_ws_read_token: Option<String>,
    ws_ping_on_next_connect: Option<Vec<u8>>,
    ws_pongs: Vec<Vec<u8>>,
    recorded: Vec<RecordedRequest>,
    ws_upgrades: Vec<(String, Vec<(String, String)>)>,
    next_seq: u64,
    last_time: i64,
}

impl InboxServerState {
    fn new() -> Self {
        Self {
            topics: HashMap::new(),
            subscribers: HashMap::new(),
            post_overrides: VecDeque::new(),
            ws_oversize_next: false,
            required_ws_read_token: None,
            ws_ping_on_next_connect: None,
            ws_pongs: Vec::new(),
            recorded: Vec::new(),
            ws_upgrades: Vec::new(),
            next_seq: 1,
            last_time: jiff::Timestamp::now().as_second(),
        }
    }

    fn next_event_meta(&mut self) -> (String, i64) {
        let seq = INBOX_EVENT_COUNTER.fetch_add(1, Ordering::Relaxed);
        self.next_seq += 1;
        let now = jiff::Timestamp::now().as_second();
        let ts = now.max(self.last_time);
        self.last_time = ts;
        (format!("ev{seq:08}"), ts)
    }

    fn push_event_locked(&mut self, ev: InboxStoredEvent) {
        let topic = ev.topic.clone();
        self.topics.entry(topic.clone()).or_default().push(ev.clone());
        if let Some(subs) = self.subscribers.get_mut(&topic) {
            subs.retain(|tx| tx.send(InboxStreamCmd::Event(ev.clone())).is_ok());
        }
    }
}

/// Async loopback Friends Inbox server supporting:
/// - `POST /<topic>` (records `Cache: no`, programmable error codes, live broadcast)
/// - `GET /<topic>/json?poll=1&since=12h` (invite poll NDJSON)
/// - `GET /<topic>/json[?since=<i64>]` (chunked streaming NDJSON)
/// - `GET /<topic>/ws[?since=<i64>]` (RFC 6455 WebSocket upgrade validating `X-Holm-Read-Token`,
///   ping/pong, live broadcast, and `>64 KiB` oversized frame injection)
pub struct LoopbackInboxServer {
    port: u16,
    state: Arc<Mutex<InboxServerState>>,
    count: Arc<AtomicUsize>,
    stop: Arc<Notify>,
    task: Option<JoinHandle<()>>,
}

impl LoopbackInboxServer {
    pub async fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind LoopbackInboxServer");
        let port = listener.local_addr().expect("local_addr").port();
        let state = Arc::new(Mutex::new(InboxServerState::new()));
        let count = Arc::new(AtomicUsize::new(0));
        let stop = Arc::new(Notify::new());

        let st_bg = Arc::clone(&state);
        let cnt_bg = Arc::clone(&count);
        let stop_bg = Arc::clone(&stop);

        let task = tokio::spawn(async move {
            loop {
                tokio::select! {
                    _ = stop_bg.notified() => break,
                    accepted = listener.accept() => {
                        let Ok((stream, _)) = accepted else { break };
                        let st_c = Arc::clone(&st_bg);
                        let cnt_c = Arc::clone(&cnt_bg);
                        tokio::spawn(async move {
                            let _ = handle_inbox_connection(stream, st_c, cnt_c).await;
                        });
                    }
                }
            }
        });

        Self {
            port,
            state,
            count,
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

    pub fn queue_post_error(&self, status: u16, body: impl Into<String>) {
        self.state
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .post_overrides
            .push_back(PostOverride {
                topic: None,
                status,
                body: body.into(),
            });
    }

    pub fn queue_post_error_for_topic(
        &self,
        topic: impl Into<String>,
        status: u16,
        body: impl Into<String>,
    ) {
        self.state
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .post_overrides
            .push_back(PostOverride {
                topic: Some(topic.into()),
                status,
                body: body.into(),
            });
    }

    pub fn set_ws_oversize_on_next_connect(&self, enable: bool) {
        self.state
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .ws_oversize_next = enable;
    }

    pub fn set_required_ws_read_token(&self, token: Option<String>) {
        self.state
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .required_ws_read_token = token;
    }

    pub fn set_ws_ping_on_next_connect(&self, payload: Option<Vec<u8>>) {
        self.state
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .ws_ping_on_next_connect = payload;
    }

    pub fn ws_pongs(&self) -> Vec<Vec<u8>> {
        self.state
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .ws_pongs
            .clone()
    }

    pub fn push_event(&self, topic: &str, id: &str, time: i64, message: &str) {
        let mut st = self.state.lock().unwrap_or_else(|p| p.into_inner());
        st.push_event_locked(InboxStoredEvent {
            id: id.to_string(),
            time,
            topic: topic.to_string(),
            message: message.to_string(),
        });
    }

    pub fn close_active_streams(&self, topic: &str) {
        let mut st = self.state.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(subs) = st.subscribers.get_mut(topic) {
            for tx in subs.drain(..) {
                let _ = tx.send(InboxStreamCmd::CloseStream);
            }
        }
    }

    pub fn recorded_requests(&self) -> Vec<RecordedRequest> {
        self.state
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .recorded
            .clone()
    }

    pub fn post_requests_for(&self, topic: &str) -> Vec<RecordedRequest> {
        let expected_path = format!("/{topic}");
        self.recorded_requests()
            .into_iter()
            .filter(|r| r.method == "POST" && (r.path == expected_path || percent_decode_path(&r.path) == expected_path))
            .collect()
    }

    pub fn ws_upgrade_headers(&self) -> Vec<(String, Vec<(String, String)>)> {
        self.state
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .ws_upgrades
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

impl Drop for LoopbackInboxServer {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn percent_decode_path(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let Ok(hex_str) = std::str::from_utf8(&bytes[i + 1..i + 3])
            && let Ok(val) = u8::from_str_radix(hex_str, 16)
        {
            out.push(val);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn parse_query_param(query: Option<&str>, key: &str) -> Option<String> {
    let q = query?;
    for (k, v) in url::form_urlencoded::parse(q.as_bytes()) {
        if k == key {
            return Some(v.into_owned());
        }
    }
    None
}

async fn read_http_head_and_body(
    stream: &mut TcpStream,
) -> io::Result<Option<(RecordedRequest, bool)>> {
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
            return Ok(None);
        }
        buf.extend_from_slice(&chunk[..n]);
        if buf.len() > 256 * 1024 {
            return Ok(None);
        }
    }

    let mut headers_arr = [httparse::EMPTY_HEADER; 64];
    let mut req = httparse::Request::new(&mut headers_arr);
    let parsed = req.parse(&buf[..head_end + 4]);
    let Ok(httparse::Status::Complete(_)) = parsed else {
        let _ = stream
            .write_all(b"HTTP/1.1 400 Bad Request\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
            .await;
        return Ok(None);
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
    let mut is_ws_upgrade = false;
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
        } else if h.name.eq_ignore_ascii_case("Upgrade")
            && val.eq_ignore_ascii_case("websocket")
        {
            is_ws_upgrade = true;
        }
        hdrs.push((h.name.to_string(), val));
    }

    if expects_100 {
        let _ = stream.write_all(b"HTTP/1.1 100 Continue\r\n\r\n").await;
    }

    let mut body_buf = buf[head_end + 4..].to_vec();
    let body = if is_ws_upgrade {
        body_buf
    } else if is_chunked {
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

    Ok(Some((
        RecordedRequest {
            method,
            raw_target,
            path,
            query,
            headers: hdrs,
            body,
        },
        is_ws_upgrade,
    )))
}

async fn handle_inbox_connection(
    mut stream: TcpStream,
    state: Arc<Mutex<InboxServerState>>,
    count: Arc<AtomicUsize>,
) -> io::Result<()> {
    let Some((req, is_ws)) = read_http_head_and_body(&mut stream).await? else {
        return Ok(());
    };
    count.fetch_add(1, Ordering::SeqCst);
    {
        let mut st = state.lock().unwrap_or_else(|p| p.into_inner());
        st.recorded.push(req.clone());
    }

    let decoded_path = percent_decode_path(&req.path);
    if is_ws && req.method == "GET" && decoded_path.ends_with("/ws") {
        let topic = decoded_path
            .trim_start_matches('/')
            .strip_suffix("/ws")
            .unwrap_or("")
            .to_string();
        return handle_inbox_ws(stream, req, topic, state).await;
    }

    if req.method == "GET" && decoded_path.ends_with("/json") {
        let topic = decoded_path
            .trim_start_matches('/')
            .strip_suffix("/json")
            .unwrap_or("")
            .to_string();
        let is_poll = parse_query_param(req.query.as_deref(), "poll").as_deref() == Some("1");
        if is_poll {
            let mut body = String::new();
            {
                let st = state.lock().unwrap_or_else(|p| p.into_inner());
                if let Some(events) = st.topics.get(&topic) {
                    for ev in events {
                        body.push_str(&ev.to_json_line());
                        body.push('\n');
                    }
                }
            }
            let head = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/x-ndjson\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            stream.write_all(head.as_bytes()).await?;
            stream.write_all(body.as_bytes()).await?;
            let _ = stream.shutdown().await;
            return Ok(());
        }

        // Chunked NDJSON stream
        let since = parse_query_param(req.query.as_deref(), "since").and_then(|s| s.parse::<i64>().ok());
        let (tx, mut rx) = mpsc::unbounded_channel();
        let initial_events: Vec<InboxStoredEvent> = {
            let mut st = state.lock().unwrap_or_else(|p| p.into_inner());
            st.subscribers.entry(topic.clone()).or_default().push(tx);
            st.topics
                .get(&topic)
                .map(|list| {
                    list.iter()
                        .filter(|ev| since.is_none_or(|s| ev.time >= s))
                        .cloned()
                        .collect()
                })
                .unwrap_or_default()
        };

        stream
            .write_all(
                b"HTTP/1.1 200 OK\r\nContent-Type: application/x-ndjson\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n",
            )
            .await?;
        let open_line = format!(
            "{{\"id\":\"open\",\"time\":{},\"event\":\"open\",\"topic\":\"{topic}\"}}\n",
            jiff::Timestamp::now().as_second()
        );
        write_http_chunk(&mut stream, open_line.as_bytes()).await?;
        for ev in initial_events {
            let mut line = ev.to_json_line();
            line.push('\n');
            write_http_chunk(&mut stream, line.as_bytes()).await?;
        }
        stream.flush().await?;

        while let Some(cmd) = rx.recv().await {
            match cmd {
                InboxStreamCmd::Event(ev) => {
                    let mut line = ev.to_json_line();
                    line.push('\n');
                    if write_http_chunk(&mut stream, line.as_bytes()).await.is_err() {
                        break;
                    }
                    if stream.flush().await.is_err() {
                        break;
                    }
                }
                InboxStreamCmd::CloseStream => {
                    let _ = stream.write_all(b"0\r\n\r\n").await;
                    let _ = stream.flush().await;
                    break;
                }
            }
        }
        let _ = stream.shutdown().await;
        return Ok(());
    }

    if req.method == "POST" {
        let topic = decoded_path.trim_start_matches('/').to_string();
        let override_resp = {
            let mut st = state.lock().unwrap_or_else(|p| p.into_inner());
            if let Some(pos) = st
                .post_overrides
                .iter()
                .position(|ov| ov.topic.as_deref().is_none_or(|t| t == topic))
            {
                st.post_overrides.remove(pos)
            } else {
                None
            }
        };
        if let Some(ov) = override_resp {
            let reason = http::StatusCode::from_u16(ov.status)
                .ok()
                .and_then(|s| s.canonical_reason())
                .unwrap_or("Error");
            let head = format!(
                "HTTP/1.1 {} {reason}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                ov.status,
                ov.body.len()
            );
            stream.write_all(head.as_bytes()).await?;
            stream.write_all(ov.body.as_bytes()).await?;
            let _ = stream.shutdown().await;
            return Ok(());
        }

        let msg_text = String::from_utf8_lossy(&req.body).into_owned();
        let ev = {
            let mut st = state.lock().unwrap_or_else(|p| p.into_inner());
            let (id, time) = st.next_event_meta();
            let ev = InboxStoredEvent {
                id,
                time,
                topic: topic.clone(),
                message: msg_text,
            };
            st.push_event_locked(ev.clone());
            ev
        };
        let resp_body = ev.to_json_line();
        let head = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            resp_body.len()
        );
        stream.write_all(head.as_bytes()).await?;
        stream.write_all(resp_body.as_bytes()).await?;
        let _ = stream.shutdown().await;
        return Ok(());
    }

    stream
        .write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
        .await?;
    let _ = stream.shutdown().await;
    Ok(())
}

async fn write_http_chunk(stream: &mut TcpStream, data: &[u8]) -> io::Result<()> {
    let prefix = format!("{:x}\r\n", data.len());
    stream.write_all(prefix.as_bytes()).await?;
    stream.write_all(data).await?;
    stream.write_all(b"\r\n").await
}

async fn handle_inbox_ws(
    mut stream: TcpStream,
    req: RecordedRequest,
    topic: String,
    state: Arc<Mutex<InboxServerState>>,
) -> io::Result<()> {
    let Some(ws_key) = req.header("Sec-WebSocket-Key") else {
        stream
            .write_all(b"HTTP/1.1 400 Bad Request\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
            .await?;
        return Ok(());
    };

    let required_tok = {
        state
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .required_ws_read_token
            .clone()
    };
    if let Some(expected_tok) = required_tok
        && req.header("X-Holm-Read-Token") != Some(expected_tok.as_str())
    {
        stream
            .write_all(b"HTTP/1.1 401 Unauthorized\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
            .await?;
        let _ = stream.shutdown().await;
        return Ok(());
    }

    let mut sha = digest::Context::new(&digest::SHA1_FOR_LEGACY_USE_ONLY);
    sha.update(ws_key.as_bytes());
    sha.update(b"258EAFA5-E914-47DA-95CA-C5AB0DC85B11");
    let accept = STANDARD.encode(sha.finish().as_ref());

    let since =
        parse_query_param(req.query.as_deref(), "since").and_then(|s| s.parse::<i64>().ok());
    let (tx, mut rx) = mpsc::unbounded_channel();
    let (initial_events, send_oversize, send_ping) = {
        let mut st = state.lock().unwrap_or_else(|p| p.into_inner());
        st.ws_upgrades.push((req.raw_target.clone(), req.headers.clone()));
        st.subscribers.entry(topic.clone()).or_default().push(tx);
        let oversize = std::mem::take(&mut st.ws_oversize_next);
        let ping_payload = st.ws_ping_on_next_connect.take();
        let evs: Vec<InboxStoredEvent> = st
            .topics
            .get(&topic)
            .map(|list| {
                list.iter()
                    .filter(|ev| since.is_none_or(|s| ev.time >= s))
                    .cloned()
                    .collect()
            })
            .unwrap_or_default();
        (evs, oversize, ping_payload)
    };

    let upgrade_resp = format!(
        "HTTP/1.1 101 Switching Protocols\r\n\
         Upgrade: websocket\r\n\
         Connection: Upgrade\r\n\
         Sec-WebSocket-Accept: {accept}\r\n\r\n"
    );
    stream.write_all(upgrade_resp.as_bytes()).await?;

    let open_line = format!(
        "{{\"id\":\"open\",\"time\":{},\"event\":\"open\",\"topic\":\"{topic}\"}}",
        jiff::Timestamp::now().as_second()
    );
    write_ws_server_frame(&mut stream, 0x1, open_line.as_bytes()).await?;

    if send_oversize {
        let huge = vec![b'x'; 65_537];
        let _ = write_ws_server_frame(&mut stream, 0x1, &huge).await;
        let _ = stream.shutdown().await;
        return Ok(());
    }

    if let Some(ping_payload) = send_ping {
        write_ws_server_frame(&mut stream, 0x9, &ping_payload).await?;
    }

    for ev in initial_events {
        write_ws_server_frame(&mut stream, 0x1, ev.to_json_line().as_bytes()).await?;
    }
    stream.flush().await?;

    loop {
        tokio::select! {
            cmd_opt = rx.recv() => {
                match cmd_opt {
                    Some(InboxStreamCmd::Event(ev)) => {
                        if write_ws_server_frame(&mut stream, 0x1, ev.to_json_line().as_bytes()).await.is_err() {
                            break;
                        }
                        if stream.flush().await.is_err() {
                            break;
                        }
                    }
                    Some(InboxStreamCmd::CloseStream) | None => {
                        let _ = write_ws_server_frame(&mut stream, 0x8, &[]).await;
                        break;
                    }
                }
            }
            frame_res = read_ws_client_frame(&mut stream) => {
                match frame_res {
                    Ok(Some((0x8, _))) | Ok(None) => break,
                    Err(_) => {
                        let _ = write_ws_server_frame(&mut stream, 0x8, &1002u16.to_be_bytes()).await;
                        break;
                    }
                    Ok(Some((0x9, payload))) => {
                        let _ = write_ws_server_frame(&mut stream, 0xA, &payload).await;
                    }
                    Ok(Some((0xA, payload))) => {
                        state
                            .lock()
                            .unwrap_or_else(|p| p.into_inner())
                            .ws_pongs
                            .push(payload);
                    }
                    Ok(Some(_)) => {}
                }
            }
        }
    }
    let _ = stream.shutdown().await;
    Ok(())
}

async fn write_ws_server_frame(stream: &mut TcpStream, opcode: u8, payload: &[u8]) -> io::Result<()> {
    let mut header = Vec::with_capacity(10);
    header.push(0x80 | (opcode & 0x0F));
    if payload.len() < 126 {
        header.push(payload.len() as u8);
    } else if payload.len() <= u16::MAX as usize {
        header.push(126);
        header.extend_from_slice(&(payload.len() as u16).to_be_bytes());
    } else {
        header.push(127);
        header.extend_from_slice(&(payload.len() as u64).to_be_bytes());
    }
    stream.write_all(&header).await?;
    if !payload.is_empty() {
        stream.write_all(payload).await?;
    }
    Ok(())
}

async fn read_ws_client_frame(stream: &mut TcpStream) -> io::Result<Option<(u8, Vec<u8>)>> {
    let mut hdr = [0u8; 2];
    match stream.read_exact(&mut hdr).await {
        Ok(_) => {}
        Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => return Ok(None),
        Err(e) => return Err(e),
    }
    let opcode = hdr[0] & 0x0F;
    let masked = (hdr[1] & 0x80) != 0;
    if !masked {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "RFC 6455 §5.1 requires client-to-server WebSocket frames to be masked",
        ));
    }
    let mut len = (hdr[1] & 0x7F) as u64;
    if len == 126 {
        let mut b = [0u8; 2];
        stream.read_exact(&mut b).await?;
        len = u16::from_be_bytes(b) as u64;
    } else if len == 127 {
        let mut b = [0u8; 8];
        stream.read_exact(&mut b).await?;
        len = u64::from_be_bytes(b);
    }
    if len > 256 * 1024 {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "WS client frame too large"));
    }
    let mut mask = [0u8; 4];
    stream.read_exact(&mut mask).await?;
    let mut payload = vec![0u8; len as usize];
    if !payload.is_empty() {
        stream.read_exact(&mut payload).await?;
    }
    for (i, b) in payload.iter_mut().enumerate() {
        *b ^= mask[i % 4];
    }
    Ok(Some((opcode, payload)))
}

// ============================================================================
// Loopback Firebase Auth + Firestore REST Mock Server
// ============================================================================

#[derive(Debug, Clone)]
struct FirebaseMockUser {
    email: String,
    password: String,
    id_tokens: Vec<String>,
    refresh_tokens: Vec<String>,
}

#[derive(Debug, Clone)]
struct FirebaseMockDoc {
    fields: BTreeMap<String, String>,
    update_time: String,
}

struct FirebaseServerState {
    users: HashMap<String, FirebaseMockUser>,
    docs: HashMap<String, FirebaseMockDoc>,
    recorded: Vec<RecordedRequest>,
    next_uid: u64,
    next_tok: u64,
    next_ver: u64,
    scripted_responses: VecDeque<ScriptedResponse>,
    fail_patch_precondition_remaining: usize,
    force_refresh_error: Option<String>,
    rotate_refresh_on_refresh: bool,
}

impl FirebaseServerState {
    fn new() -> Self {
        Self {
            users: HashMap::new(),
            docs: HashMap::new(),
            recorded: Vec::new(),
            next_uid: 1,
            next_tok: 1,
            next_ver: 1,
            scripted_responses: VecDeque::new(),
            fail_patch_precondition_remaining: 0,
            force_refresh_error: None,
            rotate_refresh_on_refresh: false,
        }
    }

    fn next_token(&mut self, prefix: &str) -> String {
        let id = self.next_tok;
        self.next_tok += 1;
        format!("{prefix}-{id}")
    }

    fn next_update_time(&mut self) -> String {
        let v = self.next_ver;
        self.next_ver += 1;
        format!("2026-12-01T16:30:{:02}.{:06}Z", v % 60, v)
    }
}

/// Async loopback Firebase Auth + Firestore REST mock server bound to `127.0.0.1:0`.
pub struct LoopbackFirebaseServer {
    port: u16,
    state: Arc<Mutex<FirebaseServerState>>,
    count: Arc<AtomicUsize>,
    stop: Arc<Notify>,
    task: Option<JoinHandle<()>>,
}

impl LoopbackFirebaseServer {
    pub async fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind LoopbackFirebaseServer");
        let port = listener.local_addr().expect("local_addr").port();
        let state = Arc::new(Mutex::new(FirebaseServerState::new()));
        let count = Arc::new(AtomicUsize::new(0));
        let stop = Arc::new(Notify::new());

        let st_bg = Arc::clone(&state);
        let cnt_bg = Arc::clone(&count);
        let stop_bg = Arc::clone(&stop);

        let task = tokio::spawn(async move {
            loop {
                tokio::select! {
                    _ = stop_bg.notified() => break,
                    accepted = listener.accept() => {
                        let Ok((stream, _)) = accepted else { break };
                        let st_c = Arc::clone(&st_bg);
                        let cnt_c = Arc::clone(&cnt_bg);
                        tokio::spawn(async move {
                            let _ = handle_firebase_connection(stream, st_c, cnt_c).await;
                        });
                    }
                }
            }
        });

        Self {
            port,
            state,
            count,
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

    pub fn endpoints(&self) -> FirebaseEndpoints {
        let base = self.base_url();
        FirebaseEndpoints {
            auth_base_url: format!("{base}/v1"),
            token_url: format!("{base}/v1/token"),
            firestore_base_url: format!("{base}/v1"),
        }
    }

    pub fn push_scripted_response(&self, resp: ScriptedResponse) {
        self.state
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .scripted_responses
            .push_back(resp);
    }

    pub fn set_fail_patch_precondition_count(&self, count: usize) {
        self.state
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .fail_patch_precondition_remaining = count;
    }

    pub fn set_force_refresh_error(&self, code: Option<&str>) {
        self.state
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .force_refresh_error = code.map(str::to_string);
    }

    pub fn set_rotate_refresh_on_refresh(&self, rotate: bool) {
        self.state
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .rotate_refresh_on_refresh = rotate;
    }

    pub fn doc_keys(&self) -> Vec<String> {
        self.state
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .docs
            .keys()
            .cloned()
            .collect()
    }

    pub fn doc_fields(&self, path: &str) -> Option<BTreeMap<String, String>> {
        let needle = path.trim_start_matches('/');
        self.state
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .docs
            .get(needle)
            .map(|d| d.fields.clone())
    }

    pub fn user_count(&self) -> usize {
        self.state
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .users
            .len()
    }

    pub fn recorded_requests(&self) -> Vec<RecordedRequest> {
        self.state
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .recorded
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

impl Drop for LoopbackFirebaseServer {
    fn drop(&mut self) {
        self.shutdown();
    }
}

async fn handle_firebase_connection(
    mut stream: TcpStream,
    state: Arc<Mutex<FirebaseServerState>>,
    count: Arc<AtomicUsize>,
) -> io::Result<()> {
    let Some((req, _)) = read_http_head_and_body(&mut stream).await? else {
        return Ok(());
    };
    count.fetch_add(1, Ordering::SeqCst);

    let scripted_opt = {
        let mut st = state.lock().unwrap_or_else(|p| p.into_inner());
        st.recorded.push(req.clone());
        st.scripted_responses.pop_front()
    };

    if let Some(resp) = scripted_opt {
        write_scripted_http_response(stream, resp).await?;
        return Ok(());
    }

    let resp = dispatch_firebase_request(&req, &state);
    write_scripted_http_response(stream, resp).await
}

async fn write_scripted_http_response(
    mut stream: TcpStream,
    resp: ScriptedResponse,
) -> io::Result<()> {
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
    if !resp.body.is_empty() {
        stream.write_all(&resp.body).await?;
    }
    let _ = stream.shutdown().await;
    Ok(())
}

fn firebase_error_json(status: u16, code: &str) -> ScriptedResponse {
    ScriptedResponse::json(
        status,
        serde_json::json!({
            "error": {
                "code": status,
                "message": code,
                "status": code,
            }
        })
        .to_string(),
    )
}

fn dispatch_firebase_request(
    req: &RecordedRequest,
    state: &Arc<Mutex<FirebaseServerState>>,
) -> ScriptedResponse {
    let mut st = state.lock().unwrap_or_else(|p| p.into_inner());
    let path = req.path.as_str();

    if req.method == "POST" && path == "/v1/accounts:signUp" {
        let Ok(val) = serde_json::from_slice::<serde_json::Value>(&req.body) else {
            return firebase_error_json(400, "INVALID_JSON");
        };
        let email = val.get("email").and_then(|v| v.as_str()).unwrap_or("").to_string();
        let password = val.get("password").and_then(|v| v.as_str()).unwrap_or("").to_string();
        if st.users.values().any(|u| u.email.eq_ignore_ascii_case(&email)) {
            return firebase_error_json(400, "EMAIL_EXISTS");
        }
        let uid = format!("uid-{}", st.next_uid);
        st.next_uid += 1;
        let id_tok = st.next_token("id");
        let ref_tok = st.next_token("ref");
        st.users.insert(
            uid.clone(),
            FirebaseMockUser {
                email: email.clone(),
                password,
                id_tokens: vec![id_tok.clone()],
                refresh_tokens: vec![ref_tok.clone()],
            },
        );
        return ScriptedResponse::json(
            200,
            serde_json::json!({
                "localId": uid,
                "email": email,
                "idToken": id_tok,
                "refreshToken": ref_tok,
                "expiresIn": "3600"
            })
            .to_string(),
        );
    }

    if req.method == "POST" && path == "/v1/accounts:signInWithPassword" {
        let Ok(val) = serde_json::from_slice::<serde_json::Value>(&req.body) else {
            return firebase_error_json(400, "INVALID_JSON");
        };
        let email = val.get("email").and_then(|v| v.as_str()).unwrap_or("");
        let password = val.get("password").and_then(|v| v.as_str()).unwrap_or("");
        let found_uid = st
            .users
            .iter()
            .find(|(_, u)| u.email.eq_ignore_ascii_case(email))
            .map(|(k, _)| k.clone());
        let Some(uid) = found_uid else {
            return firebase_error_json(400, "EMAIL_NOT_FOUND");
        };
        if st.users.get(&uid).is_some_and(|u| u.password != password) {
            return firebase_error_json(400, "INVALID_PASSWORD");
        }
        let id_tok = st.next_token("id");
        let ref_tok = st.next_token("ref");
        let u = st.users.get_mut(&uid).expect("user exists");
        u.id_tokens.push(id_tok.clone());
        u.refresh_tokens.push(ref_tok.clone());
        let email_out = u.email.clone();
        return ScriptedResponse::json(
            200,
            serde_json::json!({
                "localId": uid,
                "email": email_out,
                "idToken": id_tok,
                "refreshToken": ref_tok,
                "expiresIn": "3600"
            })
            .to_string(),
        );
    }

    if req.method == "POST" && path == "/v1/accounts:delete" {
        let Ok(val) = serde_json::from_slice::<serde_json::Value>(&req.body) else {
            return firebase_error_json(400, "INVALID_JSON");
        };
        let tok = val.get("idToken").and_then(|v| v.as_str()).unwrap_or("");
        let uid_opt = st
            .users
            .iter()
            .find(|(_, u)| u.id_tokens.iter().any(|t| t == tok))
            .map(|(k, _)| k.clone());
        let Some(uid) = uid_opt else {
            return firebase_error_json(400, "INVALID_ID_TOKEN");
        };
        st.users.remove(&uid);
        return ScriptedResponse::json(200, "{}");
    }

    if req.method == "POST" && path == "/v1/token" {
        if let Some(err_code) = st.force_refresh_error.clone() {
            return firebase_error_json(400, &err_code);
        }
        let mut ref_tok_in = String::new();
        for (k, v) in url::form_urlencoded::parse(&req.body) {
            if k == "refresh_token" {
                ref_tok_in = v.into_owned();
            }
        }
        let uid_opt = st
            .users
            .iter()
            .find(|(_, u)| u.refresh_tokens.iter().any(|t| t == &ref_tok_in))
            .map(|(k, _)| k.clone());
        let Some(uid) = uid_opt else {
            return firebase_error_json(400, "INVALID_REFRESH_TOKEN");
        };
        let id_tok = st.next_token("id");
        let new_ref = if st.rotate_refresh_on_refresh {
            st.next_token("ref")
        } else {
            ref_tok_in.clone()
        };
        let u = st.users.get_mut(&uid).expect("user exists");
        u.id_tokens.push(id_tok.clone());
        if new_ref != ref_tok_in {
            u.refresh_tokens.push(new_ref.clone());
        }
        return ScriptedResponse::json(
            200,
            serde_json::json!({
                "user_id": uid,
                "id_token": id_tok,
                "refresh_token": new_ref,
                "expires_in": "3600"
            })
            .to_string(),
        );
    }

    if let Some((_, doc_path)) = path.split_once("/databases/(default)/documents/") {
        let bearer = req
            .header("Authorization")
            .and_then(|v| v.strip_prefix("Bearer "))
            .unwrap_or("");
        if bearer.is_empty()
            || !st
                .users
                .values()
                .any(|u| u.id_tokens.iter().any(|t| t == bearer))
        {
            return firebase_error_json(401, "UNAUTHENTICATED");
        }

        let doc_key = doc_path.trim_start_matches('/').to_string();
        match req.method.as_str() {
            "GET" => {
                let Some(doc) = st.docs.get(&doc_key) else {
                    return firebase_error_json(404, "NOT_FOUND");
                };
                let mut fields_map = serde_json::Map::new();
                for (k, v) in &doc.fields {
                    fields_map.insert(k.clone(), serde_json::json!({ "stringValue": v }));
                }
                return ScriptedResponse::json(
                    200,
                    serde_json::json!({
                        "name": doc_key,
                        "fields": fields_map,
                        "updateTime": doc.update_time
                    })
                    .to_string(),
                );
            }
            "PATCH" => {
                if st.fail_patch_precondition_remaining > 0 {
                    st.fail_patch_precondition_remaining -= 1;
                    return firebase_error_json(400, "FAILED_PRECONDITION");
                }
                let exists_false =
                    parse_query_param(req.query.as_deref(), "currentDocument.exists").as_deref()
                        == Some("false");
                let expected_update =
                    parse_query_param(req.query.as_deref(), "currentDocument.updateTime");

                if exists_false && st.docs.contains_key(&doc_key) {
                    return firebase_error_json(409, "ALREADY_EXISTS");
                }
                if let Some(exp_ts) = expected_update {
                    match st.docs.get(&doc_key) {
                        None => return firebase_error_json(404, "NOT_FOUND"),
                        Some(cur) if cur.update_time != exp_ts => {
                            return firebase_error_json(400, "FAILED_PRECONDITION");
                        }
                        _ => {}
                    }
                }

                let Ok(val) = serde_json::from_slice::<serde_json::Value>(&req.body) else {
                    return firebase_error_json(400, "INVALID_JSON");
                };
                let mut fields = BTreeMap::new();
                if let Some(obj) = val.get("fields").and_then(|v| v.as_object()) {
                    for (k, v) in obj {
                        if let Some(s) = v.get("stringValue").and_then(|sv| sv.as_str()) {
                            fields.insert(k.clone(), s.to_string());
                        }
                    }
                }
                let update_time = st.next_update_time();
                st.docs.insert(
                    doc_key.clone(),
                    FirebaseMockDoc {
                        fields,
                        update_time: update_time.clone(),
                    },
                );
                return ScriptedResponse::json(
                    200,
                    serde_json::json!({
                        "name": doc_key,
                        "updateTime": update_time
                    })
                    .to_string(),
                );
            }
            "DELETE" => {
                if st.docs.remove(&doc_key).is_none() {
                    return firebase_error_json(404, "NOT_FOUND");
                }
                return ScriptedResponse::json(200, "{}");
            }
            _ => {}
        }
    }

    ScriptedResponse::status(404)
}

// ============================================================================
// E2E-M4b Process, Isolation, SelfTest & Media Fixture Harnesses
// ============================================================================

/// Resolves (and caches) the compiled `holm-app` binary path without blocking
/// `target/.cargo-lock`.
///
/// Resolution order:
/// 1. `HOLM_TEST_BIN` environment variable if set and pointing to an existing file.
/// 2. `<current_exe_profile_dir>/holm-app{EXE_SUFFIX}` (`target/debug` or `target/release`).
/// 3. `workspace_root()/target/{debug,release}/holm-app{EXE_SUFFIX}` (matching current profile first).
/// 4. Fallback: builds `holm-app` into an isolated `TempDir` `--target-dir`, copies the
///    compiled executable into `<profile_dir>/holm-app{EXE_SUFFIX}`, and drops the temp dir.
pub fn holm_app_binary() -> &'static Path {
    static APP_BIN: OnceLock<PathBuf> = OnceLock::new();
    APP_BIN
        .get_or_init(|| {
            let bin_name = format!("holm-app{}", std::env::consts::EXE_SUFFIX);
            if let Some(override_bin) = std::env::var_os("HOLM_TEST_BIN") {
                let p = PathBuf::from(override_bin);
                if p.is_file() {
                    return p;
                }
            }

            let cur_exe = std::env::current_exe().ok();
            let profile_dir = cur_exe
                .as_deref()
                .and_then(|p| p.parent())
                .and_then(|p| {
                    if p.file_name().is_some_and(|n| n == "deps") {
                        p.parent()
                    } else {
                        Some(p)
                    }
                })
                .map(Path::to_path_buf);

            let is_release = profile_dir
                .as_deref()
                .and_then(|p| p.file_name())
                .is_some_and(|n| n == "release");

            if let Some(ref pd) = profile_dir {
                let candidate = pd.join(&bin_name);
                if candidate.is_file() {
                    return candidate;
                }
            }

            let root = workspace_root();
            let ordered_profiles = if is_release {
                ["release", "debug"]
            } else {
                ["debug", "release"]
            };
            for prof in ordered_profiles {
                let candidate = root.join("target").join(prof).join(&bin_name);
                if candidate.is_file() {
                    return candidate;
                }
            }

            // Fallback: compile in an isolated TempDir so we never contend on `target/.cargo-lock`.
            let build_tmp = TempDir::new("holm-app-bin-build");
            let mut cmd = Command::new("cargo");
            cmd.current_dir(&root)
                .args(["build", "--offline", "--locked", "-p", "holm-app", "--bin", "holm-app", "--target-dir"])
                .arg(build_tmp.path());
            if is_release {
                cmd.arg("--release");
            }
            let out = cmd
                .output()
                .expect("failed to invoke fallback cargo build for holm-app");
            assert!(
                out.status.success(),
                "fallback cargo build -p holm-app failed:\nstdout: {}\nstderr: {}",
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            );
            let built = build_tmp
                .path()
                .join(if is_release { "release" } else { "debug" })
                .join(&bin_name);
            assert!(
                built.is_file(),
                "fallback build succeeded but {} missing",
                built.display()
            );

            let dest_dir = profile_dir.unwrap_or_else(|| root.join("target").join("debug"));
            fs::create_dir_all(&dest_dir).expect("create target profile dir");
            let dest = dest_dir.join(&bin_name);
            let staged = dest_dir.join(format!("{bin_name}.tmp.{}", std::process::id()));
            fs::copy(&built, &staged).expect("copy built holm-app binary");
            if fs::rename(&staged, &dest).is_err() && !dest.is_file() {
                panic!("failed to place {} at {}", built.display(), dest.display());
            }
            let _ = fs::remove_file(&staged);
            dest
        })
        .as_path()
}

/// Isolated `0700` environment roots (`HOLM_DATA`, `XDG_CONFIG_HOME`, `XDG_RUNTIME_DIR`, `TMPDIR`)
/// so spawned `holm-app` child processes never pollute `~/.config/Holm`, `/run/user/$UID/holm`,
/// or `/tmp`.
pub struct IsolatedHolmEnv {
    _root: TempDir,
    pub data_dir: PathBuf,
    pub config_dir: PathBuf,
    pub runtime_dir: PathBuf,
    pub tmp_dir: PathBuf,
}

impl IsolatedHolmEnv {
    pub fn new(label: &str) -> Self {
        let root = TempDir::new_private(label);
        let data_dir = root.join("data");
        let config_dir = root.join("config");
        let runtime_dir = root.join("runtime");
        let tmp_dir = root.join("tmp");
        for dir in [&data_dir, &config_dir, &runtime_dir, &tmp_dir] {
            SecurityGuards::ensure_private_directory(dir)
                .unwrap_or_else(|e| panic!("ensure private dir {}: {e}", dir.display()));
        }
        Self {
            _root: root,
            data_dir,
            config_dir,
            runtime_dir,
            tmp_dir,
        }
    }

    pub fn command(&self, bin: &Path) -> Command {
        let mut cmd = Command::new(bin);
        cmd.env("HOLM_DATA", &self.data_dir)
            .env("XDG_CONFIG_HOME", &self.config_dir)
            .env("XDG_RUNTIME_DIR", &self.runtime_dir)
            .env("TMPDIR", &self.tmp_dir)
            .env("TEMP", &self.tmp_dir)
            .env("TMP", &self.tmp_dir)
            .env("APPDATA", &self.config_dir)
            .env("LOCALAPPDATA", &self.data_dir)
            .env("HOLM_CPU", "1")
            .env("PYTHONDONTWRITEBYTECODE", "1")
            .env_remove("WAYLAND_DISPLAY")
            .env_remove("XDG_SESSION_TYPE")
            .env_remove("HOLM_SELFTEST")
            .env_remove("HOLM_SELFTEST_HUB")
            .env_remove("HOLM_GPU")
            .env("DBUS_SESSION_BUS_ADDRESS", "")
            .env("PULSE_SERVER", "");
        cmd
    }

    pub fn command_headless(&self, bin: &Path) -> Command {
        let mut cmd = self.command(bin);
        cmd.env_remove("DISPLAY");
        cmd
    }

    pub fn lock_path(&self) -> PathBuf {
        self.data_dir.join("holm-app.lock")
    }

    pub fn diag_log_path(&self) -> PathBuf {
        self.data_dir.join("diag.log")
    }

    pub fn error_log_path(&self) -> PathBuf {
        self.data_dir.join("error.log")
    }

    pub fn settings_path(&self) -> PathBuf {
        self.data_dir.join("settings.json")
    }

    pub fn write_settings_json(&self, json: &str) {
        let path = self.settings_path();
        fs::write(&path, json).unwrap_or_else(|e| panic!("write {}: {e}", path.display()));
        SecurityGuards::set_private_permissions(&path);
    }
}

/// RAII child process guard that kills and reaps any spawned child on `Drop`
/// (ensuring children terminate before `IsolatedHolmEnv` removes temp directories).
pub struct ChildProcessGuard {
    child: Option<Child>,
}

impl ChildProcessGuard {
    pub fn spawn(cmd: &mut Command) -> Self {
        Self::try_spawn(cmd).expect("spawn child process")
    }

    pub fn try_spawn(cmd: &mut Command) -> io::Result<Self> {
        cmd.spawn().map(|child| Self { child: Some(child) })
    }

    pub fn id(&self) -> u32 {
        self.child.as_ref().expect("child already reaped").id()
    }

    pub fn try_wait(&mut self) -> io::Result<Option<ExitStatus>> {
        match self.child.as_mut() {
            Some(c) => {
                let res = c.try_wait()?;
                if res.is_some() {
                    self.child = None;
                }
                Ok(res)
            }
            None => Ok(None),
        }
    }

    pub fn wait_with_timeout(&mut self, timeout: Duration) -> ExitStatus {
        let deadline = Instant::now() + timeout;
        loop {
            match self.child.as_mut().expect("child already reaped").try_wait() {
                Ok(Some(status)) => {
                    self.child = None;
                    return status;
                }
                Ok(None) => {
                    if Instant::now() >= deadline {
                        self.terminate();
                        panic!("child process timed out after {timeout:?}");
                    }
                    std::thread::sleep(Duration::from_millis(20));
                }
                Err(e) => {
                    self.terminate();
                    panic!("try_wait failed: {e}");
                }
            }
        }
    }

    pub fn terminate(&mut self) {
        if let Some(mut c) = self.child.take() {
            let _ = c.kill();
            let _ = c.wait();
        }
    }
}

impl Drop for ChildProcessGuard {
    fn drop(&mut self) {
        self.terminate();
    }
}

/// Decodes a PNG file into `(width, height, straight_rgba_bytes)` using `png`.
pub fn read_png_rgba(path: &Path) -> (u32, u32, Vec<u8>) {
    let file = fs::File::open(path).unwrap_or_else(|e| panic!("open {}: {e}", path.display()));
    let mut decoder = png::Decoder::new(BufReader::new(file));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::ALPHA);
    let mut reader = decoder
        .read_info()
        .unwrap_or_else(|e| panic!("read png info {}: {e}", path.display()));
    let buf_len = reader
        .output_buffer_size()
        .unwrap_or_else(|| panic!("png output_buffer_size missing for {}", path.display()));
    let mut buf = vec![0u8; buf_len];
    let info = reader
        .next_frame(&mut buf)
        .unwrap_or_else(|e| panic!("decode png frame {}: {e}", path.display()));
    buf.truncate(info.buffer_size());
    let rgba = match info.color_type {
        png::ColorType::Rgba => buf,
        png::ColorType::Rgb => {
            let mut out = Vec::with_capacity((info.width * info.height * 4) as usize);
            for px in buf.as_chunks::<3>().0 {
                out.extend_from_slice(&[px[0], px[1], px[2], 255]);
            }
            out
        }
        png::ColorType::GrayscaleAlpha => {
            let mut out = Vec::with_capacity((info.width * info.height * 4) as usize);
            for px in buf.as_chunks::<2>().0 {
                out.extend_from_slice(&[px[0], px[0], px[0], px[1]]);
            }
            out
        }
        png::ColorType::Grayscale => {
            let mut out = Vec::with_capacity((info.width * info.height * 4) as usize);
            for &g in &buf {
                out.extend_from_slice(&[g, g, g, 255]);
            }
            out
        }
        other => panic!("unexpected PNG color type after EXPAND|ALPHA: {other:?}"),
    };
    (info.width, info.height, rgba)
}

/// Encodes straight RGBA8888 pixels as a PNG file.
pub fn write_rgba_png(path: &Path, width: u32, height: u32, rgba: &[u8]) {
    assert_eq!(
        rgba.len(),
        (width as usize) * (height as usize) * 4,
        "RGBA buffer size mismatch for {width}x{height}"
    );
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .unwrap_or_else(|e| panic!("create parent dir {}: {e}", parent.display()));
    }
    let file = fs::File::create(path).unwrap_or_else(|e| panic!("create {}: {e}", path.display()));
    let mut encoder = png::Encoder::new(BufWriter::new(file), width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().expect("write PNG header");
    writer.write_image_data(rgba).expect("write PNG image data");
}

/// Returns a minimal valid 1x1 baseline JPEG (`SOF0` `0xFF 0xC0 0x00 0x0B 0x08`).
pub fn valid_1x1_jpeg() -> Vec<u8> {
    vec![
        0xff, 0xd8, 0xff, 0xe0, 0x00, 0x10, 0x4a, 0x46, 0x49, 0x46, 0x00, 0x01, 0x01, 0x00, 0x00,
        0x01, 0x00, 0x01, 0x00, 0x00, 0xff, 0xdb, 0x00, 0x43, 0x00, 0x10, 0x0b, 0x0c, 0x0e, 0x0c,
        0x0a, 0x10, 0x0e, 0x0d, 0x0e, 0x12, 0x11, 0x10, 0x13, 0x18, 0x28, 0x1a, 0x18, 0x16, 0x16,
        0x18, 0x31, 0x23, 0x25, 0x1d, 0x28, 0x3a, 0x33, 0x3d, 0x3c, 0x39, 0x33, 0x38, 0x37, 0x40,
        0x48, 0x5c, 0x4e, 0x40, 0x44, 0x57, 0x45, 0x37, 0x38, 0x50, 0x6d, 0x51, 0x57, 0x5f, 0x62,
        0x67, 0x68, 0x67, 0x3e, 0x4d, 0x71, 0x79, 0x70, 0x64, 0x78, 0x5c, 0x65, 0x67, 0x63, 0xff,
        0xc0, 0x00, 0x0b, 0x08, 0x00, 0x01, 0x00, 0x01, 0x01, 0x01, 0x11, 0x00, 0xff, 0xc4, 0x00,
        0x1f, 0x00, 0x00, 0x01, 0x05, 0x01, 0x01, 0x01, 0x01, 0x01, 0x01, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09, 0x0a, 0x0b,
        0xff, 0xc4, 0x00, 0xb5, 0x10, 0x00, 0x02, 0x01, 0x03, 0x03, 0x02, 0x04, 0x03, 0x05, 0x05,
        0x04, 0x04, 0x00, 0x00, 0x01, 0x7d, 0x01, 0x02, 0x03, 0x00, 0x04, 0x11, 0x05, 0x12, 0x21,
        0x31, 0x41, 0x06, 0x13, 0x51, 0x61, 0x07, 0x22, 0x71, 0x14, 0x32, 0x81, 0x91, 0xa1, 0x08,
        0x23, 0x42, 0xb1, 0xc1, 0x15, 0x52, 0xd1, 0xf0, 0x24, 0x33, 0x62, 0x72, 0x82, 0x09, 0x0a,
        0x16, 0x17, 0x18, 0x19, 0x1a, 0x25, 0x26, 0x27, 0x28, 0x29, 0x2a, 0x34, 0x35, 0x36, 0x37,
        0x38, 0x39, 0x3a, 0x43, 0x44, 0x45, 0x46, 0x47, 0x48, 0x49, 0x4a, 0x53, 0x54, 0x55, 0x56,
        0x57, 0x58, 0x59, 0x5a, 0x63, 0x64, 0x65, 0x66, 0x67, 0x68, 0x69, 0x6a, 0x73, 0x74, 0x75,
        0x76, 0x77, 0x78, 0x79, 0x7a, 0x83, 0x84, 0x85, 0x86, 0x87, 0x88, 0x89, 0x8a, 0x92, 0x93,
        0x94, 0x95, 0x96, 0x97, 0x98, 0x99, 0x9a, 0xa2, 0xa3, 0xa4, 0xa5, 0xa6, 0xa7, 0xa8, 0xa9,
        0xaa, 0xb2, 0xb3, 0xb4, 0xb5, 0xb6, 0xb7, 0xb8, 0xb9, 0xba, 0xc2, 0xc3, 0xc4, 0xc5, 0xc6,
        0xc7, 0xc8, 0xc9, 0xca, 0xd2, 0xd3, 0xd4, 0xd5, 0xd6, 0xd7, 0xd8, 0xd9, 0xda, 0xe1, 0xe2,
        0xe3, 0xe4, 0xe5, 0xe6, 0xe7, 0xe8, 0xe9, 0xea, 0xf1, 0xf2, 0xf3, 0xf4, 0xf5, 0xf6, 0xf7,
        0xf8, 0xf9, 0xfa, 0xff, 0xda, 0x00, 0x08, 0x01, 0x01, 0x00, 0x00, 0x3f, 0x00, 0xf3, 0xfa,
        0xff, 0xd9,
    ]
}

/// Patches the `SOF0` frame dimensions (`width`, `height`) of [`valid_1x1_jpeg`] to build
/// deterministic oversized JPEG header fixtures without external crates.
pub fn jpeg_with_sof0_dimensions(width: u16, height: u16) -> Vec<u8> {
    let mut bytes = valid_1x1_jpeg();
    let sof0 = bytes
        .windows(5)
        .position(|w| w == [0xff, 0xc0, 0x00, 0x0b, 0x08])
        .expect("SOF0 marker present in baseline JPEG");
    let h_be = height.to_be_bytes();
    let w_be = width.to_be_bytes();
    bytes[sof0 + 5] = h_be[0];
    bytes[sof0 + 6] = h_be[1];
    bytes[sof0 + 7] = w_be[0];
    bytes[sof0 + 8] = w_be[1];
    bytes
}

/// Builds a valid baseline grayscale JPEG of `width x height` where every 8x8 block
/// decodes cleanly via `decode_bounded_jpeg` (ideal for `StreamViewerWindow` E2E tests).
pub fn valid_solid_jpeg(width: u16, height: u16) -> Vec<u8> {
    assert!(width > 0 && height > 0);
    let mut out = valid_1x1_jpeg();
    // Truncate right after SOS header (before the 2-byte 1x1 scan payload + EOI)
    let sos_payload_start = out.len() - 4;
    out.truncate(sos_payload_start);

    let sof0 = out
        .windows(5)
        .position(|w| w == [0xff, 0xc0, 0x00, 0x0b, 0x08])
        .expect("SOF0 marker");
    let h_be = height.to_be_bytes();
    let w_be = width.to_be_bytes();
    out[sof0 + 5] = h_be[0];
    out[sof0 + 6] = h_be[1];
    out[sof0 + 7] = w_be[0];
    out[sof0 + 8] = w_be[1];

    let bx = (width as usize).div_ceil(8);
    let by = (height as usize).div_ceil(8);
    let blocks = bx * by;

    let mut acc: u32 = 0;
    let mut bits: u8 = 0;
    {
        let mut push_bits = |val: u32, len: u8, dst: &mut Vec<u8>| {
            acc = (acc << len) | val;
            bits += len;
            while bits >= 8 {
                bits -= 8;
                let byte = ((acc >> bits) & 0xff) as u8;
                dst.push(byte);
                if byte == 0xff {
                    dst.push(0x00);
                }
            }
        };

        // Block 0: DC diff=63 (len=5 `11110`, value=7 bits `0111111`) + AC EOB (len=4 `1010`)
        push_bits(0b1111_0011_1111_1010, 16, &mut out);
        // Remaining blocks: DC diff=0 (`00`, 2 bits) + AC EOB (`1010`, 4 bits)
        for _ in 1..blocks {
            push_bits(0b00_1010, 6, &mut out);
        }
    }
    if bits > 0 {
        let pad = 8 - bits;
        let pad_val = (1u32 << pad) - 1;
        let byte = (((acc << pad) | pad_val) & 0xff) as u8;
        out.push(byte);
        if byte == 0xff {
            out.push(0x00);
        }
    }
    out.extend_from_slice(&[0xff, 0xd9]);
    out
}

/// Ephemeral `Xvfb` X11 display for Linux live-window tests, cleanly stopped with `SIGTERM` on `Drop`.
#[cfg(target_os = "linux")]
pub struct XvfbDisplay {
    child: Option<Child>,
    display: String,
}

#[cfg(target_os = "linux")]
fn terminate_xvfb_child(mut c: Child) {
    let pid_str = c.id().to_string();
    let _ = Command::new("kill")
        .args(["-TERM", &pid_str])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    let deadline = Instant::now() + Duration::from_millis(1500);
    loop {
        match c.try_wait() {
            Ok(Some(_)) => return,
            Ok(None) if Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(25));
            }
            _ => break,
        }
    }
    let _ = c.kill();
    let _ = c.wait();
}

#[cfg(target_os = "linux")]
fn is_x_socket_ready(sock_path: &str) -> bool {
    use std::os::linux::net::SocketAddrExt as _;
    use std::os::unix::net::{SocketAddr as UnixSocketAddr, UnixStream};

    UnixStream::connect(sock_path).is_ok()
        || UnixSocketAddr::from_abstract_name(sock_path)
            .is_ok_and(|abs_addr| UnixStream::connect_addr(&abs_addr).is_ok())
}

#[cfg(target_os = "linux")]
impl XvfbDisplay {
    pub fn is_available() -> bool {
        Command::new("Xvfb")
            .arg("-help")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok()
    }

    pub fn start() -> Option<Self> {
        Self::start_with_geometry(1920, 1080)
    }

    pub fn start_with_geometry(width: u32, height: u32) -> Option<Self> {
        if let Ok(mut child) = Command::new("Xvfb")
            .args([
                "-displayfd",
                "1",
                "-screen",
                "0",
                &format!("{width}x{height}x24"),
                "-nolisten",
                "tcp",
            ])
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
        {
            if let Some(stdout) = child.stdout.take() {
                let (tx, rx) = std::sync::mpsc::channel();
                std::thread::spawn(move || {
                    use std::io::BufRead;
                    let mut reader = BufReader::new(stdout);
                    let mut line = String::new();
                    if reader.read_line(&mut line).is_ok() {
                        let _ = tx.send(line);
                    }
                });

                if let Ok(line) = rx.recv_timeout(Duration::from_secs(3))
                    && let Ok(num) = line.trim().parse::<u32>()
                    && matches!(child.try_wait(), Ok(None))
                {
                    return Some(Self {
                        child: Some(child),
                        display: format!(":{num}"),
                    });
                }
            }
            terminate_xvfb_child(child);
        }

        Self::start_fallback_display(width, height)
    }

    fn start_fallback_display(width: u32, height: u32) -> Option<Self> {
        let _guard = XVFB_PROBE_LOCK.lock().unwrap_or_else(|p| p.into_inner());
        let start = std::process::id() % 101;
        for offset in 0..101u32 {
            let d = 99 + ((start + offset) % 101);
            let lock_path = format!("/tmp/.X{d}-lock");
            let sock_path = format!("/tmp/.X11-unix/X{d}");
            if Path::new(&lock_path).exists()
                || Path::new(&sock_path).exists()
                || is_x_socket_ready(&sock_path)
            {
                continue;
            }
            let Ok(mut child) = Command::new("Xvfb")
                .args([
                    &format!(":{d}"),
                    "-screen",
                    "0",
                    &format!("{width}x{height}x24"),
                    "-nolisten",
                    "tcp",
                ])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
            else {
                return None;
            };

            let deadline = Instant::now() + Duration::from_secs(3);
            while Instant::now() < deadline {
                match child.try_wait() {
                    Ok(Some(_)) | Err(_) => break,
                    Ok(None) => {}
                }
                if is_x_socket_ready(&sock_path) && matches!(child.try_wait(), Ok(None)) {
                    return Some(Self {
                        child: Some(child),
                        display: format!(":{d}"),
                    });
                }
                std::thread::sleep(Duration::from_millis(25));
            }

            terminate_xvfb_child(child);
        }
        None
    }

    pub fn display(&self) -> &str {
        &self.display
    }
}

#[cfg(target_os = "linux")]
impl Drop for XvfbDisplay {
    fn drop(&mut self) {
        if let Some(c) = self.child.take() {
            terminate_xvfb_child(c);
        }
    }
}

/// Encodes straight RGBA8888 pixels as an in-memory PNG byte buffer.
pub fn encode_rgba_png_bytes(width: u32, height: u32, rgba: &[u8]) -> Vec<u8> {
    assert_eq!(
        rgba.len(),
        (width as usize) * (height as usize) * 4,
        "RGBA buffer size mismatch for {width}x{height}"
    );
    let mut out = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut out, width, height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().expect("write PNG header");
        writer.write_image_data(rgba).expect("write PNG image data");
    }
    out
}

/// Computes the fraction of pixels where any RGBA channel differs by `>= noticeable`
/// across two premultiplied RGBA8888 buffers of identical length.
pub fn pixel_diff_share_premul(a: &[u8], b: &[u8], noticeable: u8) -> f64 {
    assert_eq!(a.len(), b.len(), "RGBA buffer lengths must match");
    assert_eq!(a.len() % 4, 0, "RGBA buffer length must be multiple of 4");
    if a.is_empty() {
        return 0.0;
    }
    let mut diff_px = 0usize;
    let total_px = a.len() / 4;
    for (pa, pb) in a.as_chunks::<4>().0.iter().zip(b.as_chunks::<4>().0.iter()) {
        if pa[3] == 0 && pb[3] == 0 {
            continue;
        }
        let max_delta = pa[0]
            .abs_diff(pb[0])
            .max(pa[1].abs_diff(pb[1]))
            .max(pa[2].abs_diff(pb[2]))
            .max(pa[3].abs_diff(pb[3]));
        if max_delta >= noticeable {
            diff_px += 1;
        }
    }
    diff_px as f64 / total_px as f64
}

/// Builds a minimal valid 1x1 single-frame GIF89a image.
pub fn minimal_1x1_gif(r: u8, g: u8, b: u8) -> Vec<u8> {
    vec![
        b'G', b'I', b'F', b'8', b'9', b'a', 1, 0, 1, 0, 0x80, 0, 0, r, g, b, 0, 0, 0, 0x2C, 0, 0,
        0, 0, 1, 0, 1, 0, 0, 0x02, 0x02, 0x44, 0x01, 0x00, 0x3B,
    ]
}

/// Encodes LZW image data sub-blocks for GIF frames.
pub fn encode_lzw_indices(min_code_size: u8, indices: &[u8]) -> Vec<u8> {
    let mut encoder = weezl::encode::Encoder::new(weezl::BitOrder::Lsb, min_code_size);
    let compressed = encoder.encode(indices).expect("LZW encode");
    let mut blocks = Vec::new();
    blocks.push(min_code_size);
    for chunk in compressed.chunks(255) {
        blocks.push(chunk.len() as u8);
        blocks.extend_from_slice(chunk);
    }
    blocks.push(0);
    blocks
}

/// Builds a valid animated GIF89a image with `frame_count` frames and `delay_cs` (centiseconds).
pub fn build_multi_frame_gif(width: u16, height: u16, frame_count: usize, delay_cs: u16) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(b"GIF89a");
    out.extend_from_slice(&width.to_le_bytes());
    out.extend_from_slice(&height.to_le_bytes());
    out.push(0x80); // 2-color GCT
    out.push(0);
    out.push(0);
    // Palette: idx 0 = red, idx 1 = blue
    out.extend_from_slice(&[255, 0, 0, 0, 0, 255]);
    // NETSCAPE2.0 looping
    out.extend_from_slice(b"\x21\xFF\x0BNETSCAPE2.0\x03\x01\x00\x00\x00");

    let px_count = (width as usize) * (height as usize);
    for i in 0..frame_count {
        out.extend_from_slice(&[0x21, 0xF9, 0x04, 0x00]);
        out.extend_from_slice(&delay_cs.to_le_bytes());
        out.extend_from_slice(&[0x00, 0x00]);
        out.push(0x2C);
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&width.to_le_bytes());
        out.extend_from_slice(&height.to_le_bytes());
        out.push(0x00);
        let fill = if i % 2 == 0 { 0u8 } else { 1u8 };
        let indices = vec![fill; px_count];
        out.extend_from_slice(&encode_lzw_indices(2, &indices));
    }
    out.push(0x3B);
    out
}

/// Ephemeral `127.0.0.1:0` Magic-Wormhole transit relay server for `RelayLink` tests.
///
/// Reads `"please relay <64hex> for side <16hex>\n"` unbuffered, pairs two connections with
/// matching token and distinct side IDs, replies `"ok\n"` to both, and pipes bytes bidirectionally.
pub struct LoopbackRelayServer {
    port: u16,
    handshakes: Arc<Mutex<Vec<(String, String)>>>,
    shutdown: Arc<Notify>,
    task: Option<JoinHandle<()>>,
}

impl LoopbackRelayServer {
    pub async fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind LoopbackRelayServer");
        let port = listener.local_addr().unwrap().port();
        let handshakes: Arc<Mutex<Vec<(String, String)>>> = Arc::new(Mutex::new(Vec::new()));
        let waiting: Arc<Mutex<HashMap<String, (String, TcpStream)>>> =
            Arc::new(Mutex::new(HashMap::new()));
        let shutdown = Arc::new(Notify::new());

        let hs_cl = Arc::clone(&handshakes);
        let wait_cl = Arc::clone(&waiting);
        let sd_cl = Arc::clone(&shutdown);

        let task = tokio::spawn(async move {
            loop {
                tokio::select! {
                    _ = sd_cl.notified() => break,
                    res = listener.accept() => {
                        let Ok((mut stream, _)) = res else { break; };
                        let hs = Arc::clone(&hs_cl);
                        let wait = Arc::clone(&wait_cl);
                        tokio::spawn(async move {
                            let mut line = Vec::with_capacity(96);
                            let mut one = [0u8; 1];
                            loop {
                                match stream.read(&mut one).await {
                                    Ok(0) | Err(_) => return,
                                    Ok(_) => {
                                        if one[0] == b'\n' {
                                            break;
                                        }
                                        line.push(one[0]);
                                        if line.len() > 256 {
                                            let _ = stream.write_all(b"bad handshake\n").await;
                                            return;
                                        }
                                    }
                                }
                            }
                            let text = String::from_utf8_lossy(&line);
                            let parts: Vec<&str> = text.trim_end_matches('\r').split(' ').collect();
                            if parts.len() != 6
                                || parts[0] != "please"
                                || parts[1] != "relay"
                                || parts[3] != "for"
                                || parts[4] != "side"
                                || parts[2].len() != 64
                                || !parts[2].bytes().all(|b| b.is_ascii_hexdigit())
                                || parts[5].len() != 16
                                || !parts[5].bytes().all(|b| b.is_ascii_hexdigit())
                            {
                                let _ = stream.write_all(b"bad handshake\n").await;
                                return;
                            }
                            let token = parts[2].to_ascii_lowercase();
                            let side = parts[5].to_ascii_lowercase();
                            hs.lock().unwrap().push((token.clone(), side.clone()));

                            let peer = {
                                let mut map = wait.lock().unwrap();
                                if let Some((peer_side, peer_stream)) = map.remove(&token) {
                                    if peer_side == side {
                                        Some(Err((peer_stream, stream)))
                                    } else {
                                        Some(Ok((peer_stream, stream)))
                                    }
                                } else {
                                    map.insert(token, (side, stream));
                                    None
                                }
                            };

                            match peer {
                                Some(Ok((mut a, mut b))) => {
                                    if a.write_all(b"ok\n").await.is_err()
                                        || b.write_all(b"ok\n").await.is_err()
                                    {
                                        return;
                                    }
                                    let _ = a.flush().await;
                                    let _ = b.flush().await;
                                    let _ = tokio::io::copy_bidirectional(&mut a, &mut b).await;
                                }
                                Some(Err((mut a, mut b))) => {
                                    let _ = a.write_all(b"bad side\n").await;
                                    let _ = b.write_all(b"bad side\n").await;
                                }
                                None => {}
                            }
                        });
                    }
                }
            }
        });

        Self {
            port,
            handshakes,
            shutdown,
            task: Some(task),
        }
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    pub fn handshakes(&self) -> Vec<(String, String)> {
        self.handshakes.lock().unwrap().clone()
    }

    pub fn shutdown(&mut self) {
        self.shutdown.notify_waiters();
        if let Some(t) = self.task.take() {
            t.abort();
        }
    }
}

impl Drop for LoopbackRelayServer {
    fn drop(&mut self) {
        self.shutdown();
    }
}

// ============================================================================
// E2E-M5 Shared Mock Platform & Host Drivers
// ============================================================================

type MediaChangedListener = Arc<dyn Fn(bool) + Send + Sync>;

#[derive(Default)]
pub struct MockMediaPlatform {
    pub state: Arc<Mutex<Option<MediaState>>>,
    pub cover: Arc<Mutex<Option<Vec<u8>>>>,
    listeners: Arc<Mutex<Vec<MediaChangedListener>>>,
    pub play_pause_calls: Arc<AtomicUsize>,
    pub play_calls: Arc<AtomicUsize>,
    pub pause_calls: Arc<AtomicUsize>,
    pub next_calls: Arc<AtomicUsize>,
    pub previous_calls: Arc<AtomicUsize>,
}

impl MockMediaPlatform {
    pub fn emit_changed(&self, full: bool) {
        let cbs = self.listeners.lock().unwrap().clone();
        for cb in cbs {
            cb(full);
        }
    }
}

impl MediaPlatform for MockMediaPlatform {
    fn subscribe_changed(&self, cb: Arc<dyn Fn(bool) + Send + Sync>) -> Subscription {
        self.listeners.lock().unwrap().push(cb);
        Subscription::empty()
    }
    fn start_async(&self) -> BoxFuture<'_, ()> {
        Box::pin(std::future::ready(()))
    }
    fn read_async(&self) -> BoxFuture<'_, Option<MediaState>> {
        let s = self.state.lock().unwrap().clone();
        Box::pin(std::future::ready(s))
    }
    fn read_timeline(&self) -> Option<MediaTimeline> {
        self.state.lock().unwrap().as_ref().and_then(|s| s.timeline)
    }
    fn read_cover_async(&self) -> BoxFuture<'_, Option<Vec<u8>>> {
        let c = self.cover.lock().unwrap().clone();
        Box::pin(std::future::ready(c))
    }
    fn play_pause(&self) {
        self.play_pause_calls.fetch_add(1, Ordering::Relaxed);
        let mut g = self.state.lock().unwrap();
        if let Some(s) = g.as_mut() {
            s.is_playing = !s.is_playing;
        }
    }
    fn play(&self) {
        self.play_calls.fetch_add(1, Ordering::Relaxed);
        if let Some(s) = self.state.lock().unwrap().as_mut() {
            s.is_playing = true;
        }
    }
    fn pause(&self) {
        self.pause_calls.fetch_add(1, Ordering::Relaxed);
        if let Some(s) = self.state.lock().unwrap().as_mut() {
            s.is_playing = false;
        }
    }
    fn next(&self) {
        self.next_calls.fetch_add(1, Ordering::Relaxed);
    }
    fn previous(&self) {
        self.previous_calls.fetch_add(1, Ordering::Relaxed);
    }
    fn seek(&self, _position: jiff::SignedDuration) {}
    fn set_shuffle(&self, _on: bool) {}
    fn set_repeat(&self, _mode: i32) {}
}

pub struct MockAudioPlatform {
    pub volume: Arc<Mutex<f32>>,
    pub muted: Arc<Mutex<bool>>,
    pub meter: Arc<Mutex<f32>>,
    pub meter_working_flag: Arc<AtomicBool>,
}

impl Default for MockAudioPlatform {
    fn default() -> Self {
        Self {
            volume: Arc::new(Mutex::new(0.5)),
            muted: Arc::new(Mutex::new(false)),
            meter: Arc::new(Mutex::new(0.0)),
            meter_working_flag: Arc::new(AtomicBool::new(true)),
        }
    }
}

impl AudioPlatform for MockAudioPlatform {
    fn subscribe_volume_changed(&self, _cb: Arc<dyn Fn(f32, bool) + Send + Sync>) -> Subscription {
        Subscription::empty()
    }
    fn subscribe_default_device_changed(&self, _cb: Arc<dyn Fn() + Send + Sync>) -> Subscription {
        Subscription::empty()
    }
    fn start(&self) {}
    fn stop(&self) {}
    fn try_get_volume(&self) -> Option<(f32, bool)> {
        Some((*self.volume.lock().unwrap(), *self.muted.lock().unwrap()))
    }
    fn set_volume(&self, level: f32) {
        *self.volume.lock().unwrap() = level.clamp(0.0, 1.0);
    }
    fn set_mute(&self, mute: bool) {
        *self.muted.lock().unwrap() = mute;
    }
    fn toggle_mute(&self) {
        let mut m = self.muted.lock().unwrap();
        *m = !*m;
    }
    fn start_meter(&self) {}
    fn stop_meter(&self) {}
    fn meter_working(&self) -> bool {
        self.meter_working_flag.load(Ordering::Relaxed)
    }
    fn meter_bar(&self, _bar: usize, _bars: usize) -> f32 {
        *self.meter.lock().unwrap()
    }
    fn outputs(&self) -> (Vec<AudioOutput>, Option<String>) {
        (Vec::new(), None)
    }
    fn set_default_output(&self, _id: &str) -> bool {
        false
    }
}

#[derive(Default)]
pub struct MockAppVolumePlatform {
    pub entries: Arc<Mutex<Vec<AppVolumeEntry>>>,
    pub volume_calls: Arc<Mutex<Vec<(String, f32)>>>,
    pub mute_calls: Arc<Mutex<Vec<(String, bool)>>>,
}

impl AppVolumePlatform for MockAppVolumePlatform {
    fn supported(&self) -> bool {
        true
    }
    fn subscribe_changed(&self, _cb: Arc<dyn Fn() + Send + Sync>) -> Subscription {
        Subscription::empty()
    }
    fn start(&self) {}
    fn stop(&self) {}
    fn read(&self) -> Vec<AppVolumeEntry> {
        self.entries.lock().unwrap().clone()
    }
    fn set_volume(&self, key: &str, level: f32) {
        self.volume_calls.lock().unwrap().push((key.to_string(), level));
    }
    fn set_mute(&self, key: &str, mute: bool) {
        self.mute_calls.lock().unwrap().push((key.to_string(), mute));
    }
    fn icon_of(&self, _key: &str) -> Option<AppIcon> {
        None
    }
}

#[derive(Default)]
pub struct MockScreenPlatform {
    pub shot: Arc<Mutex<Option<ScreenImage>>>,
    pub ocr_text: Arc<Mutex<Option<String>>>,
    pub hide_calls: Arc<Mutex<Vec<bool>>>,
}

impl ScreenPlatform for MockScreenPlatform {
    fn capture_async(
        &self,
        _x: i32,
        _y: i32,
        _width: i32,
        _height: i32,
    ) -> BoxFuture<'_, Option<ScreenImage>> {
        let s = self.shot.lock().unwrap().clone();
        Box::pin(std::future::ready(s))
    }
    fn can_read_text(&self) -> bool {
        self.ocr_text.lock().unwrap().is_some()
    }
    fn read_text_async(&self, _path: &Path) -> BoxFuture<'_, Option<String>> {
        let t = self.ocr_text.lock().unwrap().clone();
        Box::pin(std::future::ready(t))
    }
    fn open_grabber(
        &self,
        _x: i32,
        _y: i32,
        _area_width: i32,
        _area_height: i32,
        _width: i32,
        _height: i32,
    ) -> Option<Box<dyn ScreenGrabber>> {
        None
    }
    fn hide_from_capture(&self, _window: NativeWindow, hide: bool) -> bool {
        self.hide_calls.lock().unwrap().push(hide);
        true
    }
}

#[derive(Default)]
pub struct MockForegroundPlatform {
    pub window: Arc<Mutex<ForegroundWindow>>,
}

impl ForegroundPlatform for MockForegroundPlatform {
    fn read(&self, _x: i32, _y: i32, _width: i32, _height: i32) -> ForegroundWindow {
        self.window.lock().unwrap().clone()
    }
}

#[derive(Default)]
pub struct MockSensorPlatform {
    pub activities: Arc<Mutex<Vec<SensorActivity>>>,
    pub mic_muted: Arc<Mutex<Option<bool>>>,
    /// Like the real backends, the notch reads the sensors when they say something changed.
    #[allow(clippy::type_complexity)]
    pub changed: Arc<Mutex<Vec<Arc<dyn Fn() + Send + Sync>>>>,
}

impl MockSensorPlatform {
    /// Sets what is in use and tells the subscribers, as a real sensor change does.
    pub fn set(&self, now: Vec<SensorActivity>) {
        *self.activities.lock().unwrap() = now;
        let subscribers = self.changed.lock().unwrap().clone();
        for cb in subscribers {
            cb();
        }
    }
}

impl SensorPlatform for MockSensorPlatform {
    fn subscribe_changed(&self, cb: Arc<dyn Fn() + Send + Sync>) -> Subscription {
        self.changed.lock().unwrap().push(cb);
        Subscription::empty()
    }
    fn start(&self) {}
    fn stop(&self) {}
    fn in_use(&self) -> Vec<SensorActivity> {
        self.activities.lock().unwrap().clone()
    }
    fn try_get_microphone_mute(&self) -> Option<bool> {
        *self.mic_muted.lock().unwrap()
    }
    fn set_microphone_mute(&self, mute: bool) {
        *self.mic_muted.lock().unwrap() = Some(mute);
    }
}

#[derive(Default)]
pub struct MockSoundPlatform {
    pub alarm_calls: Arc<AtomicUsize>,
    pub wav_calls: Arc<AtomicUsize>,
}

impl SoundPlatform for MockSoundPlatform {
    fn play_alarm(&self) {
        self.alarm_calls.fetch_add(1, Ordering::Relaxed);
    }
    fn play_wav(&self, _wav: &[u8]) {
        self.wav_calls.fetch_add(1, Ordering::Relaxed);
    }
}

#[derive(Default)]
pub struct MockClipboardPlatform {
    pub owner: Arc<Mutex<Option<String>>>,
}

impl ClipboardPlatform for MockClipboardPlatform {
    fn subscribe_changed(&self, _cb: Arc<dyn Fn() + Send + Sync>) -> Subscription {
        Subscription::empty()
    }
    fn start(&self) {}
    fn stop(&self) {}
    fn owner_process(&self) -> Option<String> {
        self.owner.lock().unwrap().clone()
    }
}

pub struct MockHostClipboard {
    text: Mutex<Option<String>>,
    privacy: Mutex<ClipPrivacy>,
    pub clear_calls: AtomicUsize,
}

impl Default for MockHostClipboard {
    fn default() -> Self {
        Self {
            text: Mutex::new(None),
            privacy: Mutex::new(ClipPrivacy::Keep),
            clear_calls: AtomicUsize::new(0),
        }
    }
}

impl MockHostClipboard {
    pub fn set(&self, text: Option<String>, privacy: ClipPrivacy) {
        *self.text.lock().unwrap() = text;
        *self.privacy.lock().unwrap() = privacy;
    }
}

impl HostClipboard for MockHostClipboard {
    fn read_text(&self) -> Option<String> {
        self.text.lock().unwrap().clone()
    }
    fn set_text(&self, text: &str) -> bool {
        *self.text.lock().unwrap() = Some(text.to_string());
        *self.privacy.lock().unwrap() = ClipPrivacy::Keep;
        true
    }
    fn clear(&self) -> bool {
        self.clear_calls.fetch_add(1, Ordering::Relaxed);
        *self.text.lock().unwrap() = None;
        true
    }
    fn read_privacy(&self) -> ClipPrivacy {
        *self.privacy.lock().unwrap()
    }
    fn read_image_bgra(&self) -> Option<ScreenImage> {
        None
    }
    fn set_image_bgra(&self, _img: &ScreenImage) -> bool {
        false
    }
}

struct MockHostSession {
    inner: HeadlessSession,
    clip: Arc<MockHostClipboard>,
}

impl HostSession for MockHostSession {
    fn waker(&self) -> HostWaker {
        self.inner.waker()
    }
    fn monitors(&self) -> Vec<ScreenMonitorInfo> {
        self.inner.monitors()
    }
    fn create_window(&mut self, spec: HostWindowSpec) -> Result<NativeWindow, HostError> {
        self.inner.create_window(spec)
    }
    fn window(&self, role: SurfaceRole) -> Option<&dyn HostWindow> {
        self.inner.window(role)
    }
    fn window_mut(&mut self, role: SurfaceRole) -> Option<&mut dyn HostWindow> {
        self.inner.window_mut(role)
    }
    fn close_window(&mut self, role: SurfaceRole) {
        self.inner.close_window(role);
    }
    fn clipboard(&self) -> &dyn HostClipboard {
        &*self.clip
    }
    fn show_context_menu(
        &mut self,
        role: SurfaceRole,
        x: f64,
        y: f64,
        items: &[MenuItemSpec],
    ) -> bool {
        self.inner.show_context_menu(role, x, y, items)
    }
    fn open_files(&mut self, _: Option<SurfaceRole>, _: &FilePickerOptions) -> Vec<PathBuf> {
        Vec::new()
    }
    fn quit(&mut self) {
        self.inner.quit();
    }
}

pub struct CustomClipboardDriver {
    inner: HeadlessHostDriver,
    session: MockHostSession,
}

impl CustomClipboardDriver {
    pub fn new() -> (Self, Arc<MockHostClipboard>) {
        let inner = HeadlessHostDriver::new();
        let clip = Arc::new(MockHostClipboard::default());
        let session = MockHostSession {
            inner: HeadlessSession::new(inner.waker()),
            clip: Arc::clone(&clip),
        };
        (Self { inner, session }, clip)
    }
}

impl HostEventLoopDriver for CustomClipboardDriver {
    fn backend_kind(&self) -> HostBackendKind {
        HostBackendKind::Headless
    }
    fn session(&self) -> &dyn HostSession {
        &self.session
    }
    fn session_mut(&mut self) -> &mut dyn HostSession {
        &mut self.session
    }
    fn waker(&self) -> HostWaker {
        self.inner.waker()
    }
    fn wait_and_drain(&mut self, timeout: Option<Duration>, out: &mut Vec<HostEvent>) {
        self.inner.wait_and_drain(timeout, out);
    }
    fn should_quit(&self) -> bool {
        self.inner.should_quit()
    }
}

#[cfg(test)]
mod tests {
    use super::{LoopbackInboxServer, ZipFixtureBuilder};
    use std::io::{Cursor, Read};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpStream;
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

    #[tokio::test]
    async fn loopback_inbox_server_enforces_ws_token_and_rejects_unmasked_frames() {
        let srv = LoopbackInboxServer::start().await;
        srv.set_required_ws_read_token(Some("secret-tok".to_string()));

        // 1. Missing or wrong X-Holm-Read-Token gets 401
        let mut s_bad = TcpStream::connect(("127.0.0.1", srv.port())).await.unwrap();
        s_bad
            .write_all(
                b"GET /t1/ws HTTP/1.1\r\nHost: 127.0.0.1\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\n\r\n",
            )
            .await
            .unwrap();
        let mut bad_resp = Vec::new();
        s_bad.read_to_end(&mut bad_resp).await.unwrap();
        assert!(String::from_utf8_lossy(&bad_resp).starts_with("HTTP/1.1 401"));

        // 2. Valid token upgrades, then unmasked client frame triggers 1002 Close + EOF
        let mut s_ok = TcpStream::connect(("127.0.0.1", srv.port())).await.unwrap();
        s_ok.write_all(
            b"GET /t1/ws HTTP/1.1\r\nHost: 127.0.0.1\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\nX-Holm-Read-Token: secret-tok\r\n\r\n",
        )
        .await
        .unwrap();
        let mut head_buf = Vec::new();
        let mut tmp = [0u8; 512];
        loop {
            let n = s_ok.read(&mut tmp).await.unwrap();
            assert!(n > 0);
            head_buf.extend_from_slice(&tmp[..n]);
            if head_buf.windows(4).any(|w| w == b"\r\n\r\n") {
                break;
            }
        }
        assert!(String::from_utf8_lossy(&head_buf).starts_with("HTTP/1.1 101"));

        // Send an unmasked client text frame (FIN|0x1, len=2, no mask bit)
        s_ok.write_all(&[0x81, 0x02, b'h', b'i']).await.unwrap();
        s_ok.flush().await.unwrap();

        let mut rest = Vec::new();
        tokio::time::timeout(std::time::Duration::from_secs(2), s_ok.read_to_end(&mut rest))
            .await
            .expect("server must close unmasked WS connection promptly")
            .unwrap();
        // Server must close connection (never stay open); close frame 0x88 + 1002 expected
        assert!(
            rest.windows(4).any(|w| w == [0x88, 0x02, 0x03, 0xEA]),
            "expected WS 1002 close frame in {rest:?}"
        );
    }

    #[test]
    fn png_roundtrip_and_jpeg_fixture_decode_work() {
        let td = super::TempDir::new("lib-png-jpeg");
        let p = td.join("rgba.png");
        let px = vec![10u8, 20, 30, 255, 40, 50, 60, 0];
        super::write_rgba_png(&p, 2, 1, &px);
        let (w, h, out) = super::read_png_rgba(&p);
        assert_eq!((w, h), (2, 1));
        assert_eq!(out, px);

        let decoded = holm_app::windows::overlays::decode_bounded_jpeg(&super::valid_1x1_jpeg())
            .expect("valid_1x1_jpeg must decode");
        assert_eq!((decoded.width, decoded.height), (1, 1));

        let decoded_640 =
            holm_app::windows::overlays::decode_bounded_jpeg(&super::valid_solid_jpeg(640, 360))
                .expect("valid_solid_jpeg(640, 360) must decode");
        assert_eq!((decoded_640.width, decoded_640.height), (640, 360));

        let err = holm_app::windows::overlays::decode_bounded_jpeg(
            &super::jpeg_with_sof0_dimensions(8193, 1),
        )
        .unwrap_err();
        assert!(err.contains("exceed max side"), "unexpected err: {err}");
    }
}

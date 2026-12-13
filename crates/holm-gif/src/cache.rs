use std::collections::{HashMap, VecDeque};
use std::fs::{self, OpenOptions};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use holm_core::diag::Diag;
use holm_core::security::{SafeDnsResolver, SecurityGuards};
use holm_core::settings::AppSettings;
use reqwest::redirect;
use sha2::{Digest, Sha256};
use tokio::sync::{Semaphore, watch};
use url::Url;

use crate::decoder::{DecodeOptions, GifAnimation, GifDecoder, PixelFormat};
use crate::inspector::GifInspector;
use crate::url::ChatGif;

type InFlightRx = watch::Receiver<Option<Option<Arc<GifAnimation>>>>;
type InFlightTx = watch::Sender<Option<Option<Arc<GifAnimation>>>>;

enum CacheEntry {
    InFlight {
        flight_id: u64,
        rx: InFlightRx,
    },
    Ready(Option<Arc<GifAnimation>>),
}

struct InFlightGuard<'a> {
    mem: &'a Mutex<MemCache>,
    key: String,
    flight_id: u64,
    tx: Option<InFlightTx>,
}

impl InFlightGuard<'_> {
    fn disarm(mut self) -> InFlightTx {
        self.tx.take().expect("InFlightGuard disarmed twice")
    }
}

impl Drop for InFlightGuard<'_> {
    fn drop(&mut self) {
        if self.tx.is_none() {
            return;
        }
        {
            let mut mem = self.mem.lock().unwrap_or_else(|p| p.into_inner());
            if let Some(CacheEntry::InFlight { flight_id, .. }) = mem.entries.get(&self.key)
                && *flight_id == self.flight_id
            {
                mem.entries.remove(&self.key);
                mem.order.retain(|k| k != &self.key);
            }
        }
        // Drop sender after clearing mem so woken followers observe a clean entry on retry.
        drop(self.tx.take());
    }
}

struct MemCache {
    next_gen: u64,
    entries: HashMap<String, CacheEntry>,
    order: VecDeque<String>,
}

impl MemCache {
    fn new() -> Self {
        Self {
            next_gen: 1,
            entries: HashMap::new(),
            order: VecDeque::new(),
        }
    }

    fn move_to_front(&mut self, key: &str) {
        if let Some(pos) = self.order.iter().position(|k| k == key) {
            self.order.remove(pos);
        }
        self.order.push_front(key.to_string());
    }

    fn kept_bytes(&self) -> usize {
        self.entries
            .values()
            .filter_map(|entry| match entry {
                CacheEntry::Ready(Some(anim)) => Some(anim.bytes),
                _ => None,
            })
            .sum()
    }

    fn trim(&mut self) {
        while self.order.len() > 1
            && (self.order.len() > GifCache::KEEP_DECODED
                || self.kept_bytes() > GifCache::KEEP_BYTES)
        {
            if let Some(evicted) = self.order.pop_back() {
                self.entries.remove(&evicted);
            }
        }
    }
}

/// Hardened GIF download, disk, and decoded-frame LRU cache.
///
/// Enforces HTTPS-only fetches via [`SafeDnsResolver`], manual redirect capping
/// (`<= 3` hops, each validated via [`ChatGif::clean`]), streaming `10 MiB`
/// download limits, `150`-file disk retention, `24`-animation / `96 MiB` memory
/// LRU eviction, and concurrent decode throttling (`Semaphore(2)`).
pub struct GifCache {
    folder: PathBuf,
    http: reqwest::Client,
    decode_sem: Arc<Semaphore>,
    mem: Mutex<MemCache>,
    offline: AtomicBool,
    allow_unsafe_test_urls: bool,
}

impl Default for GifCache {
    fn default() -> Self {
        Self::new()
    }
}

impl GifCache {
    pub const MAX_DOWNLOAD: usize = 10 * 1024 * 1024;
    pub const KEEP_FILES: usize = 150;
    pub const KEEP_DECODED: usize = 24;
    pub const KEEP_BYTES: usize = 96 * 1024 * 1024;
    pub const MAX_REDIRECTS: usize = 3;
    pub const DECODE_CONCURRENCY: usize = 2;
    pub const HTTP_TIMEOUT: Duration = Duration::from_secs(25);
    pub const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);

    pub fn new() -> Self {
        Self::with_folder(Diag::folder().join("gifs"))
    }

    pub fn with_folder(folder: PathBuf) -> Self {
        holm_core::ensure_rustls_provider();
        let http = reqwest::Client::builder()
            .dns_resolver(Arc::new(SafeDnsResolver::new(false)))
            .redirect(redirect::Policy::none())
            .https_only(true)
            .connect_timeout(Self::CONNECT_TIMEOUT)
            .timeout(Self::HTTP_TIMEOUT)
            .user_agent("Holm-Chat/1")
            .build()
            .expect("GifCache reqwest client");

        Self {
            folder,
            http,
            decode_sem: Arc::new(Semaphore::new(Self::DECODE_CONCURRENCY)),
            mem: Mutex::new(MemCache::new()),
            offline: AtomicBool::new(false),
            allow_unsafe_test_urls: false,
        }
    }

    #[cfg(test)]
    pub(crate) fn with_test_client(
        folder: PathBuf,
        http: reqwest::Client,
        allow_unsafe_test_urls: bool,
    ) -> Self {
        Self {
            folder,
            http,
            decode_sem: Arc::new(Semaphore::new(Self::DECODE_CONCURRENCY)),
            mem: Mutex::new(MemCache::new()),
            offline: AtomicBool::new(false),
            allow_unsafe_test_urls,
        }
    }

    pub fn folder(&self) -> &Path {
        &self.folder
    }

    pub fn set_offline(&self, offline: bool) {
        self.offline.store(offline, Ordering::Relaxed);
    }

    pub fn is_offline(&self) -> bool {
        self.offline.load(Ordering::Relaxed)
    }

    /// Disk cache path `<folder>/<UPPER_SHA256[..32]>.gif`, matching `GifCache.FileFor` in C#.
    pub fn file_for(&self, clean_url: &str) -> PathBuf {
        let digest = Sha256::digest(clean_url.as_bytes());
        let mut hex = String::with_capacity(36);
        for byte in &digest[..16] {
            use std::fmt::Write as _;
            let _ = write!(&mut hex, "{byte:02X}");
        }
        hex.push_str(".gif");
        self.folder.join(hex)
    }

    /// Releases all completed decoded animations (and any stale closed `InFlight`
    /// entries) from memory (e.g. when Hub closes).
    pub fn release_decoded(&self) {
        let mut mem = self.mem.lock().unwrap_or_else(|p| p.into_inner());
        let mem = &mut *mem;
        let to_remove: Vec<String> = mem
            .entries
            .iter()
            .filter(|(_, v)| match v {
                CacheEntry::Ready(_) => true,
                CacheEntry::InFlight { rx, .. } => rx.has_changed().is_err(),
            })
            .map(|(k, _)| k.clone())
            .collect();
        for key in &to_remove {
            mem.entries.remove(key);
        }
        mem.order.retain(|k| mem.entries.contains_key(k));
    }

    /// Loads and decodes a GIF into `PixelFormat::Rgba8Premul`, deduplicating
    /// concurrent requests for the same `(max_side, max_frames, url)` key.
    pub async fn load(
        &self,
        url: &str,
        max_side: u32,
        max_frames: usize,
    ) -> Option<Arc<GifAnimation>> {
        self.load_with_format(url, max_side, max_frames, PixelFormat::Rgba8Premul)
            .await
    }

    /// Loads and decodes a GIF using an explicit [`PixelFormat`].
    pub async fn load_with_format(
        &self,
        url: &str,
        max_side: u32,
        max_frames: usize,
        format: PixelFormat,
    ) -> Option<Arc<GifAnimation>> {
        let fmt_tag = match format {
            PixelFormat::Rgba8Premul => "rgba",
            PixelFormat::Bgra8Premul => "bgra",
        };
        let key = format!("{max_side} {max_frames} {fmt_tag} {url}");

        loop {
            let (gen_id, tx, existing_rx) = {
                let mut mem = self.mem.lock().unwrap_or_else(|p| p.into_inner());
                let stale_in_flight = matches!(
                    mem.entries.get(&key),
                    Some(CacheEntry::InFlight { rx, .. }) if rx.has_changed().is_err()
                );
                if stale_in_flight {
                    mem.entries.remove(&key);
                    mem.order.retain(|k| k != &key);
                }

                match mem.entries.get(&key) {
                    Some(CacheEntry::Ready(Some(anim))) => {
                        let cloned = Arc::clone(anim);
                        mem.move_to_front(&key);
                        return Some(cloned);
                    }
                    Some(CacheEntry::InFlight { flight_id, rx }) => {
                        let fid = *flight_id;
                        let rx = rx.clone();
                        mem.move_to_front(&key);
                        (fid, None, Some(rx))
                    }
                    Some(CacheEntry::Ready(None)) | None => {
                        let flight_id = mem.next_gen;
                        mem.next_gen = mem.next_gen.wrapping_add(1);
                        let (tx, rx) = watch::channel(None);
                        mem.entries
                            .insert(key.clone(), CacheEntry::InFlight { flight_id, rx });
                        mem.move_to_front(&key);
                        mem.trim();
                        (flight_id, Some(tx), None)
                    }
                }
            };

            if let Some(mut rx) = existing_rx {
                loop {
                    if let Some(result) = rx.borrow_and_update().clone() {
                        return result;
                    }
                    if rx.changed().await.is_err() {
                        if let Some(result) = rx.borrow_and_update().clone() {
                            return result;
                        }
                        break;
                    }
                }
                let mut mem = self.mem.lock().unwrap_or_else(|p| p.into_inner());
                if let Some(CacheEntry::InFlight { flight_id, .. }) = mem.entries.get(&key)
                    && *flight_id == gen_id
                {
                    mem.entries.remove(&key);
                    mem.order.retain(|k| k != &key);
                }
                continue;
            }

            let tx = tx.expect("leader branch always holds sender");
            let guard = InFlightGuard {
                mem: &self.mem,
                key: key.clone(),
                flight_id: gen_id,
                tx: Some(tx),
            };

            let result = self
                .fetch_and_decode(url, max_side, max_frames, format)
                .await;

            let tx = {
                let mut mem = self.mem.lock().unwrap_or_else(|p| p.into_inner());
                if let Some(CacheEntry::InFlight { flight_id, .. }) = mem.entries.get(&key)
                    && *flight_id == gen_id
                {
                    mem.entries
                        .insert(key.clone(), CacheEntry::Ready(result.clone()));
                    mem.trim();
                }
                guard.disarm()
            };

            let _ = tx.send(Some(result.clone()));
            return result;
        }
    }

    async fn fetch_and_decode(
        &self,
        url: &str,
        max_side: u32,
        max_frames: usize,
        format: PixelFormat,
    ) -> Option<Arc<GifAnimation>> {
        let data = self.bytes_async(url).await?;
        let permit = self.decode_sem.acquire().await.ok()?;
        let decoded = tokio::task::spawn_blocking(move || {
            GifDecoder::decode_with_options(
                &data,
                DecodeOptions {
                    max_side,
                    max_frames,
                    format,
                    cancel: None,
                },
            )
        })
        .await
        .ok()
        .flatten();
        drop(permit);

        match decoded {
            Some(anim) => Some(Arc::new(anim)),
            None => {
                self.forget(url);
                None
            }
        }
    }

    fn clean_or_test_url(&self, raw: &str) -> Option<String> {
        if self.allow_unsafe_test_urls {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                None
            } else {
                Some(trimmed.to_string())
            }
        } else {
            ChatGif::clean(Some(raw))
        }
    }

    fn forget(&self, url: &str) {
        if AppSettings::is_read_only() || self.is_offline() {
            return;
        }
        let Some(clean) = self.clean_or_test_url(url) else {
            return;
        };
        let path = self.file_for(&clean);
        let _ = fs::remove_file(path);
    }

    async fn bytes_async(&self, url: &str) -> Option<Vec<u8>> {
        if self.is_offline() {
            return None;
        }
        let clean = self.clean_or_test_url(url)?;
        let file = self.file_for(&clean);

        if let Ok(meta) = tokio::fs::metadata(&file).await
            && !SecurityGuards::is_link(&file)
        {
            if meta.len() <= Self::MAX_DOWNLOAD as u64
                && let Ok(cached) = tokio::fs::read(&file).await
                && GifInspector::is_gif(&cached)
            {
                if !AppSettings::is_read_only()
                    && let Ok(f) = OpenOptions::new().write(true).open(&file)
                {
                    let _ = f.set_modified(SystemTime::now());
                }
                return Some(cached);
            }
            self.forget(&clean);
        }

        let mut current = clean;
        let mut final_resp = None;
        for hop in 0..=Self::MAX_REDIRECTS {
            let hop_url = self.clean_or_test_url(&current)?;
            let resp = self.http.get(&hop_url).send().await.ok()?;
            let status = resp.status().as_u16();
            if matches!(status, 301 | 302 | 303 | 307 | 308)
                && let Some(loc) = resp.headers().get(reqwest::header::LOCATION)
            {
                let loc_str = loc.to_str().ok()?;
                let base = Url::parse(&hop_url).ok()?;
                let next_uri = base.join(loc_str).ok()?;
                drop(resp);
                if hop == Self::MAX_REDIRECTS {
                    return None;
                }
                current = self.clean_or_test_url(next_uri.as_str())?;
                continue;
            }
            final_resp = Some(resp);
            break;
        }

        let mut resp = final_resp?;
        if !resp.status().is_success() {
            return None;
        }
        if !self.allow_unsafe_test_urls {
            if resp.url().scheme() != "https" {
                return None;
            }
            ChatGif::clean(Some(resp.url().as_str()))?;
        }
        if resp
            .content_length()
            .is_some_and(|len| len > Self::MAX_DOWNLOAD as u64)
        {
            return None;
        }

        let mut data = Vec::new();
        while let Some(chunk) = resp.chunk().await.ok()? {
            if data.len().saturating_add(chunk.len()) > Self::MAX_DOWNLOAD {
                return None;
            }
            data.extend_from_slice(&chunk);
        }

        if !GifInspector::is_gif(&data) {
            return None;
        }

        self.save(&file, &data);
        Some(data)
    }

    fn save(&self, file: &Path, data: &[u8]) {
        if AppSettings::is_read_only() {
            return;
        }
        if let Err(err) = SecurityGuards::ensure_private_directory(&self.folder) {
            Diag::log(&format!("GIF cache dir error: {err}"));
            return;
        }
        if let Err(err) = SecurityGuards::write_private_file(file, data) {
            Diag::log(&format!("GIF not cached: {err}"));
            return;
        }

        let Ok(entries) = fs::read_dir(&self.folder) else {
            return;
        };
        let mut files: Vec<(PathBuf, SystemTime)> = entries
            .filter_map(|e| e.ok())
            .filter_map(|e| {
                let path = e.path();
                let is_gif_ext = path
                    .extension()
                    .and_then(|ext| ext.to_str())
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("gif"));
                if !is_gif_ext {
                    return None;
                }
                let modified = e
                    .metadata()
                    .and_then(|m| m.modified())
                    .unwrap_or(SystemTime::UNIX_EPOCH);
                Some((path, modified))
            })
            .collect();

        if files.len() > Self::KEEP_FILES {
            files.sort_by_key(|a| std::cmp::Reverse(a.1));
            for (old_path, _) in files.into_iter().skip(Self::KEEP_FILES) {
                let _ = fs::remove_file(old_path);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::{Duration, SystemTime};

    use holm_core::settings::AppSettings;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;
    use tokio::sync::{Notify, watch};

    use super::{CacheEntry, GifCache};

    fn valid_1x1_gif() -> Vec<u8> {
        vec![
            b'G', b'I', b'F', b'8', b'9', b'a', 1, 0, 1, 0, 0x80, 0, 0, 0, 0, 0, 255, 255, 255,
            0x2C, 0, 0, 0, 0, 1, 0, 1, 0, 0, 0x02, 0x02, 0x44, 0x01, 0x00, 0x3B,
        ]
    }

    struct TempDirGuard(PathBuf);

    impl TempDirGuard {
        fn new(label: &str) -> Self {
            let dir = std::env::temp_dir().join(format!(
                "holm-gif-cache-test-{label}-{}-{}",
                std::process::id(),
                SystemTime::now()
                    .duration_since(SystemTime::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }
    }

    impl Drop for TempDirGuard {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn temp_cache_dir(label: &str) -> TempDirGuard {
        TempDirGuard::new(label)
    }

    fn test_http_client() -> reqwest::Client {
        holm_core::ensure_rustls_provider();
        reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(5))
            .build()
            .unwrap()
    }

    async fn spawn_server<F, Fut>(handler: F) -> (String, Arc<AtomicUsize>)
    where
        F: Fn(String, usize) -> Fut + Send + Sync + 'static,
        Fut: std::future::Future<Output = Vec<u8>> + Send,
    {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let hits = Arc::new(AtomicUsize::new(0));
        let hits_bg = Arc::clone(&hits);
        let handler = Arc::new(handler);

        tokio::spawn(async move {
            loop {
                let Ok((mut socket, _)) = listener.accept().await else {
                    break;
                };
                let hit_num = hits_bg.fetch_add(1, Ordering::SeqCst) + 1;
                let h = Arc::clone(&handler);
                tokio::spawn(async move {
                    let mut buf = [0u8; 4096];
                    let n = socket.read(&mut buf).await.unwrap_or(0);
                    let req = String::from_utf8_lossy(&buf[..n]).to_string();
                    let path = req
                        .lines()
                        .next()
                        .and_then(|l| l.split_whitespace().nth(1))
                        .unwrap_or("/")
                        .to_string();
                    let resp = h(path, hit_num).await;
                    let _ = socket.write_all(&resp).await;
                    let _ = socket.shutdown().await;
                });
            }
        });

        (format!("http://127.0.0.1:{}", addr.port()), hits)
    }

    fn http_ok(body: &[u8]) -> Vec<u8> {
        let mut resp = format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        )
        .into_bytes();
        resp.extend_from_slice(body);
        resp
    }

    #[tokio::test]
    async fn single_flight_dedup_disk_hit_and_release_decoded() {
        let dir = temp_cache_dir("dedup");
        let gif = valid_1x1_gif();
        let gif_resp = gif.clone();
        let (base, hits) = spawn_server(move |_path, _hit| {
            let body = gif_resp.clone();
            async move {
                tokio::time::sleep(Duration::from_millis(60)).await;
                http_ok(&body)
            }
        })
        .await;

        let cache = Arc::new(GifCache::with_test_client(
            dir.0.clone(),
            test_http_client(),
            true,
        ));
        let url = format!("{base}/anim.gif");

        let (r1, r2, r3) = tokio::join!(
            cache.load(&url, 320, 120),
            cache.load(&url, 320, 120),
            cache.load(&url, 320, 120),
        );
        let a1 = r1.unwrap();
        let a2 = r2.unwrap();
        let a3 = r3.unwrap();
        assert_eq!(hits.load(Ordering::SeqCst), 1);
        assert!(Arc::ptr_eq(&a1, &a2));
        assert!(Arc::ptr_eq(&a2, &a3));

        // Verify disk cache filename is uppercase 32-char SHA-256 hex + .gif
        let disk_file = cache.file_for(&url);
        let name = disk_file.file_name().unwrap().to_str().unwrap();
        assert_eq!(name.len(), 36);
        assert!(name[..32].chars().all(|c| matches!(c, '0'..='9' | 'A'..='F')));
        assert!(name.ends_with(".gif"));
        assert!(disk_file.exists());

        // release_decoded drops memory cache, then disk cache serves without hitting network
        cache.release_decoded();
        let a4 = cache.load(&url, 320, 120).await.unwrap();
        assert_eq!(hits.load(Ordering::SeqCst), 1);
        assert!(!Arc::ptr_eq(&a1, &a4));

        // Offline mode blocks loads not already in memory cache
        cache.release_decoded();
        cache.set_offline(true);
        assert!(cache.load(&url, 320, 120).await.is_none());
    }

    #[tokio::test]
    async fn enforces_download_cap_redirect_cap_and_non_gif_rejection() {
        let dir = temp_cache_dir("limits");
        let gif = valid_1x1_gif();
        let (base, _hits) = spawn_server(move |path, _| {
            let gif = gif.clone();
            async move {
                match path.as_str() {
                    // 4 redirects (> MAX_REDIRECTS=3)
                    "/r0" => b"HTTP/1.1 302 Found\r\nLocation: /r1\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_vec(),
                    "/r1" => b"HTTP/1.1 302 Found\r\nLocation: /r2\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_vec(),
                    "/r2" => b"HTTP/1.1 302 Found\r\nLocation: /r3\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_vec(),
                    "/r3" => b"HTTP/1.1 302 Found\r\nLocation: /ok\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_vec(),
                    "/ok" => http_ok(&gif),
                    // Oversized Content-Length header
                    "/too-big-hdr" => format!(
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        GifCache::MAX_DOWNLOAD + 1
                    ).into_bytes(),
                    // Chunked/unlabeled streaming > MAX_DOWNLOAD
                    "/too-big-stream" => {
                        let mut v = b"HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n".to_vec();
                        v.extend_from_slice(b"GIF89a");
                        v.resize(v.len() + GifCache::MAX_DOWNLOAD + 100, 0);
                        v
                    }
                    // Non-GIF body
                    "/png" => http_ok(b"\x89PNG\r\n\x1a\n"),
                    _ => b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_vec(),
                }
            }
        })
        .await;

        let cache = GifCache::with_test_client(dir.0.clone(), test_http_client(), true);
        // 3 hops (/r1 -> /r2 -> /r3 -> /ok) succeeds
        assert!(cache.load(&format!("{base}/r1"), 320, 120).await.is_some());
        // 4 hops (/r0 -> /r1 -> /r2 -> /r3 -> /ok) fails
        assert!(cache.load(&format!("{base}/r0"), 320, 120).await.is_none());
        // Oversized & non-GIF rejected
        assert!(
            cache
                .load(&format!("{base}/too-big-hdr"), 320, 120)
                .await
                .is_none()
        );
        assert!(
            cache
                .load(&format!("{base}/too-big-stream"), 320, 120)
                .await
                .is_none()
        );
        assert!(cache.load(&format!("{base}/png"), 320, 120).await.is_none());

        // Production cache rejects untrusted / non-HTTPS URLs before any network call
        let prod = GifCache::with_folder(dir.0.clone());
        assert!(prod.load(&format!("{base}/ok"), 320, 120).await.is_none());
        assert!(
            prod.load("https://127.0.0.1/test.gif", 320, 120)
                .await
                .is_none()
        );
        assert!(
            prod.load("https://evil.example.com/test.gif", 320, 120)
                .await
                .is_none()
        );
    }

    #[test]
    fn production_redirect_to_untrusted_host_rejected_and_corrupt_disk_forgotten() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let dir = temp_cache_dir("corrupt");
        let (base, hits) = rt.block_on(spawn_server(|_path, _| async {
            // Invalid GIF bytes after GIF89a header -> GifInspector rejects -> forget() removes file
            http_ok(b"GIF89aBADDATA")
        }));

        let cache = GifCache::with_test_client(dir.0.clone(), test_http_client(), true);
        let url = format!("{base}/corrupt.gif");

        // Seed corrupt file on disk
        let file = cache.file_for(&url);
        fs::write(&file, b"GIF89aCORRUPT").unwrap();
        assert!(file.exists());

        // Fails decode and removes corrupt file (`forget`)
        assert!(rt.block_on(cache.load(&url, 320, 120)).is_none());
        assert!(!file.exists());
        assert_eq!(hits.load(Ordering::SeqCst), 0);

        // ReadOnly mode prevents writing or deleting cached files
        {
            let _guard = AppSettings::test_read_only_lock()
                .lock()
                .unwrap_or_else(|p| p.into_inner());
            let prev = AppSettings::is_read_only();
            AppSettings::set_read_only(true);
            fs::write(&file, b"GIF89aCORRUPT").unwrap();
            assert!(rt.block_on(cache.load(&url, 320, 120)).is_none());
            assert!(file.exists());
            AppSettings::set_read_only(prev);
        }

        // Redirect to untrusted host blocked even if production client queried
        let (redir_base, _) = rt.block_on(spawn_server(|_, _| async {
            b"HTTP/1.1 302 Found\r\nLocation: https://evil.example.com/x.gif\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_vec()
        }));
        let strict_url_cache = GifCache::with_test_client(dir.0.clone(), test_http_client(), false);
        assert!(
            rt.block_on(strict_url_cache.load(&format!("{redir_base}/a.gif"), 320, 120))
                .is_none()
        );
    }

    #[tokio::test]
    async fn lru_memory_cap_evicts_beyond_24_and_disk_prunes_beyond_150() {
        let dir = temp_cache_dir("evict");
        let gif = valid_1x1_gif();
        let gif_resp = gif.clone();
        let (base, _) = spawn_server(move |_path, _| {
            let body = gif_resp.clone();
            async move { http_ok(&body) }
        })
        .await;

        // Pre-populate 155 .gif files on disk
        for i in 0..155 {
            let p = dir.0.join(format!("PRE_{i:03}.gif"));
            fs::write(&p, &gif).unwrap();
        }

        let cache = GifCache::with_test_client(dir.0.clone(), test_http_client(), true);
        for i in 0..26 {
            let url = format!("{base}/item_{i}.gif");
            assert!(cache.load(&url, 320, 120).await.is_some());
        }

        let mem_count = {
            let mem = cache.mem.lock().unwrap();
            mem.entries.len()
        };
        assert_eq!(mem_count, GifCache::KEEP_DECODED);

        let disk_count = fs::read_dir(&dir.0)
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| e.path().extension().and_then(|x| x.to_str()) == Some("gif"))
            .count();
        assert_eq!(disk_count, GifCache::KEEP_FILES);
    }

    #[tokio::test]
    async fn cancelled_leader_does_not_poison_cache_key() {
        // 1. Exact Challenger disk-seeded cancellation scenario
        let dir = temp_cache_dir("cancel-poison-disk");
        let prod_cache = GifCache::with_folder(dir.0.clone());
        let disk_url = "https://media.giphy.com/media/cancelpoison/giphy.gif";
        fs::write(prod_cache.file_for(disk_url), valid_1x1_gif()).unwrap();

        let disk_cancelled = tokio::select! {
            biased;
            _ = prod_cache.load(disk_url, 320, 120) => {
                panic!("disk-seeded load should be cancelled on first poll");
            }
            _ = std::future::ready(()) => true,
        };
        assert!(disk_cancelled);
        assert!(prod_cache.mem.lock().unwrap().entries.is_empty());
        assert!(prod_cache.mem.lock().unwrap().order.is_empty());

        prod_cache.release_decoded();
        let disk_anim = prod_cache.load(disk_url, 320, 120).await;
        assert!(disk_anim.is_some());

        // 2. Network-backed cancellation via yield_now while server holds response
        let net_dir = temp_cache_dir("cancel-poison-net");
        let gif = valid_1x1_gif();
        let (allow_tx, allow_rx) = watch::channel(false);
        let (base, hits) = spawn_server(move |_path, hit_num| {
            let body = gif.clone();
            let mut rx = allow_rx.clone();
            async move {
                if hit_num == 1 {
                    let _ = rx.wait_for(|&allowed| allowed).await;
                }
                http_ok(&body)
            }
        })
        .await;

        let net_cache = GifCache::with_test_client(net_dir.0.clone(), test_http_client(), true);
        let net_url = format!("{base}/cancel-net.gif");

        let net_cancelled = tokio::select! {
            biased;
            _ = net_cache.load(&net_url, 320, 120) => {
                panic!("network load should be cancelled before server responds");
            }
            _ = tokio::task::yield_now() => true,
        };
        assert!(net_cancelled);
        assert!(net_cache.mem.lock().unwrap().entries.is_empty());

        let _ = allow_tx.send(true);
        net_cache.release_decoded();
        let recovered = net_cache.load(&net_url, 320, 120).await;
        assert!(recovered.is_some());
        assert!(hits.load(Ordering::SeqCst) >= 1);
    }

    #[tokio::test]
    async fn follower_retries_and_succeeds_when_leader_is_cancelled() {
        let dir = temp_cache_dir("follower-retry");
        let gif = valid_1x1_gif();
        let hit1_arrived = Arc::new(Notify::new());
        let allow_hit1 = Arc::new(Notify::new());
        let hit1_arrived_srv = Arc::clone(&hit1_arrived);
        let allow_hit1_srv = Arc::clone(&allow_hit1);

        let (base, hits) = spawn_server(move |_path, hit_num| {
            let body = gif.clone();
            let arrived = Arc::clone(&hit1_arrived_srv);
            let allow = Arc::clone(&allow_hit1_srv);
            async move {
                if hit_num == 1 {
                    arrived.notify_one();
                    allow.notified().await;
                }
                http_ok(&body)
            }
        })
        .await;

        let cache = Arc::new(GifCache::with_test_client(
            dir.0.clone(),
            test_http_client(),
            true,
        ));
        let url = format!("{base}/follower-retry.gif");

        let leader = tokio::spawn({
            let c = Arc::clone(&cache);
            let u = url.clone();
            async move { c.load(&u, 320, 120).await }
        });

        hit1_arrived.notified().await;

        let follower = tokio::spawn({
            let c = Arc::clone(&cache);
            let u = url.clone();
            async move { c.load(&u, 320, 120).await }
        });

        // Let the follower subscribe to the leader's watch channel and await rx.changed().
        tokio::task::yield_now().await;
        tokio::task::yield_now().await;

        leader.abort();
        let err = leader.await.unwrap_err();
        assert!(err.is_cancelled());

        let anim = follower
            .await
            .unwrap()
            .expect("follower must retry and succeed when leader drops");
        assert_eq!(anim.frames.len(), 1);
        assert_eq!(hits.load(Ordering::SeqCst), 2);

        allow_hit1.notify_waiters();
    }

    #[test]
    fn release_decoded_prunes_stale_closed_in_flight_entries() {
        let dir = temp_cache_dir("prune-stale");
        let cache = GifCache::with_folder(dir.0.clone());

        let (dead_tx, dead_rx) = watch::channel(None);
        drop(dead_tx);
        let (_live_tx, live_rx) = watch::channel(None);

        {
            let mut mem = cache.mem.lock().unwrap();
            mem.entries.insert(
                "dead".to_string(),
                CacheEntry::InFlight {
                    flight_id: 1,
                    rx: dead_rx,
                },
            );
            mem.order.push_back("dead".to_string());
            mem.entries.insert(
                "live".to_string(),
                CacheEntry::InFlight {
                    flight_id: 2,
                    rx: live_rx,
                },
            );
            mem.order.push_back("live".to_string());
        }

        cache.release_decoded();

        let mem = cache.mem.lock().unwrap();
        assert!(!mem.entries.contains_key("dead"));
        assert!(mem.entries.contains_key("live"));
        assert_eq!(mem.order.iter().collect::<Vec<_>>(), vec!["live"]);
    }
}

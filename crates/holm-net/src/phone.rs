//! The phone link's server (`transfer.md` H.2 to H.6, H.12; BEA-020, BEA-029): one listening thread and one thread
//! per accepted connection, serving the send page and its files by index, with `Range`. Unencrypted by design (H.13).
//! shortcut: the receive link's `/ask` and uploads (H.7 to H.10) are not served yet; their rules are
//! `holm-social::beam::phone` (`Batches`, `Yes`). A receive link is package 2.5 part 3.

use holm_base::base64::encode_url;
use holm_wire::transfer::random_bytes;
use std::collections::HashMap;
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

const MAX_CONNS: usize = 16;
const PER_ADDR_BEFORE: usize = 4;
const PER_ADDR_AFTER: usize = 6;
const HEAD_MAX: usize = 16 * 1024;
const HEAD_TIME: Duration = Duration::from_secs(5);
const WRITE_TIME: Duration = Duration::from_secs(10);
const TICK: Duration = Duration::from_millis(100);

/// What the link tells the Desk (`PhoneEvent`).
#[derive(Debug, PartialEq, Eq)]
pub enum Event {
    /// A request with the right token was served (the Desk shows "Your phone is connected" once).
    Visited,
    FileProgress {
        index: usize,
        sent: u64,
        len: u64,
    },
    FileDelivered(usize),
}

/// One file of a send link; files are named only by their index (H.3).
#[derive(Clone, Debug)]
pub struct SendFile {
    pub path: PathBuf,
    pub name: String,
    pub len: u64,
}

/// H.5: the union of the byte ranges sent of one file; delivered when it covers every byte.
#[derive(Clone, Debug, Default)]
pub struct Ranges {
    pub len: u64,
    spans: Vec<(u64, u64)>,
}

impl Ranges {
    pub fn new(len: u64) -> Ranges {
        Ranges { len, spans: vec![] }
    }

    /// Bytes `[from, to)` went out.
    pub fn add(&mut self, from: u64, to: u64) {
        let to = to.min(self.len);
        if from >= to {
            return;
        }
        self.spans.push((from, to));
        self.spans.sort_unstable();
        let mut merged: Vec<(u64, u64)> = Vec::with_capacity(self.spans.len());
        for &(a, b) in &self.spans {
            match merged.last_mut() {
                Some(l) if a <= l.1 => l.1 = l.1.max(b),
                _ => merged.push((a, b)),
            }
        }
        self.spans = merged;
    }

    pub fn sent(&self) -> u64 {
        self.spans.iter().map(|(a, b)| b - a).sum()
    }

    pub fn delivered(&self) -> bool {
        self.sent() == self.len
    }
}

/// Where a request goes after the gate of H.2.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Route {
    Page,
    /// Index, `?open`.
    File(usize, bool),
}

/// H.2: token, then `Host`, then a `POST`'s `Origin`. Errors are the status to answer.
pub fn route(
    method: &str,
    target: &str,
    host: Option<&str>,
    origin: Option<&str>,
    base: &str,
    token: &str,
    files: usize,
) -> Result<Route, u16> {
    let prefix = format!("/{token}/");
    let Some(rest) = target.strip_prefix(&prefix) else {
        return Err(404);
    };
    if host != Some(base) {
        return Err(400);
    }
    if method == "POST" && origin.is_some_and(|o| o != format!("http://{base}")) {
        return Err(403);
    }
    if method != "GET" && method != "HEAD" {
        return Err(404); // a send link takes no upload; no other path exists
    }
    let (path, query) = rest.split_once('?').unwrap_or((rest, ""));
    if path.is_empty() && query.is_empty() {
        return Ok(Route::Page);
    }
    let i = path.strip_prefix("f/").ok_or(404u16)?;
    if i.is_empty() || !i.bytes().all(|b| b.is_ascii_digit()) || i.len() > 6 {
        return Err(404);
    }
    let i: usize = i.parse().map_err(|_| 404u16)?;
    if i >= files || !(query.is_empty() || query == "open") {
        return Err(404);
    }
    Ok(Route::File(i, query == "open"))
}

/// H.4: the inline type for *Open*, by ending (case ignored); `None`: attachment only.
pub fn open_type(name: &str) -> Option<&'static str> {
    let e = name.rsplit_once('.')?.1.to_ascii_lowercase();
    Some(match e.as_str() {
        "jpg" | "jpeg" => "image/jpeg",
        "png" => "image/png",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "heic" => "image/heic",
        "mp4" => "video/mp4",
        "m4v" => "video/x-m4v",
        "mov" => "video/quicktime",
        "mp3" => "audio/mpeg",
        "m4a" => "audio/mp4",
        "pdf" => "application/pdf",
        "txt" => "text/plain; charset=utf-8",
        _ => return None,
    })
}

/// A `Range` that cannot be served: 416.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Unsatisfiable;

/// A single `Range: bytes=…` against `len`: `Ok(None)` serves all.
pub fn parse_range(v: Option<&str>, len: u64) -> Result<Option<(u64, u64)>, Unsatisfiable> {
    let Some(v) = v else { return Ok(None) };
    let Some(spec) = v.trim().strip_prefix("bytes=") else {
        return Ok(None);
    };
    if spec.contains(',') {
        return Ok(None); // several ranges: the whole file
    }
    let (a, b) = spec.split_once('-').ok_or(Unsatisfiable)?;
    let num = |s: &str| s.trim().parse::<u64>().map_err(|_| Unsatisfiable);
    let (from, to) = match (a.trim().is_empty(), b.trim().is_empty()) {
        (true, false) => {
            let n = num(b)?.min(len);
            if n == 0 {
                return Err(Unsatisfiable);
            }
            (len - n, len)
        }
        (false, true) => (num(a)?, len),
        (false, false) => (num(a)?, num(b)?.saturating_add(1).min(len)),
        (true, true) => return Err(Unsatisfiable),
    };
    if from >= len || from >= to {
        return Err(Unsatisfiable);
    }
    Ok(Some((from, to)))
}

const PAGE_CSP: &str = "default-src 'none'; style-src 'unsafe-inline'; script-src 'self'; connect-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'";
const FILE_CSP: &str = "default-src 'none'; sandbox; frame-ancestors 'none'";

/// H.3: the headers of every answer.
fn head(status: u16, csp: &str, extra: &str) -> String {
    let reason = match status {
        200 => "OK",
        206 => "Partial Content",
        400 => "Bad Request",
        403 => "Forbidden",
        404 => "Not Found",
        410 => "Gone",
        416 => "Range Not Satisfiable",
        _ => "Error",
    };
    format!(
        "HTTP/1.1 {status} {reason}\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\n\
         Referrer-Policy: no-referrer\r\nX-Frame-Options: DENY\r\nContent-Security-Policy: {csp}\r\n\
         Connection: close\r\n{extra}\r\n"
    )
}

fn esc(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            '&' => "&amp;".into(),
            '<' => "&lt;".into(),
            '>' => "&gt;".into(),
            '"' => "&quot;".into(),
            '\'' => "&#39;".into(),
            c => c.to_string(),
        })
        .collect()
}

fn size(n: u64) -> String {
    const U: [&str; 4] = ["B", "KB", "MB", "GB"];
    let mut v = n as f64;
    let mut u = 0;
    while v >= 1000.0 && u < 3 {
        v /= 1000.0;
        u += 1;
    }
    if u == 0 {
        format!("{n} B")
    } else {
        format!("{v:.1} {}", U[u])
    }
}

/// H.4: the send page.
pub fn send_page(files: &[SendFile]) -> String {
    let total: u64 = files.iter().map(|f| f.len).sum();
    let count = if files.len() == 1 {
        "1 file".to_string()
    } else {
        format!("{} files", files.len())
    };
    let mut rows = String::new();
    for (i, f) in files.iter().enumerate() {
        let open = if open_type(&f.name).is_some() {
            format!(r#" <a href="f/{i}?open">Open</a>"#)
        } else {
            String::new()
        };
        rows.push_str(&format!(
            r#"<li>{} · {} <a href="f/{i}" download>Download</a>{open}</li>"#,
            esc(&f.name),
            size(f.len)
        ));
    }
    format!(
        "<!DOCTYPE html><html lang=\"en\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" \
         content=\"width=device-width\"><title>Files from Holm</title></head><body><h1>Files from Holm</h1>\
         <p>{count} · {}</p><ul>{rows}</ul><p>This page only works on the same Wi-Fi as the PC, and only until \
         you're done there.</p></body></html>",
        size(total)
    )
}

struct Shared {
    files: Vec<SendFile>,
    token: String,
    base: String,
    stop: AtomicBool,
    draining: AtomicBool,
    ranges: Mutex<Vec<Ranges>>,
    conns: Mutex<(usize, HashMap<IpAddr, usize>)>,
    seen: Mutex<Vec<IpAddr>>,
    running: Mutex<usize>,
    events: mpsc::Sender<Event>,
}

/// An open send link.
pub struct Link {
    pub url: String,
    shared: Arc<Shared>,
    accept: Option<JoinHandle<()>>,
}

impl Link {
    /// Listens on `ip` at a port the system picks (H.1). The token is 16 random bytes, base64url (H.2).
    pub fn open_send(
        ip: Ipv4Addr,
        files: Vec<SendFile>,
        events: mpsc::Sender<Event>,
    ) -> io::Result<Link> {
        let token = encode_url(&random_bytes::<16>().map_err(|_| io::Error::other("random"))?);
        let listener = TcpListener::bind(SocketAddr::from((ip, 0)))?;
        listener.set_nonblocking(true)?;
        let base = listener.local_addr()?.to_string();
        let url = format!("http://{base}/{token}/");
        let ranges = files.iter().map(|f| Ranges::new(f.len)).collect();
        let shared = Arc::new(Shared {
            files,
            token,
            base,
            stop: AtomicBool::new(false),
            draining: AtomicBool::new(false),
            ranges: Mutex::new(ranges),
            conns: Mutex::new((0, HashMap::new())),
            seen: Mutex::new(vec![]),
            running: Mutex::new(0),
            events,
        });
        let sh = shared.clone();
        let accept = std::thread::Builder::new()
            .name("holm-phone".into())
            .spawn(move || accept_loop(listener, &sh))?;
        Ok(Link {
            url,
            shared,
            accept: Some(accept),
        })
    }

    /// `PhoneSoft`: new requests get 404; running downloads go on.
    pub fn drain(&self) {
        self.shared.draining.store(true, Ordering::SeqCst);
    }

    /// A download is still running (for `Soft { running }`).
    pub fn running(&self) -> bool {
        *lock(&self.shared.running) > 0
    }

    /// `Phone(Close)`: no new connection; running ones end at their next write.
    pub fn close(mut self) {
        self.stop();
    }

    fn stop(&mut self) {
        self.shared.stop.store(true, Ordering::SeqCst);
        if let Some(t) = self.accept.take() {
            let _ = t.join();
        }
    }
}

impl Drop for Link {
    fn drop(&mut self) {
        self.stop();
    }
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn accept_loop(listener: TcpListener, sh: &Arc<Shared>) {
    while !sh.stop.load(Ordering::SeqCst) {
        let (s, from) = match listener.accept() {
            Ok(x) => x,
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                std::thread::sleep(TICK);
                continue;
            }
            Err(_) => {
                std::thread::sleep(TICK);
                continue;
            }
        };
        let ip = from.ip();
        {
            let limit = if lock(&sh.seen).contains(&ip) {
                PER_ADDR_AFTER
            } else {
                PER_ADDR_BEFORE
            };
            let mut c = lock(&sh.conns);
            let per = c.1.get(&ip).copied().unwrap_or(0);
            if c.0 >= MAX_CONNS || per >= limit {
                continue; // H.12: over a limit the connection is closed
            }
            c.0 += 1;
            *c.1.entry(ip).or_insert(0) += 1;
        }
        let sh2 = sh.clone();
        let spawned = std::thread::Builder::new()
            .name("holm-phone-conn".into())
            .spawn(move || {
                let _ = serve(s, ip, &sh2);
                let mut c = lock(&sh2.conns);
                c.0 -= 1;
                if let Some(n) = c.1.get_mut(&ip) {
                    *n -= 1;
                }
            });
        if spawned.is_err() {
            let mut c = lock(&sh.conns);
            c.0 -= 1;
            if let Some(n) = c.1.get_mut(&ip) {
                *n -= 1;
            }
        }
    }
}

/// H.12: the request head, at most 16 KiB within 5 s.
fn read_head(s: &mut TcpStream) -> io::Result<String> {
    let end = Instant::now() + HEAD_TIME;
    let mut buf = Vec::with_capacity(1024);
    let mut b = [0u8; 1024];
    loop {
        let left = end.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(io::ErrorKind::TimedOut.into());
        }
        s.set_read_timeout(Some(left))?;
        let n = s.read(&mut b)?;
        if n == 0 {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        buf.extend_from_slice(&b[..n]);
        if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            buf.truncate(i);
            return String::from_utf8(buf).map_err(|_| io::ErrorKind::InvalidData.into());
        }
        if buf.len() > HEAD_MAX {
            return Err(io::ErrorKind::InvalidData.into());
        }
    }
}

fn serve(mut s: TcpStream, ip: IpAddr, sh: &Shared) -> io::Result<()> {
    s.set_nonblocking(false)?;
    s.set_write_timeout(Some(WRITE_TIME))?;
    let h = read_head(&mut s)?;
    let mut lines = h.split("\r\n");
    let mut first = lines.next().unwrap_or("").split(' ');
    let (method, target) = (first.next().unwrap_or(""), first.next().unwrap_or(""));
    let mut headers: HashMap<String, String> = HashMap::new();
    for l in lines {
        if let Some((k, v)) = l.split_once(':') {
            headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_string());
        }
    }
    let get = |k: &str| headers.get(k).map(String::as_str);
    let r = route(
        method,
        target,
        get("host"),
        get("origin"),
        &sh.base,
        &sh.token,
        sh.files.len(),
    );
    if r.is_ok() || r == Err(400) || r == Err(403) {
        let mut seen = lock(&sh.seen);
        if !seen.contains(&ip) {
            seen.push(ip);
        }
    }
    let r = match r {
        Ok(_) if sh.draining.load(Ordering::SeqCst) => Err(404),
        r => r,
    };
    let body_only = method != "HEAD";
    match r {
        Err(code) => {
            s.write_all(head(code, PAGE_CSP, "Content-Length: 0\r\n").as_bytes())?;
        }
        Ok(Route::Page) => {
            let _ = sh.events.send(Event::Visited);
            let page = send_page(&sh.files);
            let extra = format!(
                "Content-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\n",
                page.len()
            );
            s.write_all(head(200, PAGE_CSP, &extra).as_bytes())?;
            if body_only {
                s.write_all(page.as_bytes())?;
            }
        }
        Ok(Route::File(i, open)) => {
            let _ = sh.events.send(Event::Visited);
            *lock(&sh.running) += 1;
            let r = send_file(&mut s, sh, i, open, get("range"), body_only);
            *lock(&sh.running) -= 1;
            r?;
        }
    }
    s.flush()
}

fn send_file(
    s: &mut TcpStream,
    sh: &Shared,
    i: usize,
    open: bool,
    range: Option<&str>,
    body: bool,
) -> io::Result<()> {
    let f = &sh.files[i];
    let mut file = match File::open(&f.path) {
        Ok(x) if x.metadata().is_ok_and(|m| m.is_file() && m.len() == f.len) => x,
        _ => {
            let msg = "This file is no longer there";
            let extra = format!(
                "Content-Type: text/plain; charset=utf-8\r\nContent-Length: {}\r\n",
                msg.len()
            );
            s.write_all(head(410, FILE_CSP, &extra).as_bytes())?;
            return s.write_all(msg.as_bytes());
        }
    };
    let (from, to, status) = match parse_range(range, f.len) {
        Err(Unsatisfiable) => {
            let extra = format!("Content-Range: bytes */{}\r\nContent-Length: 0\r\n", f.len);
            return s.write_all(head(416, FILE_CSP, &extra).as_bytes());
        }
        Ok(None) => (0, f.len, 200),
        Ok(Some((a, b))) => (a, b, 206),
    };
    let (ty, disp) = match open.then(|| open_type(&f.name)).flatten() {
        Some(t) => (t, "inline"),
        None => ("application/octet-stream", "attachment"),
    };
    let name: String = f
        .name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || "._- ".contains(c) {
                c
            } else {
                '_'
            }
        })
        .collect();
    let mut extra = format!(
        "Content-Type: {ty}\r\nContent-Disposition: {disp}; filename=\"{name}\"\r\nAccept-Ranges: bytes\r\nContent-Length: {}\r\n",
        to - from
    );
    if status == 206 {
        extra.push_str(&format!(
            "Content-Range: bytes {from}-{}/{}\r\n",
            to - 1,
            f.len
        ));
    }
    s.write_all(head(status, FILE_CSP, &extra).as_bytes())?;
    if !body {
        return Ok(());
    }
    if f.len == 0 {
        let _ = sh.events.send(Event::FileDelivered(i));
    }
    file.seek(SeekFrom::Start(from))?;
    let mut buf = vec![0u8; 64 * 1024];
    let mut at = from;
    let mut last = Instant::now() - TICK;
    while at < to {
        if sh.stop.load(Ordering::SeqCst) {
            return Err(io::ErrorKind::Interrupted.into());
        }
        let want = buf.len().min((to - at) as usize);
        let n = file.read(&mut buf[..want])?;
        if n == 0 {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        s.write_all(&buf[..n])?;
        let (sent, done) = {
            let mut r = lock(&sh.ranges);
            let was = r[i].delivered();
            r[i].add(at, at + n as u64);
            (r[i].sent(), !was && r[i].delivered())
        };
        at += n as u64;
        if done {
            let _ = sh.events.send(Event::FileProgress {
                index: i,
                sent,
                len: f.len,
            });
            let _ = sh.events.send(Event::FileDelivered(i));
        } else if last.elapsed() >= TICK {
            last = Instant::now();
            let _ = sh.events.send(Event::FileProgress {
                index: i,
                sent,
                len: f.len,
            });
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranges_union() {
        let mut r = Ranges::new(100);
        r.add(0, 40);
        r.add(60, 100);
        assert!(!r.delivered());
        r.add(30, 70);
        assert!(r.delivered());
        r.add(90, 500);
        assert_eq!(r.sent(), 100);
        assert!(Ranges::new(0).delivered());
    }
}

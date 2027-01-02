//! The Focumon listener thread (`tools-outside.md` F1, F2; `formats-neighbours.md` 3.3, 3.4): TCP `127.0.0.1:47631`
//! only, 8 connections at once, 5 s each, one request per connection. The checks are `holm_wire::focumon`'s.

use holm_wire::focumon::{self, Status};
use std::io::{ErrorKind, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// The one port (3.3).
pub const PORT: u16 = 47631;
const MAX_CONNECTIONS: usize = 8;
const LIMIT: Duration = Duration::from_secs(5);
const POLL: Duration = Duration::from_millis(250);

/// The port is taken by someone else (`ListenerBusy`).
#[derive(Debug, PartialEq, Eq)]
pub struct Busy;

/// A running listener; dropping it stops it and closes the port (`Session(StopListening)`).
pub struct Listener {
    stop: Arc<AtomicBool>,
    addr: SocketAddr,
    thread: Option<JoinHandle<()>>,
}

impl Listener {
    /// `Session(Listen)`. `on_status` gets each status that passed 3.3; its anchor is relative to the moment it
    /// arrived (milliseconds; the core adds its `Mono`).
    pub fn start(on_status: impl Fn(Status) + Send + Sync + 'static) -> Result<Self, Busy> {
        Self::start_on(PORT, on_status)
    }

    /// As `start` on another port (0 in tests).
    pub fn start_on(
        port: u16,
        on_status: impl Fn(Status) + Send + Sync + 'static,
    ) -> Result<Self, Busy> {
        let sock = socket2::Socket::new(socket2::Domain::IPV4, socket2::Type::STREAM, None)
            .map_err(|_| Busy)?;
        let addr = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
        sock.bind(&addr.into()).map_err(|_| Busy)?;
        sock.listen(MAX_CONNECTIONS as i32).map_err(|_| Busy)?;
        sock.set_nonblocking(true).map_err(|_| Busy)?;
        let listener: TcpListener = sock.into();
        let addr = listener.local_addr().map_err(|_| Busy)?;
        let stop = Arc::new(AtomicBool::new(false));
        let on_status = Arc::new(on_status);
        let s = stop.clone();
        let thread = std::thread::Builder::new()
            .name("focumon".into())
            .spawn(move || accept_loop(listener, s, on_status))
            .map_err(|_| Busy)?;
        Ok(Self {
            stop,
            addr,
            thread: Some(thread),
        })
    }

    pub fn addr(&self) -> SocketAddr {
        self.addr
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

fn accept_loop<F: Fn(Status) + Send + Sync + 'static>(
    l: TcpListener,
    stop: Arc<AtomicBool>,
    f: Arc<F>,
) {
    let open = Arc::new(AtomicUsize::new(0));
    while !stop.load(Ordering::SeqCst) {
        let conn = match l.accept() {
            Ok((c, _)) => c,
            // shortcut: the accept is polled every 250 ms so a stop needs no connect (only the dialler connects);
            // a per-OS wake-up would save these idle wake-ups.
            Err(e) if e.kind() == ErrorKind::WouldBlock => {
                std::thread::sleep(POLL);
                continue;
            }
            Err(_) => continue,
        };
        if conn.set_nonblocking(false).is_err() {
            continue;
        }
        if open.fetch_add(1, Ordering::SeqCst) >= MAX_CONNECTIONS {
            // A 9th is closed at once without an answer.
            open.fetch_sub(1, Ordering::SeqCst);
            drop(conn);
            continue;
        }
        let (o, f) = (open.clone(), f.clone());
        let spawned = std::thread::Builder::new()
            .name("focumon-conn".into())
            .spawn(move || {
                serve(conn, &*f);
                o.fetch_sub(1, Ordering::SeqCst);
            });
        if spawned.is_err() {
            open.fetch_sub(1, Ordering::SeqCst);
        }
    }
}

/// Reads more bytes into `buf` before `deadline`; `Ok(false)` when the peer closed.
fn more(c: &mut TcpStream, buf: &mut Vec<u8>, deadline: Instant) -> Result<bool, ()> {
    let left = deadline.checked_duration_since(Instant::now()).ok_or(())?;
    c.set_read_timeout(Some(left.max(Duration::from_millis(1))))
        .map_err(|_| ())?;
    let mut piece = [0u8; 2048];
    match c.read(&mut piece) {
        Ok(0) => Ok(false),
        Ok(n) => {
            buf.extend_from_slice(&piece[..n]);
            Ok(true)
        }
        Err(e) if e.kind() == ErrorKind::Interrupted => Ok(true),
        Err(_) => Err(()),
    }
}

/// `Err(())`: time ran out or the socket failed; closed without an answer.
fn judge(c: &mut TcpStream, deadline: Instant) -> Result<Result<Status, u16>, ()> {
    let mut buf = Vec::new();
    let end = loop {
        match focumon::head_end(&buf) {
            Err(code) => return Ok(Err(code)),
            Ok(Some(n)) => break n,
            Ok(None) => {
                if !more(c, &mut buf, deadline)? {
                    return Ok(Err(400));
                }
            }
        }
    };
    let len = match focumon::judge_head(&buf[..end - 4]) {
        Ok(n) => n,
        Err(code) => return Ok(Err(code)),
    };
    while buf.len() < end + len {
        if !more(c, &mut buf, deadline)? {
            return Ok(Err(400));
        }
    }
    Ok(focumon::read_status(&buf[end..end + len], 0))
}

fn serve(mut c: TcpStream, f: &dyn Fn(Status)) {
    let deadline = Instant::now() + LIMIT;
    let Ok(result) = judge(&mut c, deadline) else {
        return;
    };
    let code = match result {
        Ok(status) => {
            f(status);
            204
        }
        Err(code) => code,
    };
    if let Some(left) = deadline.checked_duration_since(Instant::now()) {
        let _ = c.set_write_timeout(Some(left.max(Duration::from_millis(1))));
        let _ = c.write_all(&focumon::reply(code));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    fn ask(addr: SocketAddr, req: &[u8]) -> String {
        let mut c = TcpStream::connect(addr).unwrap();
        c.write_all(req).unwrap();
        c.shutdown(std::net::Shutdown::Write).unwrap();
        let mut out = String::new();
        c.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
        let _ = c.read_to_string(&mut out);
        out
    }

    fn request(head: &str, body: &str) -> Vec<u8> {
        format!("{head}\r\n\r\n{body}").into_bytes()
    }

    const GOOD: &str = "POST /focumon HTTP/1.1\r\nHost: 127.0.0.1:47631\r\nOrigin: chrome-extension://abc\r\nX-Holm-Focumon: 1";

    /// TLB-024, SRV-018 with local sockets only: recorded requests, the refusals of 3.7, loopback only, port taken,
    /// off closes the port. Port 0 keeps tests apart from a running Holm.
    #[test]
    fn tlb_024_listener() {
        let got = Arc::new(Mutex::new(Vec::new()));
        let g = got.clone();
        let l = Listener::start_on(0, move |s| g.lock().unwrap().push(s)).unwrap();
        let addr = l.addr();
        assert!(
            addr.ip().is_loopback(),
            "another computer gets no connection"
        );

        let body = r#"{"v":1,"phase":"focus","down":false,"seconds":1500,"monster":"Breeze"}"#;
        let ok = ask(
            addr,
            &request(&format!("{GOOD}\r\nContent-Length: {}", body.len()), body),
        );
        assert_eq!(ok.as_bytes(), focumon::reply(204).as_slice());
        let gone = r#"{"v":1,"phase":"gone"}"#;
        let ok = ask(
            addr,
            &request(&format!("{GOOD}\r\nContent-Length: {}", gone.len()), gone),
        );
        assert!(ok.starts_with("HTTP/1.1 204 No Content\r\n"));

        let refusals: &[(&[u8], u16)] = &[
            (b"POST /focumon HTTP/1.1\r\nHost: 127.0.0.1:47631\r\nOrigin: https://www.focumon.com\r\nX-Holm-Focumon: 1\r\nContent-Length: 2\r\n\r\n{}", 403),
            (b"OPTIONS /focumon HTTP/1.1\r\nHost: 127.0.0.1:47631\r\n\r\n", 405),
            (b"POST /focumon HTTP/1.1\r\nHost: 127.0.0.1:47631\r\nOrigin: moz-extension://abc\r\nX-Holm-Focumon: 1\r\n\r\n", 400),
            (b"POST /focumon HTTP/1.1\r\nHost: 127.0.0.1:47631\r\nOrigin: moz-extension://abc\r\nX-Holm-Focumon: 1\r\nContent-Length: 4097\r\n\r\n", 413),
            (b"POST /focumon HTTP/2\r\nHost: 127.0.0.1:47631\r\n\r\n", 400),
            (b"POST /focumon?x HTTP/1.1\r\nHost: 127.0.0.1:47631\r\nOrigin: chrome-extension://a\r\nX-Holm-Focumon: 1\r\nContent-Length: 2\r\n\r\n{}", 403),
            // Body shorter than its length, then closed.
            (b"POST /focumon HTTP/1.1\r\nHost: 127.0.0.1:47631\r\nOrigin: chrome-extension://a\r\nX-Holm-Focumon: 1\r\nContent-Length: 50\r\n\r\n{}", 400),
            // FO5.
            (b"POST /focumon HTTP/1.1\r\nHost: localhost:47631\r\nOrigin: chrome-extension://a\r\nX-Holm-Focumon: 1\r\nContent-Length: 37\r\n\r\n{\"v\":1.0,\"phase\":\"focus\",\"seconds\":1}", 400),
        ];
        for (req, code) in refusals {
            let a = ask(addr, req);
            assert_eq!(
                a.as_bytes(),
                focumon::reply(*code).as_slice(),
                "{}",
                String::from_utf8_lossy(req)
            );
        }
        // No end of head within 8192 bytes.
        assert!(ask(addr, &vec![b'a'; 9000]).starts_with("HTTP/1.1 400 "));

        let seen = got.lock().unwrap().clone();
        assert_eq!(seen.len(), 2, "only passed statuses reach the core");
        assert!(matches!(
            seen[0],
            Status::Shown {
                anchor_ms: -1_500_000,
                ..
            }
        ));
        assert_eq!(seen[1], Status::Gone);

        // Port taken.
        assert_eq!(Listener::start_on(addr.port(), |_| {}).err(), Some(Busy));
        drop(l);
        assert!(
            TcpStream::connect_timeout(&addr, Duration::from_millis(500)).is_err(),
            "off closes the port"
        );
    }
}

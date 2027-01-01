//! The little HTTP/1.1 the relay client needs (`relay.md` G1, G2, V2, O1, O2): one request on a dialled
//! connection, the answer's head, and its body by `Content-Length`, chunks or until the end.
use std::{
    io::{self, ErrorKind, Read, Write},
    time::Instant,
};

use holm_wire::relay::Request;

use crate::dialler::Connection;

const HEAD_MAX: usize = 16 * 1024;

pub(crate) struct Head {
    pub status: u16,
    /// `Sec-WebSocket-Accept`.
    pub accept: Option<String>,
    pub length: Option<u64>,
    chunked: bool,
    close: bool,
}

enum Body {
    Length(u64),
    /// Bytes left in the current chunk; `None` before a size line.
    Chunked(Option<u64>),
    ToEnd,
    Done,
}

pub(crate) struct HttpConn {
    pub conn: Connection,
    buf: Vec<u8>,
    body: Body,
    close: bool,
}

fn timed_out() -> io::Error {
    io::Error::new(ErrorKind::TimedOut, "relay answer timeout")
}

impl HttpConn {
    pub fn new(conn: Connection) -> Self {
        HttpConn {
            conn,
            buf: Vec::new(),
            body: Body::Done,
            close: false,
        }
    }

    /// Reads more bytes into the buffer, waiting no later than `until`.
    fn fill(&mut self, until: Instant) -> io::Result<usize> {
        let left = until.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(timed_out());
        }
        self.conn.set_read_timeout(Some(left))?;
        let mut chunk = [0u8; 8192];
        let n = match self.conn.read(&mut chunk) {
            Err(e) if matches!(e.kind(), ErrorKind::WouldBlock) => return Err(timed_out()),
            r => r?,
        };
        self.buf.extend_from_slice(&chunk[..n]);
        Ok(n)
    }

    pub fn send(&mut self, host: &str, req: &Request, until: Instant) -> io::Result<()> {
        let mut out = format!("{} {} HTTP/1.1\r\nHost: {host}\r\n", req.method, req.path);
        for (k, v) in &req.headers {
            out.push_str(&format!("{k}: {v}\r\n"));
        }
        if let Some(b) = &req.body {
            out.push_str(&format!("Content-Length: {}\r\n", b.len()));
        }
        out.push_str("\r\n");
        if let Some(b) = &req.body {
            out.push_str(b);
        }
        self.conn.set_write_timeout(Some(
            until
                .saturating_duration_since(Instant::now())
                .max(std::time::Duration::from_millis(1)),
        ))?;
        self.conn.write_all(out.as_bytes())?;
        self.conn.flush()
    }

    pub fn head(&mut self, until: Instant, method: &str) -> io::Result<Head> {
        let head = self.head_only(until)?;
        self.head_body(&head, method);
        Ok(head)
    }

    /// The connection and the bytes already read after the head (a WebSocket's first frames).
    pub fn into_parts(self) -> (Connection, Vec<u8>) {
        (self.conn, self.buf)
    }

    /// Sets how the body is read, from the head.
    pub fn head_body(&mut self, head: &Head, method: &str) {
        self.close = head.close;
        self.body = if method == "HEAD" || head.status == 204 || head.status == 304 {
            Body::Done
        } else if head.chunked {
            Body::Chunked(None)
        } else if let Some(n) = head.length {
            Body::Length(n)
        } else {
            self.close = true;
            Body::ToEnd
        };
    }

    pub fn head_only(&mut self, until: Instant) -> io::Result<Head> {
        let end = loop {
            if let Some(p) = self.buf.windows(4).position(|w| w == b"\r\n\r\n") {
                break p;
            }
            if self.buf.len() > HEAD_MAX {
                return Err(io::Error::new(ErrorKind::InvalidData, "head too long"));
            }
            if self.fill(until)? == 0 {
                return Err(io::Error::new(ErrorKind::UnexpectedEof, "no answer"));
            }
        };
        let text = String::from_utf8_lossy(&self.buf[..end]).into_owned();
        self.buf.drain(..end + 4);
        let mut lines = text.split("\r\n");
        let status: u16 = lines
            .next()
            .and_then(|l| l.split(' ').nth(1))
            .and_then(|s| s.parse().ok())
            .filter(|s| (100..600).contains(s))
            .ok_or_else(|| io::Error::new(ErrorKind::InvalidData, "status line"))?;
        let mut head = Head {
            status,
            accept: None,
            length: None,
            chunked: false,
            close: false,
        };
        for l in lines {
            let Some((k, v)) = l.split_once(':') else {
                continue;
            };
            let (k, v) = (k.trim().to_ascii_lowercase(), v.trim().to_ascii_lowercase());
            match k.as_str() {
                "content-length" => head.length = v.parse().ok(),
                "transfer-encoding" => head.chunked = v.contains("chunked"),
                "connection" => head.close = v.contains("close"),
                "sec-websocket-accept" => {
                    head.accept = Some(
                        l.split_once(':')
                            .map(|x| x.1.trim().to_owned())
                            .unwrap_or_default(),
                    )
                }
                _ => {}
            }
        }
        Ok(head)
    }

    /// Some body bytes into `out`; `Ok(0)` when the body ended cleanly.
    pub fn body(&mut self, out: &mut Vec<u8>, until: Instant) -> io::Result<usize> {
        loop {
            match self.body {
                Body::Done => return Ok(0),
                Body::Length(0) => {
                    self.body = Body::Done;
                    return Ok(0);
                }
                Body::Length(n) => {
                    if self.buf.is_empty() && self.fill(until)? == 0 {
                        return Err(io::Error::new(ErrorKind::UnexpectedEof, "body broke off"));
                    }
                    let take = (n as usize).min(self.buf.len());
                    out.extend(self.buf.drain(..take));
                    self.body = Body::Length(n - take as u64);
                    return Ok(take);
                }
                Body::ToEnd => {
                    if self.buf.is_empty() && self.fill(until)? == 0 {
                        self.body = Body::Done;
                        return Ok(0);
                    }
                    let n = self.buf.len();
                    out.append(&mut self.buf);
                    return Ok(n);
                }
                Body::Chunked(None) => {
                    let Some(p) = self.buf.windows(2).position(|w| w == b"\r\n") else {
                        if self.buf.len() > 1024 {
                            return Err(io::Error::new(ErrorKind::InvalidData, "chunk size"));
                        }
                        if self.fill(until)? == 0 {
                            return Err(io::Error::new(ErrorKind::UnexpectedEof, "body broke off"));
                        }
                        continue;
                    };
                    let line = String::from_utf8_lossy(&self.buf[..p]).into_owned();
                    self.buf.drain(..p + 2);
                    let size = u64::from_str_radix(line.split(';').next().unwrap_or("").trim(), 16)
                        .map_err(|_| io::Error::new(ErrorKind::InvalidData, "chunk size"))?;
                    if size == 0 {
                        // trailers up to the empty line
                        loop {
                            if let Some(p) = self.buf.windows(2).position(|w| w == b"\r\n") {
                                let empty = p == 0;
                                self.buf.drain(..p + 2);
                                if empty {
                                    break;
                                }
                            } else if self.fill(until)? == 0 {
                                return Err(io::Error::new(ErrorKind::UnexpectedEof, "trailers"));
                            }
                        }
                        self.body = Body::Done;
                        return Ok(0);
                    }
                    self.body = Body::Chunked(Some(size));
                }
                Body::Chunked(Some(0)) => {
                    while self.buf.len() < 2 {
                        if self.fill(until)? == 0 {
                            return Err(io::Error::new(ErrorKind::UnexpectedEof, "chunk end"));
                        }
                    }
                    if &self.buf[..2] != b"\r\n" {
                        return Err(io::Error::new(ErrorKind::InvalidData, "chunk end"));
                    }
                    self.buf.drain(..2);
                    self.body = Body::Chunked(None);
                }
                Body::Chunked(Some(n)) => {
                    if self.buf.is_empty() && self.fill(until)? == 0 {
                        return Err(io::Error::new(ErrorKind::UnexpectedEof, "body broke off"));
                    }
                    let take = (n as usize).min(self.buf.len());
                    out.extend(self.buf.drain(..take));
                    self.body = Body::Chunked(Some(n - take as u64));
                    return Ok(take);
                }
            }
        }
    }

    /// Reads the body up to `max` bytes. `complete` is false when it broke off, ran past `max` or ran out of time.
    pub fn read_body(&mut self, max: usize, until: Instant) -> (Vec<u8>, bool) {
        let mut out = Vec::new();
        loop {
            match self.body(&mut out, until) {
                Ok(0) => return (out, true),
                Ok(_) if out.len() > max => {
                    self.close = true;
                    return (out, false);
                }
                Ok(_) => {}
                Err(_) => {
                    self.close = true;
                    return (out, false);
                }
            }
        }
    }

    /// The connection can carry another request.
    pub fn reusable(&self) -> bool {
        !self.close && matches!(self.body, Body::Done) && self.buf.is_empty()
    }
}

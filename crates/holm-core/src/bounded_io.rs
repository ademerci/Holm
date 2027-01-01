use std::io::{self, Read};

use tokio::io::{AsyncRead, AsyncReadExt, AsyncSeek, AsyncSeekExt};

/// Reads untrusted streams and HTTP bodies without trusting declared lengths or buffering
/// past a hard byte cap (`HOLM-SEC-011`).
pub struct BoundedIo;

impl BoundedIo {
    const CHUNK_SIZE: usize = 64 * 1024;

    /// Synchronously reads up to `maximum` bytes from `source`, returning `InvalidData` if exceeded.
    pub fn read_all_bytes<R: Read>(source: &mut R, maximum: usize) -> io::Result<Vec<u8>> {
        let mut out = Vec::new();
        let mut buf = [0u8; Self::CHUNK_SIZE];
        loop {
            let n = source.read(&mut buf)?;
            if n == 0 {
                break;
            }
            if out.len().saturating_add(n) > maximum {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "The answer is too large.",
                ));
            }
            out.extend_from_slice(&buf[..n]);
        }
        Ok(out)
    }

    /// Asynchronously reads up to `maximum` bytes from `source`, failing immediately if
    /// `declared_len` exceeds `maximum` or once streamed bytes exceed `maximum`.
    pub async fn read_all_bytes_async<R: AsyncRead + Unpin>(
        source: &mut R,
        maximum: usize,
    ) -> io::Result<Vec<u8>> {
        Self::read_all_bytes_with_len_async(source, None, maximum).await
    }

    /// Seekable async stream variant that checks stream length up front before buffering.
    pub async fn read_all_bytes_seek_async<R: AsyncRead + AsyncSeek + Unpin>(
        source: &mut R,
        maximum: usize,
    ) -> io::Result<Vec<u8>> {
        let cur = source.stream_position().await?;
        let end = source.seek(io::SeekFrom::End(0)).await?;
        source.seek(io::SeekFrom::Start(cur)).await?;
        let remaining = end.saturating_sub(cur);
        Self::read_all_bytes_with_len_async(source, Some(remaining), maximum).await
    }

    /// Asynchronously reads up to `maximum` bytes from `source`, enforcing any `declared_len`
    /// hint before reading.
    pub async fn read_all_bytes_with_len_async<R: AsyncRead + Unpin>(
        source: &mut R,
        declared_len: Option<u64>,
        maximum: usize,
    ) -> io::Result<Vec<u8>> {
        if let Some(len) = declared_len
            && len > maximum as u64
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "The answer is too large.",
            ));
        }
        let mut out = Vec::new();
        let mut buf = [0u8; Self::CHUNK_SIZE];
        loop {
            let n = source.read(&mut buf).await?;
            if n == 0 {
                break;
            }
            if out.len().saturating_add(n) > maximum {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "The answer is too large.",
                ));
            }
            out.extend_from_slice(&buf[..n]);
        }
        Ok(out)
    }

    /// Reads an entire UTF-8 string from `source` bounded by `maximum` bytes.
    pub async fn read_string_async<R: AsyncRead + Unpin>(
        source: &mut R,
        declared_len: Option<u64>,
        maximum: usize,
    ) -> io::Result<String> {
        let bytes = Self::read_all_bytes_with_len_async(source, declared_len, maximum).await?;
        String::from_utf8(bytes).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
    }

    /// Reads an HTTP response body as UTF-8 text, refusing payloads larger than `maximum` bytes
    /// (both via declared `Content-Length` and while streaming chunks).
    pub async fn read_response_string_async(
        mut response: reqwest::Response,
        maximum: usize,
    ) -> io::Result<String> {
        if let Some(len) = response.content_length()
            && len > maximum as u64
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "The answer is too large.",
            ));
        }
        let mut out = Vec::new();
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|e| io::Error::other(e.to_string()))?
        {
            if out.len().saturating_add(chunk.len()) > maximum {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "The answer is too large.",
                ));
            }
            out.extend_from_slice(&chunk);
        }
        String::from_utf8(out).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
    }
}

/// Reads lines like an async line reader, returning an error as soon as a line exceeds
/// `max_chars` instead of buffering unbounded memory. Trailing `\r\n` / `\n` is stripped and
/// unread bytes remain buffered for subsequent lines.
pub struct BoundedLineReader<R> {
    reader: R,
    max_chars: usize,
    buf: [u8; 4096],
    pos: usize,
    len: usize,
}

impl<R: AsyncRead + Unpin> BoundedLineReader<R> {
    pub fn new(reader: R, max_chars: usize) -> Self {
        Self {
            reader,
            max_chars,
            buf: [0u8; 4096],
            pos: 0,
            len: 0,
        }
    }

    /// Reads the next line without its line ending, or `Ok(None)` at EOF.
    pub async fn read_line_async(&mut self) -> io::Result<Option<String>> {
        let mut raw_line = Vec::new();
        // Bound raw bytes as well so invalid/non-newline streams cannot allocate unboundedly.
        let hard_byte_cap = self.max_chars.saturating_mul(4).saturating_add(2);

        loop {
            if self.pos == self.len {
                self.pos = 0;
                self.len = self.reader.read(&mut self.buf).await?;
                if self.len == 0 {
                    if raw_line.is_empty() {
                        return Ok(None);
                    }
                    return Self::finish_line(raw_line, self.max_chars).map(Some);
                }
            }

            let slice = &self.buf[self.pos..self.len];
            let newline = slice.iter().position(|&b| b == b'\n');
            let end = newline.unwrap_or(slice.len());
            if raw_line.len().saturating_add(end) > hard_byte_cap {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "A line is too long.",
                ));
            }
            raw_line.extend_from_slice(&slice[..end]);
            self.pos += if newline.is_some() { end + 1 } else { end };

            if newline.is_some() {
                return Self::finish_line(raw_line, self.max_chars).map(Some);
            }

            // Early check on valid UTF-8 prefix or pure ASCII so oversize lines abort promptly.
            let check_len = raw_line.strip_suffix(b"\r").unwrap_or(&raw_line).len();
            if raw_line.is_ascii() && check_len > self.max_chars {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "A line is too long.",
                ));
            }
        }
    }

    fn finish_line(mut raw_line: Vec<u8>, max_chars: usize) -> io::Result<String> {
        if raw_line.last() == Some(&b'\r') {
            raw_line.pop();
        }
        let s = String::from_utf8(raw_line)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        if s.encode_utf16().count() > max_chars {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "A line is too long.",
            ));
        }
        Ok(s)
    }
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;
    use std::pin::Pin;
    use std::task::{Context, Poll};

    use tokio::io::{AsyncReadExt, AsyncWriteExt, ReadBuf};

    use super::*;

    struct ChunkedReader {
        data: Vec<u8>,
        pos: usize,
        chunk_size: usize,
    }

    impl ChunkedReader {
        fn new(len: usize, chunk_size: usize) -> Self {
            Self {
                data: vec![0x41u8; len],
                pos: 0,
                chunk_size,
            }
        }
    }

    impl AsyncRead for ChunkedReader {
        fn poll_read(
            mut self: Pin<&mut Self>,
            _cx: &mut Context<'_>,
            buf: &mut ReadBuf<'_>,
        ) -> Poll<io::Result<()>> {
            if self.pos >= self.data.len() {
                return Poll::Ready(Ok(()));
            }
            let take = (self.data.len() - self.pos)
                .min(self.chunk_size)
                .min(buf.remaining());
            buf.put_slice(&self.data[self.pos..self.pos + take]);
            self.pos += take;
            Poll::Ready(Ok(()))
        }
    }

    #[tokio::test]
    async fn stream_with_no_declared_length_is_capped_while_reading() {
        let mut src = ChunkedReader::new(1024, 17);
        let err = BoundedIo::read_all_bytes_async(&mut src, 100)
            .await
            .unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::InvalidData);
    }

    #[tokio::test]
    async fn declared_oversize_is_rejected_before_reading() {
        let mut src = Cursor::new(vec![0u8; 101]);
        let err = BoundedIo::read_all_bytes_seek_async(&mut src, 100)
            .await
            .unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::InvalidData);
        // Cursor was rewound to start and nothing was consumed past limit.
        let mut one = [0u8; 1];
        assert_eq!(
            tokio::io::AsyncReadExt::read(&mut src, &mut one)
                .await
                .unwrap(),
            1
        );
    }

    #[tokio::test]
    async fn bounded_stream_is_read_completely() {
        let mut src = ChunkedReader::new(100, 13);
        let bytes = BoundedIo::read_all_bytes_async(&mut src, 100).await.unwrap();
        assert_eq!(bytes.len(), 100);
    }

    #[tokio::test]
    async fn http_response_string_reading_enforces_byte_limit() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();

        let server = tokio::spawn(async move {
            for _ in 0..3 {
                let (mut sock, _) = listener.accept().await.unwrap();
                let mut req = [0u8; 1024];
                let _ = sock.read(&mut req).await;
                let path = std::str::from_utf8(&req).unwrap_or("");
                if path.contains("GET /ok ") {
                    let _ = sock
                        .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\nConnection: close\r\n\r\nhello")
                        .await;
                } else if path.contains("GET /big ") {
                    let _ = sock
                        .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 6\r\nConnection: close\r\n\r\nhello!")
                        .await;
                } else {
                    let body = "x".repeat(64);
                    let hdr = format!(
                        "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n{:x}\r\n{body}\r\n0\r\n\r\n",
                        body.len()
                    );
                    let _ = sock.write_all(hdr.as_bytes()).await;
                }
            }
        });

        crate::ensure_rustls_provider();
        let client = reqwest::Client::new();
        let ok_resp = client.get(format!("http://{addr}/ok")).send().await.unwrap();
        assert_eq!(
            BoundedIo::read_response_string_async(ok_resp, 5).await.unwrap(),
            "hello"
        );

        let big_resp = client.get(format!("http://{addr}/big")).send().await.unwrap();
        assert!(BoundedIo::read_response_string_async(big_resp, 5).await.is_err());

        let chunked_resp = client
            .get(format!("http://{addr}/chunked"))
            .send()
            .await
            .unwrap();
        assert!(BoundedIo::read_response_string_async(chunked_resp, 32).await.is_err());

        server.await.unwrap();
    }

    #[tokio::test]
    async fn bounded_line_reader_reads_lines_strips_crlf_and_rejects_oversize_lines() {
        let src = Cursor::new(b"first\r\nsecond\n\nlast".to_vec());
        let mut reader = BoundedLineReader::new(src, 10);
        assert_eq!(reader.read_line_async().await.unwrap().as_deref(), Some("first"));
        assert_eq!(reader.read_line_async().await.unwrap().as_deref(), Some("second"));
        assert_eq!(reader.read_line_async().await.unwrap().as_deref(), Some(""));
        assert_eq!(reader.read_line_async().await.unwrap().as_deref(), Some("last"));
        assert!(reader.read_line_async().await.unwrap().is_none());

        let huge = Cursor::new(format!("{}\n", "a".repeat(11)).into_bytes());
        let mut capped = BoundedLineReader::new(huge, 10);
        assert_eq!(
            capped.read_line_async().await.unwrap_err().kind(),
            io::ErrorKind::InvalidData
        );
    }
}

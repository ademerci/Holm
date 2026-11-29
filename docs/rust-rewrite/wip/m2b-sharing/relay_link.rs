use std::net::{IpAddr, SocketAddr};
use std::time::Duration;

use rand::RngExt;
use socket2::SockRef;
use thiserror::Error;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

use crate::diag::Diag;

use super::CancelToken;
use super::crypto::hex_lower;

#[derive(Debug, Error)]
pub enum RelayError {
    #[error("relay token must be 32 bytes")]
    InvalidTokenLength,
    #[error("the relay's address couldn't be found: {0}")]
    DnsFailed(std::io::Error),
    #[error("the relay couldn't be reached")]
    Unreachable,
    #[error("the relay said: {0}")]
    Rejected(String),
    #[error("the relay closed the connection")]
    Closed,
    #[error("the relay sent something unexpected")]
    UnexpectedReply,
    #[error("operation cancelled")]
    Cancelled,
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
}

/// Pairs two Holm instances over a magic-wormhole transit relay.
pub struct RelayLink;

impl RelayLink {
    pub const DEFAULT_HOST: &'static str = "transit.magic-wormhole.io";
    pub const DEFAULT_PORT: u16 = 4001;
    pub const DEFAULT_ADDRESS_PATIENCE: Duration = Duration::from_secs(5);
    pub const DEFAULT_RETRY_DELAY: Duration = Duration::from_secs(3);
    pub const MAX_REPLY_BYTES: usize = 200;

    pub async fn connect(
        host: &str,
        port: u16,
        token: &[u8],
        cancel: &CancelToken,
    ) -> Result<TcpStream, RelayError> {
        Self::connect_with_patience(host, port, token, Self::DEFAULT_ADDRESS_PATIENCE, cancel).await
    }

    pub async fn connect_with_patience(
        host: &str,
        port: u16,
        token: &[u8],
        address_patience: Duration,
        cancel: &CancelToken,
    ) -> Result<TcpStream, RelayError> {
        if token.len() != 32 {
            return Err(RelayError::InvalidTokenLength);
        }
        if cancel.is_cancelled() {
            return Err(RelayError::Cancelled);
        }

        let mut stream = Self::reach(host, port, address_patience, cancel).await?;
        let _ = stream.set_nodelay(true);
        let _ = SockRef::from(&stream).set_keepalive(true);

        let mut side_bytes = [0u8; 8];
        rand::rng().fill_bytes(&mut side_bytes);
        let side = hex_lower(&side_bytes);
        let handshake = format!("please relay {} for side {}\n", hex_lower(token), side);

        tokio::select! {
            _ = cancel.cancelled() => return Err(RelayError::Cancelled),
            res = async {
                stream.write_all(handshake.as_bytes()).await?;
                stream.flush().await?;
                Ok::<(), std::io::Error>(())
            } => res?,
        }

        let reply = Self::read_line_unbuffered(&mut stream, cancel).await?;
        if reply != "ok" {
            return Err(RelayError::Rejected(reply));
        }
        Ok(stream)
    }

    async fn reach(
        host: &str,
        port: u16,
        address_patience: Duration,
        cancel: &CancelToken,
    ) -> Result<TcpStream, RelayError> {
        let mut addrs: Vec<SocketAddr> = if let Ok(ip) = host.parse::<IpAddr>() {
            vec![SocketAddr::new(ip, port)]
        } else {
            tokio::select! {
                _ = cancel.cancelled() => return Err(RelayError::Cancelled),
                res = tokio::net::lookup_host((host, port)) => {
                    res.map_err(RelayError::DnsFailed)?.collect()
                }
            }
        };

        // Sort IPv4 addresses before IPv6 (preserving relative order).
        addrs.sort_by_key(|a| if a.is_ipv4() { 0u8 } else { 1u8 });

        let mut last_err: Option<std::io::Error> = None;
        for addr in addrs {
            if cancel.is_cancelled() {
                return Err(RelayError::Cancelled);
            }
            tokio::select! {
                _ = cancel.cancelled() => return Err(RelayError::Cancelled),
                res = tokio::time::timeout(address_patience, TcpStream::connect(addr)) => {
                    match res {
                        Ok(Ok(stream)) => return Ok(stream),
                        Ok(Err(e)) => last_err = Some(e),
                        Err(_) => last_err = Some(std::io::Error::new(std::io::ErrorKind::TimedOut, "connect timed out")),
                    }
                }
            }
        }
        if let Some(err) = last_err {
            Err(RelayError::Io(err))
        } else {
            Err(RelayError::Unreachable)
        }
    }

    /// Reads 1 byte at a time directly from `stream` (no `BufReader`) so post-`ok\n` bytes stay untouched.
    async fn read_line_unbuffered(
        stream: &mut TcpStream,
        cancel: &CancelToken,
    ) -> Result<String, RelayError> {
        let mut line = Vec::with_capacity(16);
        let mut one = [0u8; 1];
        while line.len() < Self::MAX_REPLY_BYTES {
            let n = tokio::select! {
                _ = cancel.cancelled() => return Err(RelayError::Cancelled),
                res = stream.read(&mut one) => res?,
            };
            if n == 0 {
                return Err(RelayError::Closed);
            }
            if one[0] == b'\n' {
                return Ok(String::from_utf8_lossy(&line).into_owned());
            }
            line.push(one[0]);
        }
        Err(RelayError::UnexpectedReply)
    }

    pub async fn connect_with_retry(
        host: &str,
        port: u16,
        token: &[u8],
        patience: Duration,
        retry_delay: Duration,
        cancel: &CancelToken,
    ) -> Result<TcpStream, RelayError> {
        if token.len() != 32 {
            return Err(RelayError::InvalidTokenLength);
        }
        let deadline = tokio::time::Instant::now() + patience;
        loop {
            if cancel.is_cancelled() {
                return Err(RelayError::Cancelled);
            }
            let now = tokio::time::Instant::now();
            if now >= deadline {
                return Err(RelayError::Unreachable);
            }
            let remaining = deadline - now;
            let attempt_cancel = cancel.child_token();
            let attempt_fut = Self::connect(host, port, token, &attempt_cancel);
            let res = tokio::select! {
                _ = cancel.cancelled() => {
                    attempt_cancel.cancel();
                    return Err(RelayError::Cancelled);
                }
                _ = tokio::time::sleep(remaining) => {
                    attempt_cancel.cancel();
                    return Err(RelayError::Unreachable);
                }
                res = attempt_fut => res,
            };

            match res {
                Ok(stream) => return Ok(stream),
                Err(RelayError::Cancelled) => return Err(RelayError::Cancelled),
                Err(e @ (RelayError::Io(_) | RelayError::Closed | RelayError::Unreachable | RelayError::DnsFailed(_))) => {
                    let now2 = tokio::time::Instant::now();
                    if now2 >= deadline {
                        return Err(e);
                    }
                    Diag::log(&format!("Relay connection lost, retrying: {e}"));
                    let wait = retry_delay.min(deadline - now2);
                    tokio::select! {
                        _ = cancel.cancelled() => return Err(RelayError::Cancelled),
                        _ = tokio::time::sleep(wait) => {}
                    }
                }
                Err(e) => return Err(e),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::net::TcpListener;

    #[tokio::test]
    async fn handshake_does_not_overread_post_ok_bytes() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let token = [0xABu8; 32];
        let expected_prefix = format!("please relay {} for side ", hex_lower(&token));

        let srv = tokio::spawn(async move {
            let (mut sock, _) = listener.accept().await.unwrap();
            let mut buf = [0u8; 256];
            let mut filled = 0;
            while !buf[..filled].contains(&b'\n') {
                let n = sock.read(&mut buf[filled..]).await.unwrap();
                assert!(n > 0);
                filled += n;
            }
            let line = std::str::from_utf8(&buf[..filled]).unwrap();
            assert!(line.starts_with(&expected_prefix));
            assert!(line.ends_with('\n'));
            let side = line.trim_end_matches('\n').rsplit(' ').next().unwrap();
            assert_eq!(side.len(), 16);
            assert!(side.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')));

            // Send "ok\n" AND immediate peer payload in the same write!
            sock.write_all(b"ok\nPEERDATA").await.unwrap();
            sock.flush().await.unwrap();
            sock
        });

        let cancel = CancelToken::new();
        let mut client = RelayLink::connect("127.0.0.1", addr.port(), &token, &cancel)
            .await
            .unwrap();
        let mut rest = [0u8; 8];
        client.read_exact(&mut rest).await.unwrap();
        assert_eq!(&rest, b"PEERDATA");
        let _ = srv.await.unwrap();
    }

    #[tokio::test]
    async fn rejects_bad_token_error_reply_eof_and_long_line() {
        let cancel = CancelToken::new();
        assert!(matches!(
            RelayLink::connect("127.0.0.1", 1, &[0u8; 31], &cancel).await,
            Err(RelayError::InvalidTokenLength)
        ));

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            // 1. Error reply
            let (mut s1, _) = listener.accept().await.unwrap();
            let _ = s1.read(&mut [0u8; 256]).await;
            s1.write_all(b"error overloaded\n").await.unwrap();
            // 2. Immediate EOF
            let (mut s2, _) = listener.accept().await.unwrap();
            let _ = s2.read(&mut [0u8; 256]).await;
            drop(s2);
            // 3. >= 200 bytes without newline
            let (mut s3, _) = listener.accept().await.unwrap();
            let _ = s3.read(&mut [0u8; 256]).await;
            s3.write_all(&[b'x'; 205]).await.unwrap();
        });

        let tok = [0x11u8; 32];
        assert!(matches!(
            RelayLink::connect("127.0.0.1", port, &tok, &cancel).await,
            Err(RelayError::Rejected(msg)) if msg == "error overloaded"
        ));
        assert!(matches!(
            RelayLink::connect("127.0.0.1", port, &tok, &cancel).await,
            Err(RelayError::Closed)
        ));
        assert!(matches!(
            RelayLink::connect("127.0.0.1", port, &tok, &cancel).await,
            Err(RelayError::UnexpectedReply)
        ));
    }

    #[tokio::test]
    async fn connect_with_retry_recovers_after_refused_attempts() {
        // Reserve a free port, drop listener, then rebind after 150ms
        let temp = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = temp.local_addr().unwrap();
        drop(temp);

        let token = [0x22u8; 32];
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(120)).await;
            let listener = TcpListener::bind(addr).await.unwrap();
            let (mut s, _) = listener.accept().await.unwrap();
            let _ = s.read(&mut [0u8; 256]).await;
            s.write_all(b"ok\n").await.unwrap();
        });

        let cancel = CancelToken::new();
        let stream = RelayLink::connect_with_retry(
            "127.0.0.1",
            addr.port(),
            &token,
            Duration::from_secs(3),
            Duration::from_millis(50),
            &cancel,
        )
        .await
        .unwrap();
        drop(stream);
    }
}

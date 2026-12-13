use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use aws_lc_rs::aead::{AES_256_GCM, Aad, LessSafeKey, Nonce, UnboundKey};
use thiserror::Error;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, ReadHalf, WriteHalf};
use tokio::sync::Mutex;

#[derive(Debug, Error)]
pub enum ChannelError {
    #[error("key must be 32 bytes")]
    InvalidKeyLength,
    #[error("frame too large")]
    FrameTooLarge,
    #[error("bad frame length")]
    BadFrameLength,
    #[error("channel is closed")]
    Closed,
    #[error("unexpected end of stream")]
    UnexpectedEof,
    #[error("authentication failed")]
    AuthenticationFailed,
    #[error("counter overflow")]
    CounterOverflow,
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
}

/// Set once a direction can no longer be trusted; every later call on it fails.
#[derive(Default)]
struct Broken {
    send: AtomicBool,
    receive: AtomicBool,
}

struct SendState {
    writer: Box<dyn AsyncWrite + Unpin + Send>,
    counter: u64,
    closed: bool,
}

struct RecvState {
    reader: Box<dyn AsyncRead + Unpin + Send>,
    counter: u64,
    buffered_receive: Option<Vec<u8>>,
}

/// Independent receive half of a [`SecureChannel`], safe to spawn onto a background task.
pub struct RecvHalf {
    aes: Arc<LessSafeKey>,
    recv_dir: u32,
    broken: Arc<Broken>,
    state: Mutex<RecvState>,
}

impl RecvHalf {
    /// Reads and decrypts the next frame from the stream, returning any pre-buffered frame first.
    pub async fn receive(&self) -> Result<Vec<u8>, ChannelError> {
        let mut guard = self.state.lock().await;
        self.receive_unlocked(&mut guard).await
    }

    /// Reads one frame now and keeps it buffered for the next [`Self::receive`] call.
    pub async fn receive_and_buffer(&self) -> Result<Vec<u8>, ChannelError> {
        let mut guard = self.state.lock().await;
        if let Some(ref buffered) = guard.buffered_receive {
            return Ok(buffered.clone());
        }
        let frame = self.receive_unlocked(&mut guard).await?;
        guard.buffered_receive = Some(frame.clone());
        Ok(frame)
    }

    async fn receive_unlocked(&self, guard: &mut RecvState) -> Result<Vec<u8>, ChannelError> {
        if self.broken.receive.load(Ordering::Acquire) {
            return Err(ChannelError::Closed);
        }
        if let Some(buffered) = guard.buffered_receive.take() {
            return Ok(buffered);
        }
        if guard.counter >= SecureChannel::MAX_FRAME_COUNTER {
            self.broken.receive.store(true, Ordering::Release);
            self.broken.send.store(true, Ordering::Release);
            return Err(ChannelError::CounterOverflow);
        }
        let result = Self::receive_from_stream(&self.aes, self.recv_dir, guard).await;
        match result {
            Ok(_) => {}
            Err(ChannelError::BadFrameLength | ChannelError::AuthenticationFailed) => {
                // Framing corruption or authentication failure closes both directions permanently.
                self.broken.receive.store(true, Ordering::Release);
                self.broken.send.store(true, Ordering::Release);
            }
            // A partial read can desynchronize framing on the receive side.
            Err(_) => self.broken.receive.store(true, Ordering::Release),
        }
        result
    }

    async fn receive_from_stream(
        aes: &LessSafeKey,
        recv_dir: u32,
        guard: &mut RecvState,
    ) -> Result<Vec<u8>, ChannelError> {
        let mut header = [0u8; 4];
        match guard.reader.read_exact(&mut header).await {
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => {
                return Err(ChannelError::UnexpectedEof);
            }
            Err(e) => return Err(ChannelError::Io(e)),
        }
        let length = i32::from_be_bytes(header);
        if length < SecureChannel::TAG_SIZE as i32
            || length > (SecureChannel::MAX_PLAINTEXT + SecureChannel::TAG_SIZE) as i32
        {
            return Err(ChannelError::BadFrameLength);
        }
        let len_usize = length as usize;
        let mut data = vec![0u8; len_usize];
        match guard.reader.read_exact(&mut data).await {
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => {
                return Err(ChannelError::UnexpectedEof);
            }
            Err(e) => return Err(ChannelError::Io(e)),
        }

        let counter = guard.counter;
        guard.counter = counter.checked_add(1).ok_or(ChannelError::CounterOverflow)?;

        let pt_len = len_usize - SecureChannel::TAG_SIZE;
        let (ct_buf, tag_slice) = data.split_at_mut(pt_len);
        let nonce = Nonce::assume_unique_for_key(make_nonce(recv_dir, counter));
        aes.open_in_place_separate_tag(nonce, Aad::empty(), tag_slice, ct_buf)
            .map_err(|_| ChannelError::AuthenticationFailed)?;
        data.truncate(pt_len);
        Ok(data)
    }
}

/// Length-prefixed AES-256-GCM frames over any async stream with directional counters.
pub struct SecureChannel {
    aes: Arc<LessSafeKey>,
    broken: Arc<Broken>,
    send: Mutex<SendState>,
    recv: Arc<RecvHalf>,
    send_dir: u32,
    verification_code: Option<String>,
    is_authenticated: bool,
}

impl SecureChannel {
    pub const MAX_PLAINTEXT: usize = 1 << 20;
    /// Hard cap well below AES-GCM's 2^64 counter limit to guarantee nonces can never wrap.
    pub const MAX_FRAME_COUNTER: u64 = 1 << 48;
    pub const TAG_SIZE: usize = 16;

    pub fn new<S>(
        stream: S,
        key: &[u8],
        initiator: bool,
        verification_code: Option<String>,
        authenticated: bool,
    ) -> Result<Self, ChannelError>
    where
        S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
    {
        if key.len() != 32 {
            return Err(ChannelError::InvalidKeyLength);
        }
        let unbound =
            UnboundKey::new(&AES_256_GCM, key).map_err(|_| ChannelError::InvalidKeyLength)?;
        let aes = Arc::new(LessSafeKey::new(unbound));
        let (read_half, write_half): (ReadHalf<S>, WriteHalf<S>) = tokio::io::split(stream);
        let (send_dir, recv_dir) = if initiator { (1u32, 2u32) } else { (2u32, 1u32) };
        let broken = Arc::new(Broken::default());

        Ok(Self {
            aes: Arc::clone(&aes),
            broken: Arc::clone(&broken),
            send: Mutex::new(SendState {
                writer: Box::new(write_half),
                counter: 0,
                closed: false,
            }),
            recv: Arc::new(RecvHalf {
                aes,
                recv_dir,
                broken,
                state: Mutex::new(RecvState {
                    reader: Box::new(read_half),
                    counter: 0,
                    buffered_receive: None,
                }),
            }),
            send_dir,
            verification_code,
            is_authenticated: authenticated,
        })
    }

    pub fn verification_code(&self) -> Option<&str> {
        self.verification_code.as_deref()
    }

    pub fn is_authenticated(&self) -> bool {
        self.is_authenticated
    }

    pub fn recv_half(&self) -> Arc<RecvHalf> {
        Arc::clone(&self.recv)
    }

    /// Serializes counter allocation, AES-256-GCM encryption, and socket write (`HOLM-SEC-031`).
    pub async fn send(&self, plaintext: &[u8]) -> Result<(), ChannelError> {
        if plaintext.len() > Self::MAX_PLAINTEXT {
            return Err(ChannelError::FrameTooLarge);
        }
        let mut guard = self.send.lock().await;
        if guard.closed || self.broken.send.load(Ordering::Acquire) {
            return Err(ChannelError::Closed);
        }
        if guard.counter >= Self::MAX_FRAME_COUNTER {
            self.broken.send.store(true, Ordering::Release);
            return Err(ChannelError::CounterOverflow);
        }
        let counter = guard.counter;
        guard.counter = counter + 1;
        let result = self.send_frame(&mut guard, counter, plaintext).await;
        if result.is_err() {
            self.broken.send.store(true, Ordering::Release);
        }
        result
    }

    async fn send_frame(
        &self,
        guard: &mut SendState,
        counter: u64,
        plaintext: &[u8],
    ) -> Result<(), ChannelError> {

        let payload_len = plaintext.len() + Self::TAG_SIZE;
        let mut frame = vec![0u8; 4 + payload_len];
        frame[..4].copy_from_slice(&(payload_len as i32).to_be_bytes());
        frame[4..4 + plaintext.len()].copy_from_slice(plaintext);

        let nonce = Nonce::assume_unique_for_key(make_nonce(self.send_dir, counter));
        let tag = self
            .aes
            .seal_in_place_separate_tag(
                nonce,
                Aad::empty(),
                &mut frame[4..4 + plaintext.len()],
            )
            .map_err(|_| ChannelError::AuthenticationFailed)?;
        frame[4 + plaintext.len()..].copy_from_slice(tag.as_ref());

        guard.writer.write_all(&frame).await?;
        guard.writer.flush().await?;
        Ok(())
    }

    pub async fn receive(&self) -> Result<Vec<u8>, ChannelError> {
        self.recv.receive().await
    }

    /// Reads one frame now and buffers it so the next [`Self::receive`] receives the exact same frame.
    pub async fn receive_and_buffer(&self) -> Result<Vec<u8>, ChannelError> {
        self.recv.receive_and_buffer().await
    }

    pub async fn close(&self) {
        let mut guard = self.send.lock().await;
        if !guard.closed {
            guard.closed = true;
            let _ = guard.writer.shutdown().await;
        }
    }
}

fn make_nonce(direction: u32, counter: u64) -> [u8; 12] {
    let mut nonce = [0u8; 12];
    nonce[..4].copy_from_slice(&direction.to_be_bytes());
    nonce[4..].copy_from_slice(&counter.to_be_bytes());
    nonce
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::duplex;

    #[tokio::test]
    async fn bidirectional_and_empty_and_max_frame() {
        let (a_stream, b_stream) = duplex(2 * 1024 * 1024);
        let key = [0x42u8; 32];
        let a = SecureChannel::new(a_stream, &key, true, None, true).unwrap();
        let b = SecureChannel::new(b_stream, &key, false, None, true).unwrap();

        a.send(b"").await.unwrap();
        assert_eq!(b.receive().await.unwrap(), b"");

        b.send(b"hello back").await.unwrap();
        assert_eq!(a.receive().await.unwrap(), b"hello back");

        let max_pt = vec![0xABu8; SecureChannel::MAX_PLAINTEXT];
        a.send(&max_pt).await.unwrap();
        assert_eq!(b.receive().await.unwrap(), max_pt);

        let too_big = vec![0u8; SecureChannel::MAX_PLAINTEXT + 1];
        assert!(matches!(a.send(&too_big).await, Err(ChannelError::FrameTooLarge)));
    }

    #[tokio::test]
    async fn tamper_wrong_key_reflection_replay_and_huge_len_rejected() {
        // Wrong key
        let (a_stream, b_stream) = duplex(4096);
        let a = SecureChannel::new(a_stream, &[1u8; 32], true, None, true).unwrap();
        let b = SecureChannel::new(b_stream, &[2u8; 32], false, None, true).unwrap();
        a.send(b"secret").await.unwrap();
        assert!(matches!(
            b.receive().await,
            Err(ChannelError::AuthenticationFailed)
        ));

        // Reflection attack (both initiator = true)
        let (a_stream, b_stream) = duplex(4096);
        let key = [3u8; 32];
        let a = SecureChannel::new(a_stream, &key, true, None, true).unwrap();
        let b = SecureChannel::new(b_stream, &key, true, None, true).unwrap();
        a.send(b"reflect").await.unwrap();
        assert!(matches!(
            b.receive().await,
            Err(ChannelError::AuthenticationFailed)
        ));

        // Huge length prefix rejected before allocation
        let (mut raw_w, raw_r) = duplex(4096);
        let ch = SecureChannel::new(raw_r, &key, false, None, true).unwrap();
        raw_w.write_all(&0x7FFF_FFFFi32.to_be_bytes()).await.unwrap();
        assert!(matches!(
            ch.receive().await,
            Err(ChannelError::BadFrameLength)
        ));

        // Length < TAG_SIZE rejected
        let (mut raw_w2, raw_r2) = duplex(4096);
        let ch2 = SecureChannel::new(raw_r2, &key, false, None, true).unwrap();
        raw_w2.write_all(&15i32.to_be_bytes()).await.unwrap();
        assert!(matches!(
            ch2.receive().await,
            Err(ChannelError::BadFrameLength)
        ));

        // Bit-flip in ciphertext/tag rejected
        let (mut raw_w3, raw_r3) = duplex(4096);
        let (cap_w, mut cap_r) = duplex(4096);
        let sender = SecureChannel::new(cap_w, &key, true, None, true).unwrap();
        sender.send(b"hello world").await.unwrap();
        let mut frame = vec![0u8; 4 + 11 + SecureChannel::TAG_SIZE];
        cap_r.read_exact(&mut frame).await.unwrap();
        let mut tampered = frame.clone();
        tampered[8] ^= 0x01;
        raw_w3.write_all(&tampered).await.unwrap();
        let ch3 = SecureChannel::new(raw_r3, &key, false, None, true).unwrap();
        assert!(matches!(
            ch3.receive().await,
            Err(ChannelError::AuthenticationFailed)
        ));
        // Fail-closed: both receive and send refuse further operations.
        assert!(matches!(ch3.receive().await, Err(ChannelError::Closed)));
        assert!(matches!(ch3.send(b"x").await, Err(ChannelError::Closed)));

        // Frame replay rejected: sending the exact same captured frame twice
        let (mut raw_w4, raw_r4) = duplex(4096);
        raw_w4.write_all(&frame).await.unwrap();
        raw_w4.write_all(&frame).await.unwrap();
        let ch4 = SecureChannel::new(raw_r4, &key, false, None, true).unwrap();
        assert_eq!(ch4.receive().await.unwrap(), b"hello world");
        assert!(matches!(
            ch4.receive().await,
            Err(ChannelError::AuthenticationFailed)
        ));
    }

    #[tokio::test]
    async fn secure_channel_fails_closed_after_tamper_and_serializes_concurrent_receives() {
        let key = [0x37u8; 32];
        let (wire_w, mut wire_r) = duplex(4096);
        let sender = SecureChannel::new(wire_w, &key, true, None, true).unwrap();
        sender.send(b"hello").await.unwrap();
        let mut tampered = vec![0u8; 4 + 5 + SecureChannel::TAG_SIZE];
        wire_r.read_exact(&mut tampered).await.unwrap();
        *tampered.last_mut().unwrap() ^= 0xFF;

        let (mut raw_w, raw_r) = duplex(4096);
        raw_w.write_all(&tampered).await.unwrap();
        let r = SecureChannel::new(raw_r, &key, false, None, true).unwrap();
        assert!(matches!(r.receive().await, Err(ChannelError::AuthenticationFailed)));
        assert!(matches!(r.receive().await, Err(ChannelError::Closed)));
        assert!(matches!(r.receive_and_buffer().await, Err(ChannelError::Closed)));
        assert!(matches!(r.send(b"x").await, Err(ChannelError::Closed)));

        // A stream that ends mid-frame closes the receive side only.
        let (mut eof_w, eof_r) = duplex(4096);
        eof_w.write_all(&tampered[..6]).await.unwrap();
        drop(eof_w);
        let eof = SecureChannel::new(eof_r, &key, false, None, true).unwrap();
        assert!(matches!(eof.receive().await, Err(ChannelError::UnexpectedEof)));
        assert!(matches!(eof.receive().await, Err(ChannelError::Closed)));

        // Concurrent receives serialize cleanly without corrupting the nonce counter.
        let (a_stream, b_stream) = duplex(64 * 1024);
        let a = SecureChannel::new(a_stream, &key, true, None, true).unwrap();
        let b = Arc::new(SecureChannel::new(b_stream, &key, false, None, true).unwrap());
        let rx: Vec<_> = (0..16)
            .map(|_| {
                let b = Arc::clone(&b);
                tokio::spawn(async move { b.receive().await.unwrap() })
            })
            .collect();
        for i in 0..16 {
            a.send(format!("m{i}").as_bytes()).await.unwrap();
        }
        let mut results = Vec::new();
        for task in rx {
            results.push(String::from_utf8(task.await.unwrap()).unwrap());
        }
        results.sort();
        let mut expected: Vec<String> = (0..16).map(|i| format!("m{i}")).collect();
        expected.sort();
        assert_eq!(results, expected);
    }

    #[tokio::test]
    async fn frame_counter_cap_closes_the_channel_before_a_nonce_can_wrap() {
        let key = [0x55u8; 32];
        let (a_stream, b_stream) = duplex(4096);
        let a = SecureChannel::new(a_stream, &key, true, None, true).unwrap();
        let b = SecureChannel::new(b_stream, &key, false, None, true).unwrap();
        a.send.lock().await.counter = SecureChannel::MAX_FRAME_COUNTER;
        assert!(matches!(a.send(b"x").await, Err(ChannelError::CounterOverflow)));
        assert!(matches!(a.send(b"x").await, Err(ChannelError::Closed)));

        b.recv.state.lock().await.counter = SecureChannel::MAX_FRAME_COUNTER;
        assert!(matches!(b.receive().await, Err(ChannelError::CounterOverflow)));
        assert!(matches!(b.receive().await, Err(ChannelError::Closed)));
        assert!(matches!(b.send(b"x").await, Err(ChannelError::Closed)));
    }

    #[tokio::test]
    async fn concurrent_64_sends_preserve_counter_order() {
        let (a_stream, b_stream) = duplex(1024 * 1024);
        let key = [0x99u8; 32];
        let a = Arc::new(SecureChannel::new(a_stream, &key, true, None, true).unwrap());
        let b = Arc::new(SecureChannel::new(b_stream, &key, false, None, true).unwrap());

        let mut handles = Vec::new();
        for i in 0..64u32 {
            let a_cl = Arc::clone(&a);
            handles.push(tokio::spawn(async move {
                a_cl.send(&i.to_be_bytes()).await.unwrap();
            }));
        }
        let recv_handle = tokio::spawn(async move {
            let mut got = Vec::new();
            for _ in 0..64 {
                let msg = b.receive().await.unwrap();
                got.push(u32::from_be_bytes(msg.try_into().unwrap()));
            }
            got
        });

        for h in handles {
            h.await.unwrap();
        }
        let mut received = recv_handle.await.unwrap();
        received.sort_unstable();
        let expected: Vec<u32> = (0..64).collect();
        assert_eq!(received, expected);
    }

    #[tokio::test]
    async fn receive_and_buffer_hands_same_frame_to_subsequent_receive() {
        let (a_stream, b_stream) = duplex(4096);
        let key = [0x21u8; 32];
        let a = SecureChannel::new(a_stream, &key, true, None, true).unwrap();
        let b = SecureChannel::new(b_stream, &key, false, None, true).unwrap();

        a.send(b"offer-frame").await.unwrap();
        a.send(b"next-frame").await.unwrap();

        assert_eq!(b.receive_and_buffer().await.unwrap(), b"offer-frame");
        assert_eq!(b.receive_and_buffer().await.unwrap(), b"offer-frame");
        assert_eq!(b.receive().await.unwrap(), b"offer-frame");
        assert_eq!(b.receive().await.unwrap(), b"next-frame");
    }
}

//! Opaque-box Tier 2 (boundary / corner / negative) E2E test suite for Features #10–#15.
//!
//! Covers:
//! - Feature #10 (`T2-10-01`..`T2-10-08`): `ShareCode`, `RelayLink`, `SecureChannel` boundaries
//! - Feature #11 (`T2-11-01`..`T2-11-09`): `NearbyService`, `FileTransfer`, `ScreenStream` boundaries
//! - Feature #12 (`T2-12-01`..`T2-12-10`): `Friends`, `FriendInvite`, `Chat`, `WaveLimit` boundaries
//! - Feature #13 (`T2-13-01`..`T2-13-09`): `PhoneShare` HTTP/quota/IP-pinning/DoS boundaries
//! - Feature #14 (`T2-14-01`..`T2-14-08`): `AccountVault`, `FirebaseClient`, `AccountService`, `UnixIdentityPlatform`, `AccountSync` boundaries
//! - Feature #15 (`T2-15-01`..`T2-15-09`): `holm-gif` hardened inspector/decoder/cache/search boundaries

use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, SocketAddrV4};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use holm_core::account::{
    AccountCallbacks, AccountFile, AccountKeys, AccountService, AccountVault, FirebaseClient,
    FriendsPayload, FriendsSync, SettingsSync, SyncState, SyncedFriend, VaultError,
};
use holm_core::security::SecurityGuards;
use holm_core::settings::{AppSettings, OwnInvite};
use holm_core::sharing::{
    CancelToken, ChannelError, ChatReaction, ChatStore, ChatText, FileTransfer, FriendIdentity,
    FriendInbox, FriendInvite, FriendNote, FriendNoteKind, FriendNotes, FriendProfile,
    FriendsCallbacks, FriendsService, InboxEndpoints, NearbyService, PhoneShare,
    PhoneShareCallbacks, RelayError, RelayLink, SecureChannel, ShareCode, StreamError, StreamHost,
    StreamProtocol, TransferError, TransferTimeouts, WaveLimit, clean_gif_url, from_typed_gif_url,
    is_guid_n, new_guid_n,
};
use holm_core::tools::achievements::AchievementBook;
use holm_gif::{DecodeOptions, GifCache, GifDecoder, GifInspector, GifSearch, PixelFormat};
use holm_platform::{IdentityPlatform, UnixIdentityPlatform};
use holm_tests::{
    LoopbackFirebaseServer, LoopbackGuard, LoopbackInboxServer, LoopbackTcpServer, LoopbackUdpSocket,
    ReadOnlyGuard, ScriptedResponse, TempDir, TestSharingSystem, UnixIdentitySeal,
    generate_p384_spki, load_golden_crypto, secp256k1_sample_spki, send_raw_http,
};
use jiff::{SignedDuration, Timestamp};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpSocket, TcpStream, UdpSocket};
use tokio::sync::Notify;

// ============================================================================
// Helpers
// ============================================================================

async fn tcp_secure_channel_pair(key: &[u8; 32]) -> (SecureChannel, SecureChannel) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let (c, s) = tokio::join!(TcpStream::connect(addr), listener.accept());
    let a = SecureChannel::new(c.unwrap(), key, true, None, true).unwrap();
    let b = SecureChannel::new(s.unwrap().0, key, false, None, true).unwrap();
    (a, b)
}

fn raw_tcp_pair() -> (TcpListener, SocketAddr) {
    let std_l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    std_l.set_nonblocking(true).unwrap();
    let addr = std_l.local_addr().unwrap();
    (TcpListener::from_std(std_l).unwrap(), addr)
}

fn parse_http_status_line(raw: &[u8]) -> u16 {
    let first_line = std::str::from_utf8(raw)
        .unwrap_or("")
        .split("\r\n")
        .next()
        .unwrap_or("");
    first_line
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse::<u16>().ok())
        .unwrap_or(0)
}

fn minimal_1x1_gif() -> Vec<u8> {
    vec![
        b'G', b'I', b'F', b'8', b'9', b'a', 1, 0, 1, 0, 0x80, 0, 0, 255, 0, 0, 0, 0, 0, 0x2C, 0, 0,
        0, 0, 1, 0, 1, 0, 0, 0x02, 0x02, 0x44, 0x01, 0x00, 0x3B,
    ]
}

// ============================================================================
// Feature #10 Boundaries: ShareCode, RelayLink, SecureChannel (T2-10-01 .. T2-10-08)
// ============================================================================

#[test]
fn t2_10_01_share_code_invalid_inputs_and_over_10k_dos_guard() {
    let valid_code = ShareCode::format(&[0xABu8; 16]).unwrap();
    assert!(ShareCode::format(&[0u8; 15]).is_err());
    assert!(ShareCode::format(&[0u8; 17]).is_err());

    let bad_inputs = [
        None,
        Some(""),
        Some("   "),
        Some("WN-AAAAA-AAAAA-AAAAA-AAAAA"), // truncated
        Some("WN-11111-88888-00000-99999-AAAAAA"), // non-RFC4648 base32 digits 1,8,0,9
        Some(&format!("X{valid_code}")), // glued left
        Some(&format!("{valid_code}Z")), // glued right
    ];
    for inp in bad_inputs {
        assert!(ShareCode::try_find(inp).is_none(), "expected None for {inp:?}");
    }

    // >10_000 UTF-16 code units DoS guard even with valid code embedded
    let huge = format!("{}{valid_code}", " ".repeat(10_000));
    assert!(huge.encode_utf16().count() > 10_000);
    assert!(ShareCode::try_find(Some(&huge)).is_none());
}

#[tokio::test]
#[allow(clippy::await_holding_lock)]
async fn t2_10_02_relay_link_malformed_token_and_protocol_errors() {
    let _lg = LoopbackGuard::enabled();
    let cancel = CancelToken::new();
    assert!(matches!(
        RelayLink::connect("127.0.0.1", 1, &[0u8; 31], &cancel).await,
        Err(RelayError::InvalidTokenLength)
    ));
    assert!(matches!(
        RelayLink::connect("127.0.0.1", 1, &[0u8; 33], &cancel).await,
        Err(RelayError::InvalidTokenLength)
    ));

    let token = [0x55u8; 32];

    // 1. Server sends error: overloaded\n
    let s1 = LoopbackTcpServer::bind().await.unwrap();
    let p1 = s1.port();
    let t1 = tokio::spawn(async move { s1.accept_and_exchange(b"error: overloaded\n").await });
    let err1 = RelayLink::connect("127.0.0.1", p1, &token, &cancel)
        .await
        .unwrap_err();
    assert!(matches!(err1, RelayError::Rejected(_)), "got {err1:?}");
    let _ = t1.await;

    // 2. Server closes before \n
    let s2 = LoopbackTcpServer::bind().await.unwrap();
    let p2 = s2.port();
    let t2 = tokio::spawn(async move { s2.accept_and_exchange(b"ok").await });
    let err2 = RelayLink::connect("127.0.0.1", p2, &token, &cancel)
        .await
        .unwrap_err();
    assert!(matches!(err2, RelayError::Closed), "got {err2:?}");
    let _ = t2.await;

    // 3. Server sends >200 bytes without \n
    let s3 = LoopbackTcpServer::bind().await.unwrap();
    let p3 = s3.port();
    let huge_reply = vec![b'x'; RelayLink::MAX_REPLY_BYTES + 10];
    let t3 = tokio::spawn(async move { s3.accept_and_exchange(&huge_reply).await });
    let err3 = RelayLink::connect("127.0.0.1", p3, &token, &cancel)
        .await
        .unwrap_err();
    assert!(matches!(err3, RelayError::UnexpectedReply), "got {err3:?}");
    let _ = t3.await;
}

#[tokio::test]
async fn t2_10_03_secure_channel_wrong_key_and_1bit_tamper_detection() {
    // 1. Wrong 32B key
    let (l, addr) = raw_tcp_pair();
    let (c, s) = tokio::join!(TcpStream::connect(addr), l.accept());
    let sender = SecureChannel::new(c.unwrap(), &[1u8; 32], true, None, true).unwrap();
    let receiver = SecureChannel::new(s.unwrap().0, &[2u8; 32], false, None, true).unwrap();
    sender.send(b"secret").await.unwrap();
    assert!(matches!(
        receiver.receive().await,
        Err(ChannelError::AuthenticationFailed)
    ));

    // 2. Flip 1 bit in length prefix, ciphertext, and tag using raw wire capture
    let (chan_io, mut raw_capture) = tokio::io::duplex(4096);
    let ch = SecureChannel::new(chan_io, &[7u8; 32], true, None, true).unwrap();
    ch.send(b"payload").await.unwrap();
    let mut wire = vec![0u8; 4 + 7 + 16];
    raw_capture.read_exact(&mut wire).await.unwrap();

    for flip_pos in [3usize, 5, wire.len() - 1] {
        let mut tampered = wire.clone();
        tampered[flip_pos] ^= 0x01;
        let (rx_io, mut tx_raw) = tokio::io::duplex(4096);
        let rx_ch = SecureChannel::new(rx_io, &[7u8; 32], false, None, true).unwrap();
        tx_raw.write_all(&tampered).await.unwrap();
        drop(tx_raw);
        assert!(
            rx_ch.receive().await.is_err(),
            "tamper at byte {flip_pos} must fail"
        );
    }
}

#[tokio::test]
async fn t2_10_04_secure_channel_replay_and_reflection_attack_rejection() {
    let key = [0x33u8; 32];
    let (tx_io, mut raw_cap) = tokio::io::duplex(4096);
    let tx_ch = SecureChannel::new(tx_io, &key, true, None, true).unwrap();
    tx_ch.send(b"msg0").await.unwrap();
    let mut frame0 = vec![0u8; 4 + 4 + 16];
    raw_cap.read_exact(&mut frame0).await.unwrap();

    // 1. Replay frame0 twice into responder: 1st succeeds, 2nd fails counter mismatch
    let (rx_io, mut feed) = tokio::io::duplex(4096);
    let rx_ch = SecureChannel::new(rx_io, &key, false, None, true).unwrap();
    feed.write_all(&frame0).await.unwrap();
    feed.write_all(&frame0).await.unwrap();
    assert_eq!(rx_ch.receive().await.unwrap(), b"msg0");
    assert!(matches!(
        rx_ch.receive().await,
        Err(ChannelError::AuthenticationFailed)
    ));

    // 2. Reflection: feed initiator's outbound dir=1 frame back into another initiator (expects dir=2)
    let (refl_io, mut refl_feed) = tokio::io::duplex(4096);
    let refl_ch = SecureChannel::new(refl_io, &key, true, None, true).unwrap();
    refl_feed.write_all(&frame0).await.unwrap();
    assert!(matches!(
        refl_ch.receive().await,
        Err(ChannelError::AuthenticationFailed)
    ));
}

#[tokio::test]
async fn t2_10_05_secure_channel_out_of_range_length_prefix_allocation_guard() {
    let key = [0x44u8; 32];
    let bad_prefixes: [[u8; 4]; 3] = [
        0x7FFF_FFFFu32.to_be_bytes(),
        15u32.to_be_bytes(),
        ((SecureChannel::MAX_PLAINTEXT + SecureChannel::TAG_SIZE + 1) as u32).to_be_bytes(),
    ];

    for prefix in bad_prefixes {
        let (rx_io, mut feed) = tokio::io::duplex(64);
        let rx_ch = SecureChannel::new(rx_io, &key, false, None, true).unwrap();
        feed.write_all(&prefix).await.unwrap();
        assert!(matches!(
            rx_ch.receive().await,
            Err(ChannelError::BadFrameLength)
        ));
    }
}

#[tokio::test]
async fn t2_10_06_secure_channel_oversize_plaintext_and_wrong_key_length() {
    for bad_len in [0usize, 31, 33] {
        let (io, _peer) = tokio::io::duplex(64);
        assert!(matches!(
            SecureChannel::new(io, &vec![0u8; bad_len], true, None, true),
            Err(ChannelError::InvalidKeyLength)
        ));
    }

    let (a, _b) = tcp_secure_channel_pair(&[0x55u8; 32]).await;
    let too_big = vec![0u8; SecureChannel::MAX_PLAINTEXT + 1];
    assert!(matches!(
        a.send(&too_big).await,
        Err(ChannelError::FrameTooLarge)
    ));
}

#[tokio::test]
async fn t2_10_07_secure_channel_concurrent_send_serialization_64_tasks() {
    let (a, b) = tcp_secure_channel_pair(&[0x66u8; 32]).await;
    let a = Arc::new(a);

    let mut handles = Vec::with_capacity(64);
    for i in 0..64usize {
        let a_cl = Arc::clone(&a);
        handles.push(tokio::spawn(async move {
            let msg = format!("frame-{i:03}");
            a_cl.send(msg.as_bytes()).await.unwrap();
        }));
    }

    let recv_task = tokio::spawn(async move {
        let mut seen = HashSet::new();
        for _ in 0..64 {
            let pt = b.receive().await.unwrap();
            seen.insert(String::from_utf8(pt).unwrap());
        }
        seen
    });

    for h in handles {
        h.await.unwrap();
    }
    let seen = recv_task.await.unwrap();
    assert_eq!(seen.len(), 64);
}

#[tokio::test]
async fn t2_10_08_secure_channel_eof_and_truncated_frame() {
    let key = [0x77u8; 32];

    // 1. Truncated 2-byte header + EOF
    let (rx1, mut tx1) = tokio::io::duplex(64);
    let ch1 = SecureChannel::new(rx1, &key, false, None, true).unwrap();
    tx1.write_all(&[0x00, 0x00]).await.unwrap();
    drop(tx1);
    assert!(matches!(
        ch1.receive().await,
        Err(ChannelError::UnexpectedEof)
    ));

    // 2. Valid header (21 bytes) + partial body + EOF
    let (rx2, mut tx2) = tokio::io::duplex(64);
    let ch2 = SecureChannel::new(rx2, &key, false, None, true).unwrap();
    tx2.write_all(&21u32.to_be_bytes()).await.unwrap();
    tx2.write_all(&[1, 2, 3, 4]).await.unwrap();
    drop(tx2);
    assert!(matches!(
        ch2.receive().await,
        Err(ChannelError::UnexpectedEof)
    ));
}

// ============================================================================
// Feature #11 Boundaries: NearbyService, FileTransfer, ScreenStream (T2-11-01 .. T2-11-09)
// ============================================================================

#[tokio::test]
async fn t2_11_01_nearby_service_source_ip_pinning_and_invalid_udp() {
    let sa = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let port_a = sa.local_addr().unwrap().port();
    drop(sa);

    let sys = Arc::new(TestSharingSystem::default());
    let svc = Arc::new(NearbyService::new("Alice-PC", port_a, vec![], sys));
    svc.start().unwrap();

    let target_a = SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::LOCALHOST, port_a));
    let leg = LoopbackUdpSocket::bind().await.unwrap();
    let peer_guid = new_guid_or_fixed();

    // 1. Legitimate hello from 127.0.0.1
    let valid_hello = serde_json::json!({
        "App": NearbyService::APP_NAME,
        "V": 1,
        "T": "hello",
        "Id": peer_guid,
        "Name": "RealBob",
        "Port": 51111
    })
    .to_string();
    leg.send_to(valid_hello.as_bytes(), target_a).await.unwrap();
    for _ in 0..20 {
        if !svc.peers().is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(15)).await;
    }
    assert_eq!(svc.peers().len(), 1);
    assert_eq!(svc.peers()[0].name, "RealBob");

    // 2. Spoofed hello and bye from 127.0.0.2 must be ignored (source IP pinning)
    #[cfg(target_os = "linux")]
    let spoof_opt = Some(
        UdpSocket::bind("127.0.0.2:0")
            .await
            .expect("127.0.0.2 bind on Linux loopback"),
    );
    #[cfg(not(target_os = "linux"))]
    let spoof_opt = UdpSocket::bind("127.0.0.2:0").await.ok();
    if let Some(spoof) = spoof_opt {
        let forged_hello = serde_json::json!({
            "App": NearbyService::APP_NAME,
            "V": 1,
            "T": "hello",
            "Id": peer_guid.to_ascii_uppercase(),
            "Name": "EvilBob",
            "Port": 55555
        })
        .to_string();
        spoof.send_to(forged_hello.as_bytes(), target_a).await.unwrap();

        let forged_bye = serde_json::json!({
            "App": NearbyService::APP_NAME,
            "V": 1,
            "T": "bye",
            "Id": peer_guid,
            "Name": "RealBob",
            "Port": 0
        })
        .to_string();
        spoof.send_to(forged_bye.as_bytes(), target_a).await.unwrap();
    }

    // 3. Invalid packets (>2048B, V=2, App="Other", Port=0, Port=65536) must be ignored
    let junk_packets = [
        vec![b'x'; NearbyService::MAX_PACKET_BYTES + 1],
        serde_json::json!({"App": NearbyService::APP_NAME, "V": 2, "T": "hello", "Id": "22222222-2222-2222-2222-222222222222", "Name": "V2", "Port": 50000}).to_string().into_bytes(),
        serde_json::json!({"App": "Other", "V": 1, "T": "hello", "Id": "33333333-3333-3333-3333-333333333333", "Name": "Other", "Port": 50000}).to_string().into_bytes(),
        serde_json::json!({"App": NearbyService::APP_NAME, "V": 1, "T": "hello", "Id": "44444444-4444-4444-4444-444444444444", "Name": "P0", "Port": 0}).to_string().into_bytes(),
        serde_json::json!({"App": NearbyService::APP_NAME, "V": 1, "T": "hello", "Id": "55555555-5555-5555-5555-555555555555", "Name": "P65536", "Port": 65536}).to_string().into_bytes(),
    ];
    for pkt in junk_packets {
        let _ = leg.send_to(&pkt, target_a).await;
    }

    tokio::time::sleep(Duration::from_millis(60)).await;
    let peers = svc.peers();
    assert_eq!(peers.len(), 1);
    assert_eq!(peers[0].name, "RealBob");
    assert_eq!(peers[0].endpoint.ip(), IpAddr::V4(Ipv4Addr::LOCALHOST));
    assert_eq!(peers[0].endpoint.port(), 51111);
    svc.stop();
}

fn new_guid_or_fixed() -> String {
    "11111111-2222-3333-4444-555555555555".to_string()
}

#[tokio::test]
async fn t2_11_02_nearby_service_malformed_and_wrong_curve_spki_rejection() {
    let sa = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let port_a = sa.local_addr().unwrap().port();
    drop(sa);

    let svc = Arc::new(NearbyService::new(
        "Receiver",
        port_a,
        vec![],
        Arc::new(TestSharingSystem::default()),
    ));
    let incoming_calls = Arc::new(AtomicUsize::new(0));
    let ic_cl = Arc::clone(&incoming_calls);
    svc.set_incoming(Some(Arc::new(move |_ch, _| {
        ic_cl.fetch_add(1, Ordering::SeqCst);
        Box::pin(async {})
    })));
    svc.start().unwrap();
    let tcp_port = svc.tcp_port().unwrap();

    let golden = load_golden_crypto();
    let bad_spkis = [
        secp256k1_sample_spki(),
        generate_p384_spki(),
        hex::decode(
            golden["nearby_service"]["malformed_spki"]["p256_with_trailing_byte_hex"]
                .as_str()
                .unwrap(),
        )
        .unwrap(),
        hex::decode(
            golden["nearby_service"]["malformed_spki"]["truncated_spki_hex"]
                .as_str()
                .unwrap(),
        )
        .unwrap(),
    ];

    for bad in bad_spkis {
        let expect_strict_eof = (32..=512).contains(&bad.len());
        let mut s = TcpStream::connect(("127.0.0.1", tcp_port)).await.unwrap();
        let mut frame = (bad.len() as u16).to_be_bytes().to_vec();
        frame.extend_from_slice(&bad);
        s.write_all(&frame).await.unwrap();

        let mut buf = [0u8; 256];
        let mut server_bytes = Vec::new();
        let mut saw_eof = false;
        let mut saw_reset = false;
        tokio::time::timeout(Duration::from_secs(2), async {
            loop {
                match s.read(&mut buf).await {
                    Ok(0) => {
                        saw_eof = true;
                        break;
                    }
                    Ok(n) => {
                        server_bytes.extend_from_slice(&buf[..n]);
                        assert!(
                            server_bytes.len() <= 2 + 512,
                            "server sent unexpected extra bytes ({})",
                            server_bytes.len()
                        );
                    }
                    Err(e)
                        if !expect_strict_eof
                            && matches!(
                                e.kind(),
                                std::io::ErrorKind::ConnectionReset
                                    | std::io::ErrorKind::BrokenPipe
                            ) =>
                    {
                        // Server rejects <32B length prefix before reading trailing SPKI payload,
                        // so closing with unread kernel recv bytes can emit RST.
                        saw_reset = true;
                        break;
                    }
                    Err(e) => panic!("unexpected read error before EOF on bad SPKI: {e}"),
                }
            }
        })
        .await
        .expect("malformed SPKI / bad-length connection must close promptly without timing out");
        if expect_strict_eof {
            assert!(saw_eof, "expected EOF (n == 0) after bad SPKI rejection");
        } else {
            assert!(
                saw_eof || saw_reset,
                "expected EOF or RST after <32B SPKI length rejection"
            );
        }
        if server_bytes.len() >= 2 {
            let spki_len = u16::from_be_bytes([server_bytes[0], server_bytes[1]]) as usize;
            assert!(
                server_bytes.len() <= 2 + spki_len,
                "expected at most server's 2B+SPKI frame ({} bytes), got {}",
                2 + spki_len,
                server_bytes.len()
            );
        }
    }

    // Length <32 and >512 also rejected
    for raw_len in [10u16, 513u16] {
        let mut s = TcpStream::connect(("127.0.0.1", tcp_port)).await.unwrap();
        s.write_all(&raw_len.to_be_bytes()).await.unwrap();
        let mut buf = [0u8; 256];
        let mut server_bytes = Vec::new();
        let mut saw_eof = false;
        tokio::time::timeout(Duration::from_secs(2), async {
            loop {
                match s.read(&mut buf).await {
                    Ok(0) => {
                        saw_eof = true;
                        break;
                    }
                    Ok(n) => {
                        server_bytes.extend_from_slice(&buf[..n]);
                        assert!(
                            server_bytes.len() <= 2 + 512,
                            "server sent unexpected extra bytes ({})",
                            server_bytes.len()
                        );
                    }
                    Err(e) => panic!("unexpected read error before EOF on bad length {raw_len}: {e}"),
                }
            }
        })
        .await
        .expect("malformed SPKI / bad-length connection must close promptly without timing out");
        assert!(saw_eof, "expected EOF (n == 0) after bad length {raw_len}");
        if server_bytes.len() >= 2 {
            let spki_len = u16::from_be_bytes([server_bytes[0], server_bytes[1]]) as usize;
            assert!(
                server_bytes.len() <= 2 + spki_len,
                "expected at most server's 2B+SPKI frame ({} bytes), got {}",
                2 + spki_len,
                server_bytes.len()
            );
        }
    }

    svc.stop();
    assert_eq!(
        incoming_calls.load(Ordering::SeqCst),
        0,
        "incoming callback must never be invoked on malformed SPKI / bad length"
    );
}

#[tokio::test]
async fn t2_11_03_nearby_service_single_incoming_transfer_slot() {
    let sa = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let port_a = sa.local_addr().unwrap().port();
    drop(sa);

    let svc = Arc::new(NearbyService::new(
        "SlotHost",
        port_a,
        vec![],
        Arc::new(TestSharingSystem::default()),
    ));
    let entered = Arc::new(Notify::new());
    let release = Arc::new(Notify::new());
    let ent_cl = Arc::clone(&entered);
    let rel_cl = Arc::clone(&release);

    svc.set_incoming(Some(Arc::new(move |_ch, _| {
        let ent = Arc::clone(&ent_cl);
        let rel = Arc::clone(&rel_cl);
        Box::pin(async move {
            ent.notify_one();
            rel.notified().await;
        })
    })));
    svc.start().unwrap();
    let tcp_port = svc.tcp_port().unwrap();

    // 1. First client sends a valid Offer frame and holds the single incoming transfer slot open
    let peer = holm_core::sharing::NearbyPeer {
        id: new_guid_or_fixed(),
        name: "SlotHost".to_string(),
        endpoint: SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::LOCALHOST, tcp_port)),
        last_seen: std::time::Instant::now(),
        authenticated: false,
    };
    let cancel = CancelToken::new();
    let mut offer_frame = vec![FileTransfer::OFFER];
    offer_frame.extend_from_slice(br#"{"Sender":"Noah","Files":[{"Name":"Lena.txt","Size":1}]}"#);

    let ch1 = NearbyService::connect(&peer, &cancel).await.unwrap();
    ch1.send(&offer_frame).await.unwrap();
    tokio::time::timeout(Duration::from_secs(2), entered.notified())
        .await
        .unwrap();

    // 2. Second valid Offer while slot is held must be rejected / closed immediately
    let ch2 = NearbyService::connect(&peer, &cancel).await.unwrap();
    ch2.send(&offer_frame).await.unwrap();
    let res2 = ch2.receive().await;
    assert!(
        res2.is_err(),
        "expected 2nd concurrent slot dropped, got {:?}",
        res2
    );

    release.notify_one();
    svc.stop();
}

#[tokio::test]
async fn t2_11_04_file_transfer_zip_slip_bidi_reserved_names_and_length_cap() {
    let cases = [
        (r"..\..\evil.txt", "evil.txt"),
        ("CON", "_CON"),
        ("nul.txt", "_nul.txt"),
        ("holiday\u{202E}gpj.exe", "holiday_gpj.exe"),
    ];
    for (inp, exp) in cases {
        assert_eq!(FileTransfer::safe_file_name(Some(inp)), exp);
    }
    let long_name = format!("{}.pdf", "a".repeat(400));
    let safe_long = FileTransfer::safe_file_name(Some(&long_name));
    assert!(safe_long.chars().count() <= 150);
    assert!(safe_long.ends_with(".pdf"));

    // Raw malicious wire offer with zip-slip path writes strictly inside target dir
    let dir = TempDir::new_private("t2-11-04");
    let target = dir.join("inbox");
    fs::create_dir_all(&target).unwrap();

    let (tx_ch, rx_ch) = tcp_secure_channel_pair(&[0x81u8; 32]).await;
    let t_cl = target.clone();
    let recv_task = tokio::spawn(async move {
        let c = CancelToken::new();
        FileTransfer::receive_async(
            &rx_ch,
            Box::new(|_, _| Box::pin(async { true })),
            &t_cl,
            None,
            &c,
        )
        .await
    });

    let bad_offer = serde_json::json!({
        "Sender": "Mal",
        "Files": [{"Name": r"..\..\Windows\evil.exe", "Size": 4}]
    })
    .to_string();
    let mut offer_frame = vec![FileTransfer::OFFER];
    offer_frame.extend_from_slice(bad_offer.as_bytes());
    tx_ch.send(&offer_frame).await.unwrap();
    assert_eq!(tx_ch.receive().await.unwrap(), vec![FileTransfer::ANSWER, 1]);
    tx_ch.send(b"\x03test").await.unwrap();
    tx_ch.send(&[FileTransfer::DONE]).await.unwrap();
    assert_eq!(tx_ch.receive().await.unwrap(), vec![FileTransfer::RECEIVED]);

    let saved = recv_task.await.unwrap().unwrap().unwrap();
    assert_eq!(saved.len(), 1);
    assert_eq!(saved[0], target.join("evil.exe"));
    assert_eq!(fs::read(&saved[0]).unwrap(), b"test");
}

#[tokio::test]
async fn t2_11_05_file_transfer_int64_overflow_100gib_1001_files_negative_size_and_bad_text() {
    let dir = TempDir::new_private("t2-11-05");
    let overflow_json = serde_json::json!({
        "Sender": "Evil",
        "Files": [
            {"Name": "a.bin", "Size": i64::MAX - 10},
            {"Name": "b.bin", "Size": 100}
        ]
    })
    .to_string();
    assert!(FileTransfer::parse_offer(overflow_json.as_bytes()).is_err());

    let over_100gib = serde_json::json!({
        "Sender": "Evil",
        "Files": [
            {"Name": "a.bin", "Size": FileTransfer::MAX_TOTAL_BYTES},
            {"Name": "b.bin", "Size": 1}
        ]
    })
    .to_string();
    assert!(FileTransfer::parse_offer(over_100gib.as_bytes()).is_err());

    let files_1001: Vec<_> = (0..1001)
        .map(|i| serde_json::json!({"Name": format!("f{i}.txt"), "Size": 1}))
        .collect();
    let too_many_json = serde_json::json!({"Sender": "Evil", "Files": files_1001}).to_string();
    assert!(FileTransfer::parse_offer(too_many_json.as_bytes()).is_err());

    let neg_json = serde_json::json!({
        "Sender": "Evil",
        "Files": [{"Name": "a.txt", "Size": -1}]
    })
    .to_string();
    assert!(FileTransfer::parse_offer(neg_json.as_bytes()).is_err());

    // Text: true with 2 files clears is_text in parse_offer
    let text_2_json = serde_json::json!({
        "Sender": "Alice",
        "Files": [{"Name": "a.txt", "Size": 1}, {"Name": "b.txt", "Size": 1}],
        "Text": true
    })
    .to_string();
    assert!(!FileTransfer::parse_offer(text_2_json.as_bytes()).unwrap().is_text);

    // send_async rejects text=true with 2 files or >1 MiB
    let f1 = dir.join("1.txt");
    let f2 = dir.join("2.txt");
    let big = dir.join("big.txt");
    fs::write(&f1, b"1").unwrap();
    fs::write(&f2, b"2").unwrap();
    fs::write(&big, vec![b'x'; FileTransfer::MAX_TEXT_BYTES as usize + 1]).unwrap();

    let (s, _r) = tcp_secure_channel_pair(&[0x82u8; 32]).await;
    assert!(matches!(
        FileTransfer::send_async(&s, "A", &[f1, f2], None, &CancelToken::new(), true).await,
        Err(TransferError::BadTextOffer)
    ));
    assert!(matches!(
        FileTransfer::send_async(&s, "A", &[big], None, &CancelToken::new(), true).await,
        Err(TransferError::BadTextOffer)
    ));
}

#[tokio::test]
async fn t2_11_06_file_transfer_excess_data_mid_transfer_drop_and_sender_cancel_cleanup() {
    // 1. Excess data beyond offered size deletes partial file
    let dir1 = TempDir::new_private("t2-11-06-excess");
    let (tx1, rx1) = tcp_secure_channel_pair(&[0x83u8; 32]).await;
    let d1 = dir1.path().to_path_buf();
    let r1 = tokio::spawn(async move {
        FileTransfer::receive_async(
            &rx1,
            Box::new(|_, _| Box::pin(async { true })),
            &d1,
            None,
            &CancelToken::new(),
        )
        .await
    });
    let mut offer1 = vec![FileTransfer::OFFER];
    offer1.extend_from_slice(br#"{"Sender":"A","Files":[{"Name":"x.bin","Size":4}]}"#);
    tx1.send(&offer1).await.unwrap();
    assert_eq!(tx1.receive().await.unwrap(), vec![FileTransfer::ANSWER, 1]);
    tx1.send(b"\x0312345").await.unwrap(); // 5 > 4
    assert!(matches!(r1.await.unwrap(), Err(TransferError::InvalidData(_))));
    assert_eq!(fs::read_dir(dir1.path()).unwrap().count(), 0);

    // 2. Mid-transfer socket drop deletes partial file
    let dir2 = TempDir::new_private("t2-11-06-drop");
    let (tx2, rx2) = tcp_secure_channel_pair(&[0x84u8; 32]).await;
    let d2 = dir2.path().to_path_buf();
    let r2 = tokio::spawn(async move {
        FileTransfer::receive_async(
            &rx2,
            Box::new(|_, _| Box::pin(async { true })),
            &d2,
            None,
            &CancelToken::new(),
        )
        .await
    });
    let mut offer2 = vec![FileTransfer::OFFER];
    offer2.extend_from_slice(br#"{"Sender":"A","Files":[{"Name":"part.bin","Size":100}]}"#);
    tx2.send(&offer2).await.unwrap();
    assert_eq!(tx2.receive().await.unwrap(), vec![FileTransfer::ANSWER, 1]);
    tx2.send(b"\x03partial").await.unwrap();
    tx2.close().await;
    assert!(r2.await.unwrap().is_err());
    assert_eq!(fs::read_dir(dir2.path()).unwrap().count(), 0);

    // 3. Sender cancels during receiver decide wait -> SenderCancelled
    let dir3 = TempDir::new_private("t2-11-06-cancel");
    let src = dir3.join("s.txt");
    fs::write(&src, b"hello").unwrap();
    let out3 = dir3.join("out");
    fs::create_dir_all(&out3).unwrap();
    let (tx3, rx3) = tcp_secure_channel_pair(&[0x85u8; 32]).await;
    let o3 = out3.clone();
    let r3 = tokio::spawn(async move {
        FileTransfer::receive_async(
            &rx3,
            Box::new(|_, dc| {
                Box::pin(async move {
                    dc.cancelled().await;
                    false
                })
            }),
            &o3,
            None,
            &CancelToken::new(),
        )
        .await
    });
    let sc = CancelToken::new();
    let sc_cl = sc.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(60)).await;
        sc_cl.cancel();
    });
    assert!(matches!(
        FileTransfer::send_async(&tx3, "A", &[src], None, &sc, false).await,
        Err(TransferError::Cancelled)
    ));
    assert!(matches!(r3.await.unwrap(), Err(TransferError::SenderCancelled)));
    assert_eq!(fs::read_dir(&out3).unwrap().count(), 0);
}

#[tokio::test]
async fn t2_11_07_file_transfer_offer_data_timeouts_and_low_disk_space() {
    let dir = TempDir::new_private("t2-11-07");
    let timeouts = TransferTimeouts {
        offer: Duration::from_millis(50),
        frame_idle: Duration::from_millis(50),
    };

    // 1. OfferTimeout
    let (_tx1, rx1) = tcp_secure_channel_pair(&[0x86u8; 32]).await;
    let res_offer = FileTransfer::receive_with_options(
        &rx1,
        Box::new(|_, _| Box::pin(async { true })),
        Box::new({
            let p = dir.path().to_path_buf();
            move |_| p
        }),
        None,
        Arc::new(TestSharingSystem::default()),
        timeouts,
        &CancelToken::new(),
    )
    .await;
    assert!(matches!(res_offer, Err(TransferError::OfferTimeout)));

    // 2. FrameIdleTimeout
    let (tx2, rx2) = tcp_secure_channel_pair(&[0x87u8; 32]).await;
    let d2 = dir.path().to_path_buf();
    let r2 = tokio::spawn(async move {
        FileTransfer::receive_with_options(
            &rx2,
            Box::new(|_, _| Box::pin(async { true })),
            Box::new(move |_| d2),
            None,
            Arc::new(TestSharingSystem::default()),
            timeouts,
            &CancelToken::new(),
        )
        .await
    });
    let mut offer2 = vec![FileTransfer::OFFER];
    offer2.extend_from_slice(br#"{"Sender":"A","Files":[{"Name":"idle.bin","Size":10}]}"#);
    tx2.send(&offer2).await.unwrap();
    assert_eq!(tx2.receive().await.unwrap(), vec![FileTransfer::ANSWER, 1]);
    assert!(matches!(r2.await.unwrap(), Err(TransferError::FrameIdleTimeout)));

    // 3. NoDiskSpace exact boundary: free == total + 50 MiB fails; +1 succeeds
    let (tx3, rx3) = tcp_secure_channel_pair(&[0x88u8; 32]).await;
    let low_sys = Arc::new(TestSharingSystem::with_free_bytes(Some(
        100 + 50 * 1024 * 1024,
    )));
    let d3 = dir.path().to_path_buf();
    let r3 = tokio::spawn(async move {
        FileTransfer::receive_with_options(
            &rx3,
            Box::new(|_, _| Box::pin(async { true })),
            Box::new(move |_| d3),
            None,
            low_sys,
            timeouts,
            &CancelToken::new(),
        )
        .await
    });
    let mut offer3 = vec![FileTransfer::OFFER];
    offer3.extend_from_slice(br#"{"Sender":"A","Files":[{"Name":"fit.bin","Size":100}]}"#);
    tx3.send(&offer3).await.unwrap();
    assert_eq!(tx3.receive().await.unwrap(), vec![FileTransfer::ANSWER, 0]);
    assert!(matches!(r3.await.unwrap(), Err(TransferError::NoDiskSpace)));

    let (tx4, rx4) = tcp_secure_channel_pair(&[0x88u8; 32]).await;
    let ok_sys = Arc::new(TestSharingSystem::with_free_bytes(Some(
        100 + 50 * 1024 * 1024 + 1,
    )));
    let d4 = dir.join("room-ok");
    fs::create_dir_all(&d4).unwrap();
    let d4_cl = d4.clone();
    let ok_timeouts = TransferTimeouts {
        offer: Duration::from_secs(2),
        frame_idle: Duration::from_secs(2),
    };
    let r4 = tokio::spawn(async move {
        FileTransfer::receive_with_options(
            &rx4,
            Box::new(|_, _| Box::pin(async { true })),
            Box::new(move |_| d4_cl),
            None,
            ok_sys,
            ok_timeouts,
            &CancelToken::new(),
        )
        .await
    });
    tx4.send(&offer3).await.unwrap();
    assert_eq!(tx4.receive().await.unwrap(), vec![FileTransfer::ANSWER, 1]);
    let mut data4 = vec![FileTransfer::DATA];
    data4.extend_from_slice(&[0x42u8; 100]);
    tx4.send(&data4).await.unwrap();
    tx4.send(&[FileTransfer::DONE]).await.unwrap();
    assert_eq!(tx4.receive().await.unwrap(), vec![FileTransfer::RECEIVED]);
    let saved4 = r4.await.unwrap().unwrap().unwrap();
    assert_eq!(saved4, vec![d4.join("fit.bin")]);
}

#[tokio::test]
async fn t2_11_08_screen_stream_silent_viewer_drop_and_viewer_silence_timeout() {
    // 1. Silent paced viewer dropped after receipt_patience
    let (host_ch, viewer_ch) = tcp_secure_channel_pair(&[0x89u8; 32]).await;
    let host = StreamHost::with_receipt_patience(Duration::from_millis(40));
    host.add("v1", "Silent", host_ch, true);
    assert!(host.has("v1"));
    for _ in 0..50 {
        if host.any_ready() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    // Consume PACED frame on viewer, then never send ACK
    assert_eq!(viewer_ch.receive().await.unwrap(), vec![StreamProtocol::PACED]);
    host.publish(b"\xFF\xD8\xFF\xE0JPEG");
    let _ = viewer_ch.receive().await.unwrap();
    tokio::time::sleep(Duration::from_millis(70)).await;
    host.drop_silent();
    assert!(!host.has("v1"));
    assert!(host.any_ready());

    // 2. Viewer silence timeout returns Ok(false)
    let (_h2, v2) = tcp_secure_channel_pair(&[0x8Au8; 32]).await;
    let res = StreamProtocol::watch_async(
        &v2,
        |_| {},
        Duration::from_millis(50),
        &CancelToken::new(),
    )
    .await
    .unwrap();
    assert!(!res);
}

#[test]
fn t2_11_09_screen_stream_oversized_jpeg_frame() {
    let huge = vec![0xFFu8; SecureChannel::MAX_PLAINTEXT];
    assert!(matches!(
        StreamProtocol::frame_message(&huge),
        Err(StreamError::FrameTooLarge)
    ));
}

// ============================================================================
// Feature #12 Boundaries: Friends, Invites, Chat, WaveLimit (T2-12-01 .. T2-12-10)
// ============================================================================

#[test]
fn t2_12_01_friend_identity_malformed_cards_unsafe_urls_and_non_p256_spki() {
    let ep = InboxEndpoints::default();
    let alice = FriendIdentity::create_in("Alice", None, ep.clone()).unwrap();

    // >10k text rejected
    let huge_text = format!("{}{}", " ".repeat(10_000), alice.friend_code());
    assert!(FriendIdentity::find_friend_code(Some(&huge_text)).is_none());

    let bad_cards = [
        ("http://relay.holmnotch.ch", alice.topic.as_str(), alice.public_key.as_str()),
        ("https://192.168.1.5", alice.topic.as_str(), alice.public_key.as_str()),
        ("https://100.64.0.1", alice.topic.as_str(), alice.public_key.as_str()),
        ("https://169.254.169.254", alice.topic.as_str(), alice.public_key.as_str()),
        ("https://[fc00::1]", alice.topic.as_str(), alice.public_key.as_str()),
        ("https://user:pass@relay.holmnotch.ch", alice.topic.as_str(), alice.public_key.as_str()),
        ("https://relay.holmnotch.ch?a=1", alice.topic.as_str(), alice.public_key.as_str()),
        ("https://relay.holmnotch.ch#f", alice.topic.as_str(), alice.public_key.as_str()),
        ("https://my.local", alice.topic.as_str(), alice.public_key.as_str()),
        ("https://svc.internal", alice.topic.as_str(), alice.public_key.as_str()),
        ("https://127.0.0.1:8080", alice.topic.as_str(), alice.public_key.as_str()),
        ("https://relay.holmnotch.ch", "bad topic!", alice.public_key.as_str()),
    ];
    for (srv, topic, key) in bad_cards {
        let json = serde_json::json!({"n":"Bad","t":topic,"k":key,"s":srv}).to_string();
        let code = format!("WNF1.{}", URL_SAFE_NO_PAD.encode(json.as_bytes()));
        assert!(
            FriendIdentity::parse_friend_code_in(Some(&code), &ep, false).is_none(),
            "card with srv={srv} topic={topic} must be rejected"
        );
    }

    // secp256k1, P-384, and P-256 + trailing byte SPKIs rejected
    let p256_bytes = URL_SAFE_NO_PAD.decode(&alice.public_key).unwrap();
    let mut p256_trailing = p256_bytes;
    p256_trailing.push(0x00);
    for bad_spki in [secp256k1_sample_spki(), generate_p384_spki(), p256_trailing] {
        let json = serde_json::json!({
            "n":"BadKey",
            "t": alice.topic,
            "k": URL_SAFE_NO_PAD.encode(bad_spki),
        })
        .to_string();
        let code = format!("WNF1.{}", URL_SAFE_NO_PAD.encode(json.as_bytes()));
        assert!(FriendIdentity::parse_friend_code_in(Some(&code), &ep, false).is_none());
    }
}

#[test]
fn t2_12_02_friend_notes_tampering_cross_topic_aad_spoofed_code_and_unknown_kinds() {
    let ep = InboxEndpoints::default();
    let alice = FriendIdentity::create_in("Alice", None, ep.clone()).unwrap();
    let bob = FriendIdentity::create_in("Bob", None, ep.clone()).unwrap();
    let mallory = FriendIdentity::create_in("Mallory", None, ep.clone()).unwrap();

    let note = FriendNote::new(FriendNoteKind::Ping, "Alice", 1_764_280_000);
    let wire = FriendNotes::seal(&alice, &bob.as_friend(), &note).unwrap();
    assert!(FriendNotes::open_in(&bob, &wire, &ep, false).is_some());

    // 1. Tamper the sealed payload. Not its last character: without padding that one carries only
    // two or four bits of the payload, so 'A' for 'B' there can decode to the same bytes (the
    // test then failed about one run in four). The one before it always counts in full.
    let mut tampered = wire.clone();
    let last = tampered.pop().unwrap();
    let before_last = tampered.pop().unwrap();
    tampered.push(if before_last == 'A' { 'B' } else { 'A' });
    tampered.push(last);
    assert!(FriendNotes::open_in(&bob, &tampered, &ep, false).is_none());

    // 2. Cross-topic AAD mismatch: Bob with a different topic cannot open
    let bob_other_topic = FriendIdentity::new_in(
        "Bob",
        "wnf-other-topic",
        None,
        holm_core::sharing::import_p256_private_pkcs8(&bob.export_pkcs8().unwrap()).unwrap(),
        ep.clone(),
    )
    .unwrap();
    assert!(FriendNotes::open_in(&bob_other_topic, &wire, &ep, false).is_none());

    // 3. Spoofed code (card.key != sender_key) in AddedYou / FriendRequest / FriendRequestCancelled
    for kind in [
        FriendNoteKind::AddedYou,
        FriendNoteKind::FriendRequest,
        FriendNoteKind::FriendRequestCancelled,
    ] {
        let mut spoof = FriendNote::new(kind, "Mallory", 1_764_280_000);
        spoof.code = Some(alice.friend_code()); // Alice's card sealed by Mallory!
        spoof.request_id = Some(new_guid_n());
        let w = FriendNotes::seal(&mallory, &bob.as_friend(), &spoof).unwrap();
        assert!(FriendNotes::open_in(&bob, &w, &ep, false).is_none());
    }

    // 4. Unknown kinds "hologram" / "phone" return None
    for unknown in ["hologram", "phone"] {
        let w = FriendNotes::seal_kind(&alice, &bob.as_friend(), unknown, "Alice", 1_764_280_000)
            .unwrap();
        assert!(FriendNotes::open_in(&bob, &w, &ep, false).is_none());
    }
}

#[tokio::test]
async fn t2_12_03_friends_service_replay_protection_across_restarts_and_500_cap() {
    let dir = TempDir::new_private("t2-12-03");
    let _ro = ReadOnlyGuard::new(false);
    let ep = InboxEndpoints::default();
    let bob = FriendIdentity::create_in("Bob", None, ep.clone()).unwrap();

    let waved = Arc::new(AtomicUsize::new(0));
    let w_cl = Arc::clone(&waved);
    let svc = FriendsService::new_with_endpoints(
        Arc::new(Mutex::new(AppSettings {
            friends: vec![bob.as_friend()],
            ..Default::default()
        })),
        Arc::new(UnixIdentitySeal::new(dir.path())),
        Some(dir.path().to_path_buf()),
        ep.clone(),
        true,
        FriendsCallbacks {
            on_waved: Some(Arc::new(move |_| {
                w_cl.fetch_add(1, Ordering::SeqCst);
            })),
            ..Default::default()
        },
    );
    let me = svc.ensure_me().unwrap();

    let wave_note = FriendNote::new(FriendNoteKind::Wave, "Bob", Timestamp::now().as_second());
    let wire = FriendNotes::seal(&bob, &me.as_friend(), &wave_note).unwrap();
    svc.handle_note_for_test("evt-1", 0, &wire);
    assert_eq!(waved.load(Ordering::SeqCst), 1);

    // Replay exact same sealed wire note with fresh server event id -> ignored
    svc.handle_note_for_test("evt-2", 0, &wire);
    assert_eq!(waved.load(Ordering::SeqCst), 1);

    // Restart from saved settings.json -> still ignored!
    svc.stop();
    let reloaded = AppSettings::load_in(dir.path());
    assert!(reloaded.friends_seen.len() <= FriendsService::SEEN_LIMIT);
    let waved2 = Arc::new(AtomicUsize::new(0));
    let w2_cl = Arc::clone(&waved2);
    let svc2 = FriendsService::new_with_endpoints(
        Arc::new(Mutex::new(reloaded)),
        Arc::new(UnixIdentitySeal::new(dir.path())),
        Some(dir.path().to_path_buf()),
        ep.clone(),
        true,
        FriendsCallbacks {
            on_waved: Some(Arc::new(move |_| {
                w2_cl.fetch_add(1, Ordering::SeqCst);
            })),
            ..Default::default()
        },
    );
    svc2.handle_note_for_test("evt-3", 0, &wire);
    assert_eq!(waved2.load(Ordering::SeqCst), 0);

    // 20,000-entry SEEN_LIMIT enforcement
    let base_note = FriendNote::new(FriendNoteKind::Ping, "Bob", Timestamp::now().as_second());
    for i in 0..520 {
        let w = FriendNotes::seal(&bob, &me.as_friend(), &base_note).unwrap();
        svc2.handle_note_for_test(&format!("cap-{i}"), 0, &w);
        // One friend may not send this many pings in a row; the cap is what is tested here.
        svc2.guard().clear_peer(&bob.public_key);
    }
    svc2.flush_pending_save();
    let after = AppSettings::load_in(dir.path());
    assert!(after.friends_seen.len() > 500);
    assert!(after.friends_seen.len() <= FriendsService::SEEN_LIMIT);
    svc2.stop();

    // Seed at SEEN_LIMIT and confirm FIFO eviction keeps length <= SEEN_LIMIT
    let now_s = Timestamp::now().as_second();
    let mut full_settings = after;
    full_settings.friends_seen = (0..FriendsService::SEEN_LIMIT).map(|i| format!("seed-{i}")).collect();
    full_settings.friends_seen_times = vec![now_s; FriendsService::SEEN_LIMIT];
    full_settings.save_in(dir.path());
    let svc3 = FriendsService::new_with_endpoints(
        Arc::new(Mutex::new(full_settings)),
        Arc::new(UnixIdentitySeal::new(dir.path())),
        Some(dir.path().to_path_buf()),
        ep,
        true,
        FriendsCallbacks::default(),
    );
    let me3 = svc3.ensure_me().unwrap();
    for i in 0..25 {
        let w = FriendNotes::seal(&bob, &me3.as_friend(), &base_note).unwrap();
        svc3.handle_note_for_test(&format!("overflow-{i}"), 0, &w);
    }
    svc3.flush_pending_save();
    let capped = AppSettings::load_in(dir.path());
    assert_eq!(capped.friends_seen.len(), FriendsService::SEEN_LIMIT);
    assert!(!capped.friends_seen.iter().any(|x| x == "seed-0"));
    svc3.stop();
}

#[tokio::test]
async fn t2_12_04_friend_invite_single_use_revocation_expiry_backdated_t_and_relay_only() {
    let ntfy_srv = LoopbackInboxServer::start().await;
    let relay_srv = LoopbackInboxServer::start().await;
    let ep = InboxEndpoints {
        default_server: ntfy_srv.base_url(),
        relay_server: relay_srv.base_url(),
    };
    let c = CancelToken::new();

    // 1. publish_invite_async posts ONLY to relay_server, never ntfy
    FriendInbox::publish_invite_async("holm-inv-test", "hinv1 data", &ep, true, &c)
        .await
        .unwrap();
    assert_eq!(relay_srv.post_requests_for("holm-inv-test").len(), 1);
    assert_eq!(ntfy_srv.request_count(), 0);

    // 2. Expired hinv1 card rejected by FriendInvite::open
    let alice = FriendIdentity::create_in("Alice", Some(&ep.relay_server), ep.clone()).unwrap();
    let code = FriendInvite::new_code();
    let sealed_exp = FriendInvite::seal(&code, &alice.friend_code(), 1000).unwrap();
    assert!(FriendInvite::open(&code, Some(&sealed_exp), 1001, &ep, true).is_none());

    // 3. FriendsService: single-use, revoke_invite, and backdated dto.T on expired invite
    let dir = TempDir::new_private("t2-12-04");
    let manual_reqs = Arc::new(AtomicUsize::new(0));
    let mr_cl = Arc::clone(&manual_reqs);
    let auto_accepted = Arc::new(AtomicUsize::new(0));
    let aa_cl = Arc::clone(&auto_accepted);
    let now = Timestamp::now().as_second();
    let expired_inv = OwnInvite {
        code: FriendInvite::new_code(),
        proof: "deadbeefdeadbeefdeadbeefdeadbeef".to_string(),
        expires: now - 1000,
    };
    let svc = FriendsService::new_with_endpoints(
        Arc::new(Mutex::new(AppSettings {
            friend_invites: vec![expired_inv.clone()],
            ..Default::default()
        })),
        Arc::new(UnixIdentitySeal::new(dir.path())),
        Some(dir.path().to_path_buf()),
        ep.clone(),
        true,
        FriendsCallbacks {
            on_friend_requested: Some(Arc::new(move |_, _| {
                mr_cl.fetch_add(1, Ordering::SeqCst);
            })),
            on_invite_accepted: Some(Arc::new(move |_| {
                aa_cl.fetch_add(1, Ordering::SeqCst);
            })),
            ..Default::default()
        },
    );
    let me = svc.ensure_me().unwrap();

    // Backdated dto.T attempting to match expired invite falls back to manual request
    let mut backdated = FriendNote::new(FriendNoteKind::FriendRequest, "Alice", now - 2000);
    backdated.code = Some(alice.friend_code());
    backdated.request_id = Some(new_guid_n());
    backdated.invite = Some(expired_inv.proof);
    let w_back = FriendNotes::seal(&alice, &me.as_friend(), &backdated).unwrap();
    svc.handle_note_for_test("b1", 0, &w_back);
    assert_eq!(manual_reqs.load(Ordering::SeqCst), 1);

    // Revoke live invite -> returns true, request falls back to manual
    let live_inv = svc.invite_async(true, &c).await.unwrap();
    assert!(svc.revoke_invite(&live_inv.code));
    assert!(!svc.revoke_invite(&live_inv.code));
    let mut revoked_req = FriendNote::new(FriendNoteKind::FriendRequest, "Alice", now);
    revoked_req.code = Some(alice.friend_code());
    revoked_req.request_id = Some(new_guid_n());
    revoked_req.invite = Some(live_inv.proof);
    let w_rev = FriendNotes::seal(&alice, &me.as_friend(), &revoked_req).unwrap();
    svc.handle_note_for_test("b2", 0, &w_rev);
    assert_eq!(manual_reqs.load(Ordering::SeqCst), 2);

    // Single-use redemption: 1st request auto-accepts; 2nd request with same proof falls back to manual
    let live_inv2 = svc.invite_async(true, &c).await.unwrap();
    let bob_redeemer = FriendIdentity::create_in("BobInv", Some(&ep.relay_server), ep.clone()).unwrap();
    let carol_redeemer =
        FriendIdentity::create_in("CarolInv", Some(&ep.relay_server), ep.clone()).unwrap();

    let mut req_first = FriendNote::new(FriendNoteKind::FriendRequest, "BobInv", now);
    req_first.code = Some(bob_redeemer.friend_code());
    req_first.request_id = Some(new_guid_n());
    req_first.invite = Some(live_inv2.proof.clone());
    let w_first = FriendNotes::seal(&bob_redeemer, &me.as_friend(), &req_first).unwrap();
    svc.handle_note_for_test("b3", 0, &w_first);
    for _ in 0..40 {
        if auto_accepted.load(Ordering::SeqCst) == 1 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(15)).await;
    }
    assert_eq!(auto_accepted.load(Ordering::SeqCst), 1);
    assert_eq!(manual_reqs.load(Ordering::SeqCst), 2);
    assert!(svc.invites().iter().all(|i| i.code != live_inv2.code));

    let mut req_second = FriendNote::new(FriendNoteKind::FriendRequest, "CarolInv", now);
    req_second.code = Some(carol_redeemer.friend_code());
    req_second.request_id = Some(new_guid_n());
    req_second.invite = Some(live_inv2.proof);
    let w_second = FriendNotes::seal(&carol_redeemer, &me.as_friend(), &req_second).unwrap();
    svc.handle_note_for_test("b4", 0, &w_second);
    assert_eq!(auto_accepted.load(Ordering::SeqCst), 1);
    assert_eq!(manual_reqs.load(Ordering::SeqCst), 3);
    svc.stop();
}

#[tokio::test]
async fn t2_12_05_friends_service_stranger_isolation_and_stale_age_skew_guards() {
    let dir = TempDir::new_private("t2-12-05");
    let ep = InboxEndpoints::default();
    let stranger = FriendIdentity::create_in("Stranger", None, ep.clone()).unwrap();
    let pal = FriendIdentity::create_in("Pal", None, ep.clone()).unwrap();

    let hits = Arc::new(AtomicUsize::new(0));
    let h_cl = Arc::clone(&hits);
    let inc = move || {
        h_cl.fetch_add(1, Ordering::SeqCst);
    };
    let svc = FriendsService::new_with_endpoints(
        Arc::new(Mutex::new(AppSettings {
            friends: vec![pal.as_friend()],
            ..Default::default()
        })),
        Arc::new(UnixIdentitySeal::new(dir.path())),
        Some(dir.path().to_path_buf()),
        ep,
        true,
        FriendsCallbacks {
            on_files_offered: Some(Arc::new({
                let f = inc.clone();
                move |_, _| f()
            })),
            on_stream_offered: Some(Arc::new({
                let f = inc.clone();
                move |_, _| f()
            })),
            on_waved: Some(Arc::new({
                let f = inc.clone();
                move |_| f()
            })),
            on_chat_received: Some(Arc::new({
                let f = inc.clone();
                move |_, _, _, _| f()
            })),
            on_reaction_received: Some(Arc::new({
                let f = inc.clone();
                move |_, _, _| f()
            })),
            on_profile_received: Some(Arc::new({
                let f = inc.clone();
                move |_| f()
            })),
            on_removed_us: Some(Arc::new({
                let f = inc.clone();
                move |_| f()
            })),
            ..Default::default()
        },
    );
    let me = svc.ensure_me().unwrap();
    let now = Timestamp::now().as_second();

    // Stranger cannot trigger any friend-only callback
    for kind in [
        FriendNoteKind::Files,
        FriendNoteKind::Stream,
        FriendNoteKind::Wave,
        FriendNoteKind::Chat,
        FriendNoteKind::Reaction,
        FriendNoteKind::Profile,
        FriendNoteKind::RemovedYou,
    ] {
        let mut n = FriendNote::new(kind, "Stranger", now);
        n.secret = Some(vec![1u8; 16]);
        n.text = Some(if kind == FriendNoteKind::Reaction { "❤️".into() } else { "hi".into() });
        n.message_id = Some(new_guid_n());
        n.profile = Some(FriendProfile {
            name: "Stranger".into(),
            status: None,
            color: None,
            picture: None,
        });
        let w = FriendNotes::seal(&stranger, &me.as_friend(), &n).unwrap();
        svc.handle_note_for_test(&format!("st-{kind:?}"), 0, &w);
    }
    assert_eq!(hits.load(Ordering::SeqCst), 0);

    // Stale age / timestamp skew guards for friend Pal (PATIENCE = 45s, live_age = min(sender_age, server_age))
    let mut stale_files = FriendNote::new(FriendNoteKind::Files, "Pal", now - 46);
    stale_files.secret = Some(vec![2u8; 16]);
    let w_sf = FriendNotes::seal(&pal, &me.as_friend(), &stale_files).unwrap();
    svc.handle_note_for_test("stale-age", 46, &w_sf); // > PATIENCE (45s)

    let mut skew_wave = FriendNote::new(FriendNoteKind::Wave, "Pal", now + 400);
    skew_wave.text = None;
    let w_sw = FriendNotes::seal(&pal, &me.as_friend(), &skew_wave).unwrap();
    svc.handle_note_for_test("skew-wave", 0, &w_sw); // > MAX_CLOCK_SKEW_SECONDS (300s)

    assert_eq!(hits.load(Ordering::SeqCst), 0);
    svc.stop();
}

#[tokio::test]
async fn t2_12_06_friend_inbox_oversized_ws_frame_abort_and_unsafe_server_reset() {
    // 1. >64 KiB WS frame aborts cleanly and logs error
    let srv = LoopbackInboxServer::start().await;
    srv.set_ws_oversize_on_next_connect(true);
    let ep = InboxEndpoints {
        default_server: srv.base_url(),
        relay_server: srv.base_url(),
    };
    let logged = Arc::new(Mutex::new(Vec::<String>::new()));
    let logged_cl = Arc::clone(&logged);
    let log_notify = Arc::new(Notify::new());
    let ln_cl = Arc::clone(&log_notify);
    let cancel = CancelToken::new();
    let c_cl = cancel.clone();

    let task = tokio::spawn(async move {
        FriendInbox::follow_relay_async(
            "wnf-oversize".to_string(),
            None,
            Some("tok".to_string()),
            ep,
            true,
            Arc::new(|_, _, _| Box::pin(async {})),
            Arc::new(|_| {}),
            None,
            Some(Arc::new(move |msg| {
                logged_cl.lock().unwrap().push(msg.to_string());
                if msg.contains("large") || msg.contains("too big") || msg.contains("too large") {
                    ln_cl.notify_one();
                }
            })),
            c_cl,
        )
        .await;
    });

    tokio::time::timeout(Duration::from_secs(3), log_notify.notified())
        .await
        .unwrap();
    cancel.cancel();
    task.await.unwrap();
    assert!(!logged.lock().unwrap().is_empty());

    // 2. FriendsService startup resets unsafe/loopback friends_server when allow_loopback=false
    let dir = TempDir::new_private("t2-12-06");
    let settings = Arc::new(Mutex::new(AppSettings {
        friends_server: Some("http://127.0.0.1:8080".to_string()),
        friends_relay: false,
        ..Default::default()
    }));
    let svc = FriendsService::new_with_endpoints(
        Arc::clone(&settings),
        Arc::new(UnixIdentitySeal::new(dir.path())),
        Some(dir.path().to_path_buf()),
        InboxEndpoints::default(),
        false,
        FriendsCallbacks::default(),
    );
    let s = settings.lock().unwrap();
    assert!(s.friends_server.is_none());
    assert!(s.friends_relay);
    drop(s);
    svc.stop();
}

#[test]
fn t2_12_07_chat_text_reaction_gif_url_and_guid_rejection_boundaries() {
    assert!(ChatText::clean(Some(&"a".repeat(ChatText::MAX_BYTES + 1))).is_none());
    assert!(ChatText::clean(Some("\u{0000}\u{0007}\t\n")).is_none());

    assert!(ChatReaction::clean(Some("ab")).is_none());
    assert!(ChatReaction::clean(Some("A")).is_none());
    assert!(ChatReaction::clean(Some(" ")).is_none());
    assert!(ChatReaction::clean(Some("👍🏽!")).is_none());

    let bad_gif_urls = [
        None,
        Some(""),
        Some("http://media.giphy.com/media/abc/giphy.gif"),
        Some("https://media.giphy.com:8443/media/abc/giphy.gif"),
        Some("https://user@media.giphy.com/media/abc/giphy.gif"),
        Some("https://127.0.0.1/abc.gif"),
        Some("https://localhost/abc.gif"),
        Some("file:///etc/passwd"),
        Some("https://media.giphy.com.evil.example/abc.gif"),
    ];
    for u in bad_gif_urls {
        assert!(clean_gif_url(u).is_none(), "expected None for {u:?}");
        assert!(from_typed_gif_url(u).is_none(), "expected None for {u:?}");
    }

    // is_guid_n boundaries (32-hex N-format only)
    assert!(is_guid_n(&new_guid_n()));
    assert!(is_guid_n("0123456789abcdef0123456789ABCDEF"));
    let bad_guids = [
        "",
        "0123456789abcdef0123456789abcde",      // 31 chars
        "0123456789abcdef0123456789abcdef0",    // 33 chars
        "01234567-89ab-cdef-0123-456789abcdef", // hyphenated D-format
        "0123456789abcdef0123456789abcdeg",     // non-hex 'g'
        "0123456789abcdef 123456789abcdef",     // whitespace
    ];
    for g in bad_guids {
        assert!(!is_guid_n(g), "expected is_guid_n({g:?}) == false");
    }

    // FriendNotes::open_in rejects invalid message_id / request_id across Chat, Reaction,
    // FriendRequest, FriendResponse, and FriendRequestCancelled (while valid GUID-N succeeds).
    let ep = InboxEndpoints::default();
    let alice = FriendIdentity::create_in("Alice", None, ep.clone()).unwrap();
    let bob = FriendIdentity::create_in("Bob", None, ep.clone()).unwrap();
    let to_bob = bob.as_friend();
    let sent = 1_764_280_000;
    let valid_id = new_guid_n();

    // Control baseline: valid GUID-N opens cleanly for all 5 kinds
    for kind in [
        FriendNoteKind::Chat,
        FriendNoteKind::Reaction,
        FriendNoteKind::FriendRequest,
        FriendNoteKind::FriendResponse,
        FriendNoteKind::FriendRequestCancelled,
    ] {
        let mut n = FriendNote::new(kind, "Alice", sent);
        match kind {
            FriendNoteKind::Chat => {
                n.text = Some("hello".into());
                n.message_id = Some(valid_id.clone());
            }
            FriendNoteKind::Reaction => {
                n.text = Some("❤️".into());
                n.message_id = Some(valid_id.clone());
            }
            FriendNoteKind::FriendRequest => {
                n.code = Some(alice.friend_code());
                n.request_id = Some(valid_id.clone());
            }
            FriendNoteKind::FriendResponse => {
                n.request_id = Some(valid_id.clone());
                n.accepted = Some(true);
            }
            FriendNoteKind::FriendRequestCancelled => {
                n.code = Some(alice.friend_code());
                n.request_id = Some(valid_id.clone());
            }
            _ => unreachable!(),
        }
        let sealed = FriendNotes::seal(&alice, &to_bob, &n).unwrap();
        assert!(
            FriendNotes::open_in(&bob, &sealed, &ep, false).is_some(),
            "control baseline failed for {kind:?}"
        );
    }

    let invalid_ids: [Option<&str>; 5] = [
        None,
        Some(""),
        Some("01234567-89ab-cdef-0123-456789abcdef"),
        Some("zzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzz"),
        Some("0123456789abcdef"),
    ];
    for bad_id in invalid_ids {
        let mut chat = FriendNote::new(FriendNoteKind::Chat, "Alice", sent);
        chat.text = Some("hello".into());
        chat.message_id = bad_id.map(str::to_string);
        let w_chat = FriendNotes::seal(&alice, &to_bob, &chat).unwrap();
        assert!(
            FriendNotes::open_in(&bob, &w_chat, &ep, false).is_none(),
            "Chat accepted invalid message_id {bad_id:?}"
        );

        let mut react = FriendNote::new(FriendNoteKind::Reaction, "Alice", sent);
        react.text = Some("❤️".into());
        react.message_id = bad_id.map(str::to_string);
        let w_react = FriendNotes::seal(&alice, &to_bob, &react).unwrap();
        assert!(
            FriendNotes::open_in(&bob, &w_react, &ep, false).is_none(),
            "Reaction accepted invalid message_id {bad_id:?}"
        );

        let mut req = FriendNote::new(FriendNoteKind::FriendRequest, "Alice", sent);
        req.code = Some(alice.friend_code());
        req.request_id = bad_id.map(str::to_string);
        let w_req = FriendNotes::seal(&alice, &to_bob, &req).unwrap();
        assert!(
            FriendNotes::open_in(&bob, &w_req, &ep, false).is_none(),
            "FriendRequest accepted invalid request_id {bad_id:?}"
        );

        let mut resp = FriendNote::new(FriendNoteKind::FriendResponse, "Alice", sent);
        resp.request_id = bad_id.map(str::to_string);
        resp.accepted = Some(true);
        let w_resp = FriendNotes::seal(&alice, &to_bob, &resp).unwrap();
        assert!(
            FriendNotes::open_in(&bob, &w_resp, &ep, false).is_none(),
            "FriendResponse accepted invalid request_id {bad_id:?}"
        );

        let mut cancel_req = FriendNote::new(FriendNoteKind::FriendRequestCancelled, "Alice", sent);
        cancel_req.code = Some(alice.friend_code());
        cancel_req.request_id = bad_id.map(str::to_string);
        let w_cancel = FriendNotes::seal(&alice, &to_bob, &cancel_req).unwrap();
        assert!(
            FriendNotes::open_in(&bob, &w_cancel, &ep, false).is_none(),
            "FriendRequestCancelled accepted invalid request_id {bad_id:?}"
        );
    }
}

#[test]
fn t2_12_08_chat_store_corrupt_json_recovery() {
    let tmp = TempDir::new_private("t2-12-08");
    let p = tmp.join("chats.json");
    fs::write(&p, "{corrupt json").unwrap();
    let store = ChatStore::open(Some(&p));
    assert_eq!(store.unread_total(), 0);
}

#[test]
fn t2_12_09_friend_profile_oversized_non_image_picture_and_control_chars() {
    let ep = InboxEndpoints::default();
    let alice = FriendIdentity::create_in("Alice", None, ep.clone()).unwrap();
    let bob = FriendIdentity::create_in("Bob", None, ep.clone()).unwrap();

    assert!(!FriendProfile::is_picture(Some(&vec![0xFFu8; FriendProfile::MAX_PICTURE_BYTES + 1])));
    assert!(!FriendProfile::is_picture(Some(b"NOTANIMAGE")));
    assert!(FriendProfile::is_picture(Some(b"\xFF\xD8\xFF\xE0jpeg-data")));
    assert!(FriendProfile::is_picture(Some(b"\x89PNG\r\n\x1a\npng")));

    let mut note = FriendNote::new(FriendNoteKind::Profile, "Alice\x01\x02", 1_764_280_000);
    note.profile = Some(FriendProfile {
        name: "Alice\x01\x02".to_string(),
        status: Some("ok\x00status".to_string()),
        color: Some("not-a-color".to_string()),
        picture: Some(vec![0x00u8; 32]), // non-JPEG/PNG
    });
    let wire = FriendNotes::seal(&alice, &bob.as_friend(), &note).unwrap();
    let (opened, _) = FriendNotes::open_in(&bob, &wire, &ep, false).unwrap();
    let prof = opened.profile.unwrap();
    assert_eq!(prof.name, "Alice");
    assert_eq!(prof.status.as_deref(), Some("okstatus"));
    assert!(prof.color.is_none());
    assert!(prof.picture.is_none());
}

#[test]
fn t2_12_10_wave_limit_backward_clock_jump() {
    let mut waves = WaveLimit::new();
    let t0: Timestamp = "2026-12-01T12:00:00Z".parse().unwrap();
    assert!(waves.allow("f1", t0));

    // Jump clock backwards by 10 minutes: wait() is zero and allow() must NOT wedge
    let t_back = t0.checked_sub(SignedDuration::from_mins(10)).unwrap();
    assert_eq!(waves.wait("f1", t_back), Duration::ZERO);
    assert!(waves.allow("f1", t_back));
    assert_eq!(waves.wait("f1", t_back), WaveLimit::PER_FRIEND);

    // Rate-limit applies normally relative to t_back
    let t_soon = t_back.checked_add(SignedDuration::from_secs(5)).unwrap();
    assert!(!waves.allow("f1", t_soon));
    assert!(waves.wait("f1", t_soon) <= WaveLimit::PER_FRIEND);

    // Advancing 30s after t_back (and after t0) recovers cleanly
    let t_ok = t_back.checked_add(SignedDuration::from_secs(30)).unwrap();
    assert!(waves.allow("f1", t_ok));
}

// ============================================================================
// Feature #13 Boundaries: PhoneShare (T2-13-01 .. T2-13-09)
// ============================================================================

#[tokio::test]
async fn t2_13_01_phone_share_secret_token_wrong_mode_404_405_and_400() {
    holm_core::ensure_rustls_provider();
    let dir = TempDir::new_private("t2-13-01");
    let f = dir.join("a.txt");
    fs::write(&f, b"hello").unwrap();

    let srv = PhoneShare::start(&[f], IpAddr::V4(Ipv4Addr::LOCALHOST), PhoneShareCallbacks::default())
        .await
        .unwrap();
    let port: u16 = srv
        .url()
        .split(':')
        .nth(2)
        .unwrap()
        .split('/')
        .next()
        .unwrap()
        .parse()
        .unwrap();

    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    assert_eq!(
        client.get(format!("http://127.0.0.1:{port}/wrongtoken/")).send().await.unwrap().status(),
        404
    );
    assert_eq!(
        client.get(format!("{}u", srv.url())).send().await.unwrap().status(),
        404
    );
    assert_eq!(
        client.post(format!("{}u", srv.url())).send().await.unwrap().status(),
        405
    );
    assert_eq!(
        client.get(format!("{}f/99", srv.url())).send().await.unwrap().status(),
        404
    );
    assert_eq!(
        client.delete(srv.url()).send().await.unwrap().status(),
        405
    );

    let bad_http = send_raw_http(port, b"GET /bad\r\n\r\n").await;
    assert_eq!(parse_http_status_line(&bad_http), 400);
    srv.stop();
}

#[tokio::test]
async fn t2_13_02_phone_share_upload_before_ask_null_ask_and_declined_cached() {
    holm_core::ensure_rustls_provider();
    let dir = TempDir::new_private("t2-13-02");
    let client = reqwest::Client::builder().no_proxy().build().unwrap();

    // 1. ask == None -> 403
    let srv_null = PhoneShare::start_receiving(
        IpAddr::V4(Ipv4Addr::LOCALHOST),
        dir.path().to_path_buf(),
        Arc::new(TestSharingSystem::with_free_bytes(Some(10_000_000))),
        PhoneShareCallbacks::default(),
    )
    .await
    .unwrap();
    let r_null = client
        .post(format!("{}ask", srv_null.url()))
        .header("X-Session", "sess_null_0123456")
        .header("X-Name", "a.txt")
        .header("X-Count", "1")
        .header("X-Size", "4")
        .send()
        .await
        .unwrap();
    assert_eq!(r_null.status(), 403);
    srv_null.stop();

    // 2. Upload without /ask -> 403; declined /ask -> 403 & cached (ask called once)
    let ask_calls = Arc::new(AtomicUsize::new(0));
    let ac_cl = Arc::clone(&ask_calls);
    let srv = PhoneShare::start_receiving(
        IpAddr::V4(Ipv4Addr::LOCALHOST),
        dir.path().to_path_buf(),
        Arc::new(TestSharingSystem::with_free_bytes(Some(10_000_000))),
        PhoneShareCallbacks {
            ask: Some(Arc::new(move |_| {
                ac_cl.fetch_add(1, Ordering::SeqCst);
                Box::pin(async { false })
            })),
            ..Default::default()
        },
    )
    .await
    .unwrap();

    assert_eq!(
        client
            .post(format!("{}u", srv.url()))
            .header("X-Session", "sess_decl_0123456")
            .header("X-Name", "a.txt")
            .body(b"test".to_vec())
            .send()
            .await
            .unwrap()
            .status(),
        403
    );

    for _ in 0..2 {
        assert_eq!(
            client
                .post(format!("{}ask", srv.url()))
                .header("X-Session", "sess_decl_0123456")
                .header("X-Name", "a.txt")
                .header("X-Count", "1")
                .header("X-Size", "4")
                .send()
                .await
                .unwrap()
                .status(),
            403
        );
    }
    assert_eq!(ask_calls.load(Ordering::SeqCst), 1);
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
    srv.stop();
}

#[tokio::test]
async fn t2_13_03_phone_share_session_file_count_and_byte_quota_and_retirement() {
    holm_core::ensure_rustls_provider();
    let dir = TempDir::new_private("t2-13-03");
    let srv = PhoneShare::start_receiving(
        IpAddr::V4(Ipv4Addr::LOCALHOST),
        dir.path().to_path_buf(),
        Arc::new(TestSharingSystem::with_free_bytes(Some(100_000_000))),
        PhoneShareCallbacks {
            ask: Some(Arc::new(|_| Box::pin(async { true }))),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    let client = reqwest::Client::builder().no_proxy().build().unwrap();

    // Case 1: count=1, size=10, approved X-Name = a.bin
    let s1 = "quota_s1_01234567";
    assert_eq!(
        client
            .post(format!("{}ask", srv.url()))
            .header("X-Session", s1)
            .header("X-Name", "a.bin")
            .header("X-Count", "1")
            .header("X-Size", "10")
            .send()
            .await
            .unwrap()
            .status(),
        200
    );
    // Mismatched first-file name is rejected 403 without consuming the slot
    assert_eq!(
        client.post(format!("{}u", srv.url())).header("X-Session", s1).header("X-Name", "wrong.bin").body(vec![1u8; 1]).send().await.unwrap().status(),
        403
    );
    assert_eq!(
        client.post(format!("{}u", srv.url())).header("X-Session", s1).header("X-Name", "a.bin").body(vec![1u8; 11]).send().await.unwrap().status(),
        403
    );
    assert_eq!(
        client.post(format!("{}u", srv.url())).header("X-Session", s1).header("X-Name", "a.bin").body(vec![1u8; 10]).send().await.unwrap().status(),
        200
    );
    assert_eq!(
        client.post(format!("{}u", srv.url())).header("X-Session", s1).header("X-Name", "b.bin").body(vec![1u8; 1]).send().await.unwrap().status(),
        403
    );
    assert_eq!(
        client.post(format!("{}ask", srv.url())).header("X-Session", s1).header("X-Name", "a.bin").header("X-Count", "1").header("X-Size", "1").send().await.unwrap().status(),
        403
    );

    // Case 2: 2-file split count=2, size=10 -> 7 + 4 rejected, 7 + 3 accepted, 3rd rejected
    let s2 = "quota_s2_01234567";
    assert_eq!(
        client.post(format!("{}ask", srv.url())).header("X-Session", s2).header("X-Name", "f1.bin").header("X-Count", "2").header("X-Size", "10").send().await.unwrap().status(),
        200
    );
    assert_eq!(
        client.post(format!("{}u", srv.url())).header("X-Session", s2).header("X-Name", "f1.bin").body(vec![2u8; 7]).send().await.unwrap().status(),
        200
    );
    assert_eq!(
        client.post(format!("{}u", srv.url())).header("X-Session", s2).header("X-Name", "f2.bin").body(vec![2u8; 4]).send().await.unwrap().status(),
        403
    );
    assert_eq!(
        client.post(format!("{}u", srv.url())).header("X-Session", s2).header("X-Name", "f2.bin").body(vec![2u8; 3]).send().await.unwrap().status(),
        200
    );
    assert_eq!(
        client.post(format!("{}u", srv.url())).header("X-Session", s2).header("X-Name", "f3.bin").body(vec![2u8; 1]).send().await.unwrap().status(),
        403
    );
    srv.stop();
}

#[tokio::test]
async fn t2_13_04_phone_share_session_ip_pinning_from_127_0_0_2() {
    holm_core::ensure_rustls_provider();
    let dir = TempDir::new_private("t2-13-04");
    let srv = PhoneShare::start_receiving(
        IpAddr::V4(Ipv4Addr::LOCALHOST),
        dir.path().to_path_buf(),
        Arc::new(TestSharingSystem::with_free_bytes(Some(100_000_000))),
        PhoneShareCallbacks {
            ask: Some(Arc::new(|_| Box::pin(async { true }))),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    let port: u16 = srv.url().split(':').nth(2).unwrap().split('/').next().unwrap().parse().unwrap();
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    let session = "pinned_sess_01234";

    assert_eq!(
        client
            .post(format!("{}ask", srv.url()))
            .header("X-Session", session)
            .header("X-Count", "1")
            .header("X-Size", "5")
            .send()
            .await
            .unwrap()
            .status(),
        200
    );

    // Send POST /u from 127.0.0.2 with stolen X-Session -> 403
    let sock = TcpSocket::new_v4().unwrap();
    let bind_addr = SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::new(127, 0, 0, 2), 0));
    #[cfg(target_os = "linux")]
    let can_connect = {
        sock.bind(bind_addr)
            .expect("127.0.0.2 bind on Linux loopback");
        true
    };
    #[cfg(not(target_os = "linux"))]
    let can_connect = sock.bind(bind_addr).is_ok();
    if can_connect {
        let mut s = sock
            .connect(SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::LOCALHOST, port)))
            .await
            .unwrap();
        let req = format!(
            "POST /{}/u HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nX-Session: {session}\r\nX-Name: evil.txt\r\nContent-Length: 5\r\nConnection: close\r\n\r\nhello",
            srv.token()
        );
        s.write_all(req.as_bytes()).await.unwrap();
        let mut resp = Vec::new();
        let _ = s.read_to_end(&mut resp).await;
        assert_eq!(parse_http_status_line(&resp), 403);
    }
    assert!(srv.received_files().is_empty());
    srv.stop();
}

#[tokio::test]
async fn t2_13_05_phone_share_per_ip_concurrent_connection_cap_4() {
    let dir = TempDir::new_private("t2-13-05");
    let f = dir.join("a.txt");
    fs::write(&f, b"ok").unwrap();
    let srv = PhoneShare::start(&[f], IpAddr::V4(Ipv4Addr::LOCALHOST), PhoneShareCallbacks::default())
        .await
        .unwrap();
    let port: u16 = srv.url().split(':').nth(2).unwrap().split('/').next().unwrap().parse().unwrap();
    let addr = SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::LOCALHOST, port));

    // Hold 4 open TCP sockets from 127.0.0.1
    let mut held = Vec::new();
    for _ in 0..PhoneShare::MAX_CLIENTS_PER_IP {
        let s = TcpStream::connect(addr).await.unwrap();
        held.push(s);
    }
    tokio::time::sleep(Duration::from_millis(40)).await;

    // 5th socket from 127.0.0.1 is closed without HTTP response
    let mut fifth = TcpStream::connect(addr).await.unwrap();
    fifth
        .write_all(format!("GET /{}/ HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n", srv.token()).as_bytes())
        .await
        .unwrap();
    let mut resp5 = Vec::new();
    let read_res =
        tokio::time::timeout(Duration::from_secs(2), fifth.read_to_end(&mut resp5)).await;
    assert!(
        read_res.is_ok(),
        "5th conn from same IP must close promptly without timing out"
    );
    match read_res.unwrap() {
        Ok(0) => {}
        Err(e)
            if matches!(
                e.kind(),
                std::io::ErrorKind::ConnectionReset | std::io::ErrorKind::BrokenPipe
            ) => {}
        other => panic!("expected immediate EOF or ConnectionReset on 5th connection, got {other:?}"),
    }
    assert!(resp5.is_empty(), "5th conn from same IP must be closed immediately");

    // 127.0.0.2 still succeeds with 200 OK
    let sock2 = TcpSocket::new_v4().unwrap();
    let bind_addr2 = SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::new(127, 0, 0, 2), 0));
    #[cfg(target_os = "linux")]
    let can_connect2 = {
        sock2
            .bind(bind_addr2)
            .expect("127.0.0.2 bind on Linux loopback");
        true
    };
    #[cfg(not(target_os = "linux"))]
    let can_connect2 = sock2.bind(bind_addr2).is_ok();
    if can_connect2 {
        let mut s2 = sock2.connect(addr).await.unwrap();
        s2.write_all(
            format!(
                "GET /{}/ HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n",
                srv.token()
            )
            .as_bytes(),
        )
        .await
        .unwrap();
        let mut resp2 = Vec::new();
        let _ = s2.read_to_end(&mut resp2).await;
        assert_eq!(parse_http_status_line(&resp2), 200);
    }

    drop(held);
    srv.stop();
}

#[tokio::test]
async fn t2_13_06_phone_share_chunked_missing_cl_411_and_invalid_range_416() {
    let dir = TempDir::new_private("t2-13-06");
    let srv_r = PhoneShare::start_receiving(
        IpAddr::V4(Ipv4Addr::LOCALHOST),
        dir.path().to_path_buf(),
        Arc::new(TestSharingSystem::with_free_bytes(Some(100_000_000))),
        PhoneShareCallbacks {
            ask: Some(Arc::new(|_| Box::pin(async { true }))),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    let port_r: u16 = srv_r.url().split(':').nth(2).unwrap().split('/').next().unwrap().parse().unwrap();

    for extra_hdr in ["Transfer-Encoding: chunked\r\nContent-Length: 4\r\n", ""] {
        let raw = format!(
            "POST /{}/u HTTP/1.1\r\nHost: 127.0.0.1:{port_r}\r\nX-Session: sess_411_01234567\r\n{extra_hdr}Connection: close\r\n\r\n",
            srv_r.token()
        );
        let resp = send_raw_http(port_r, raw.as_bytes()).await;
        assert_eq!(parse_http_status_line(&resp), 411);
    }
    srv_r.stop();

    // 416 Range Not Satisfiable
    let f = dir.join("rng.bin");
    fs::write(&f, vec![0xAAu8; 1000]).unwrap();
    let srv_s = PhoneShare::start(&[f], IpAddr::V4(Ipv4Addr::LOCALHOST), PhoneShareCallbacks::default())
        .await
        .unwrap();
    let port_s: u16 = srv_s.url().split(':').nth(2).unwrap().split('/').next().unwrap().parse().unwrap();

    for bad_range in ["bytes=0-1,2-3", "bytes=1000-1001", "bytes=-0"] {
        let raw = format!(
            "GET /{}/f/0 HTTP/1.1\r\nHost: 127.0.0.1:{port_s}\r\nRange: {bad_range}\r\nConnection: close\r\n\r\n",
            srv_s.token()
        );
        let resp = send_raw_http(port_s, raw.as_bytes()).await;
        assert_eq!(parse_http_status_line(&resp), 416, "range={bad_range}");
    }
    srv_s.stop();
}

#[tokio::test]
async fn t2_13_07_phone_share_filename_traversal_and_partial_upload_cleanup() {
    holm_core::ensure_rustls_provider();
    let dir = TempDir::new_private("t2-13-07");
    let inbox = dir.join("inbox");
    fs::create_dir_all(&inbox).unwrap();

    let srv = PhoneShare::start_receiving(
        IpAddr::V4(Ipv4Addr::LOCALHOST),
        inbox.clone(),
        Arc::new(TestSharingSystem::with_free_bytes(Some(100_000_000))),
        PhoneShareCallbacks {
            ask: Some(Arc::new(|_| Box::pin(async { true }))),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    let port: u16 = srv.url().split(':').nth(2).unwrap().split('/').next().unwrap().parse().unwrap();
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    let session = "sess_trav_0123456";

    assert_eq!(
        client
            .post(format!("{}ask", srv.url()))
            .header("X-Session", session)
            .header("X-Name", "../../evil.txt")
            .header("X-Count", "2")
            .header("X-Size", "200000")
            .send()
            .await
            .unwrap()
            .status(),
        200
    );

    // 1. Path traversal X-Name saves strictly inside inbox as evil.txt
    assert_eq!(
        client
            .post(format!("{}u", srv.url()))
            .header("X-Session", session)
            .header("X-Name", "../../evil.txt")
            .body(b"safe".to_vec())
            .send()
            .await
            .unwrap()
            .status(),
        200
    );
    assert!(inbox.join("evil.txt").exists());
    assert!(!dir.path().join("evil.txt").exists());

    // 2. Half-upload TCP drop deletes partial file and omits from received_files
    let mut s = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let head = format!(
        "POST /{}/u HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nX-Session: {session}\r\nX-Name: partial.txt\r\nContent-Length: 100000\r\n\r\n",
        srv.token()
    );
    s.write_all(head.as_bytes()).await.unwrap();
    s.write_all(&vec![0xABu8; 5000]).await.unwrap();
    s.flush().await.unwrap();
    // A .txt follow-up: 2.9.2 refuses a dangerous or extensionless file behind a safe approved first name.
    let partial_path = inbox.join("partial.txt");
    let create_deadline = tokio::time::Instant::now() + Duration::from_secs(1);
    while !partial_path.exists() && tokio::time::Instant::now() < create_deadline {
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    assert!(partial_path.exists(), "partial.txt should exist mid-upload");
    drop(s);

    let cleanup_deadline = tokio::time::Instant::now() + Duration::from_secs(1);
    while partial_path.exists() && tokio::time::Instant::now() < cleanup_deadline {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert!(!partial_path.exists());
    assert_eq!(srv.received_files().len(), 1);
    srv.stop();
}

#[tokio::test]
async fn t2_13_08_phone_share_deleted_offered_file_410_and_max_sessions_32_cap() {
    holm_core::ensure_rustls_provider();
    let dir = TempDir::new_private("t2-13-08");
    let f = dir.join("gone.txt");
    fs::write(&f, b"bye").unwrap();

    let srv_s = PhoneShare::start(
        std::slice::from_ref(&f),
        IpAddr::V4(Ipv4Addr::LOCALHOST),
        PhoneShareCallbacks::default(),
    )
    .await
    .unwrap();
    fs::remove_file(&f).unwrap();
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    assert_eq!(
        client.get(format!("{}f/0", srv_s.url())).send().await.unwrap().status(),
        410
    );
    srv_s.stop();

    // MaxSessions = 32 cap
    let inbox = dir.join("inbox");
    fs::create_dir_all(&inbox).unwrap();
    let srv_r = PhoneShare::start_receiving(
        IpAddr::V4(Ipv4Addr::LOCALHOST),
        inbox,
        Arc::new(TestSharingSystem::with_free_bytes(Some(100_000_000))),
        PhoneShareCallbacks {
            ask: Some(Arc::new(|_| Box::pin(async { true }))),
            ..Default::default()
        },
    )
    .await
    .unwrap();

    // One address holds at most MAX_SESSIONS_PER_IP sessions (2.9.2), so the 32 come from four addresses.
    let client_from = |last: u8| {
        reqwest::Client::builder()
            .no_proxy()
            .local_address(IpAddr::V4(Ipv4Addr::new(127, 0, 0, last)))
            .build()
            .unwrap()
    };
    let mut made = 0;
    for last in 1..=4u8 {
        let from = client_from(last);
        for _ in 0..PhoneShare::MAX_SESSIONS_PER_IP {
            let ask = from
                .post(format!("{}ask", srv_r.url()))
                .header("X-Session", format!("session_cap_{made:04}"))
                .header("X-Count", "1")
                .header("X-Size", "1");
            if made == PhoneShare::MAX_SESSIONS {
                break;
            }
            assert_eq!(ask.send().await.unwrap().status(), 200, "session {made}");
            made += 1;
        }
        if last == 1 {
            // The 11th session from one address is refused.
            let r11 = from
                .post(format!("{}ask", srv_r.url()))
                .header("X-Session", "session_cap_ip11")
                .header("X-Count", "1")
                .header("X-Size", "1")
                .send()
                .await
                .unwrap();
            assert_eq!(r11.status(), 403);
        }
    }
    assert_eq!(made, PhoneShare::MAX_SESSIONS);
    let r33 = client_from(5)
        .post(format!("{}ask", srv_r.url()))
        .header("X-Session", "session_cap_0099")
        .header("X-Count", "1")
        .header("X-Size", "1")
        .send()
        .await
        .unwrap();
    assert_eq!(r33.status(), 403);
    srv_r.stop();
}

#[tokio::test]
async fn t2_13_09_phone_share_oversized_header_16kb_bad_session_id_and_507_low_disk() {
    holm_core::ensure_rustls_provider();
    let dir = TempDir::new_private("t2-13-09");
    let srv = PhoneShare::start_receiving(
        IpAddr::V4(Ipv4Addr::LOCALHOST),
        dir.path().to_path_buf(),
        Arc::new(TestSharingSystem::with_free_bytes(Some(100))),
        PhoneShareCallbacks {
            ask: Some(Arc::new(|_| Box::pin(async { true }))),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    let port: u16 = srv.url().split(':').nth(2).unwrap().split('/').next().unwrap().parse().unwrap();
    let client = reqwest::Client::builder().no_proxy().build().unwrap();

    // 1. Oversized HTTP header > 16 KiB closes connection
    let mut big_hdr = format!("GET /{}/ HTTP/1.1\r\nX-Pad: ", srv.token());
    big_hdr.push_str(&"a".repeat(PhoneShare::MAX_HEADER + 128));
    let resp_big = send_raw_http(port, big_hdr.as_bytes()).await;
    assert!(resp_big.is_empty());

    // 2. Short or invalid X-Session -> 403
    for bad_sid in ["short", "bad$session_id_01234"] {
        assert_eq!(
            client
                .post(format!("{}ask", srv.url()))
                .header("X-Session", bad_sid)
                .header("X-Count", "1")
                .header("X-Size", "5")
                .send()
                .await
                .unwrap()
                .status(),
            403
        );
    }

    // 3. 507 Insufficient Storage when free bytes < content_length + 50 MiB
    let ok_sid = "sess_507_01234567";
    assert_eq!(
        client
            .post(format!("{}ask", srv.url()))
            .header("X-Session", ok_sid)
            .header("X-Name", "big.bin")
            .header("X-Count", "1")
            .header("X-Size", "200")
            .send()
            .await
            .unwrap()
            .status(),
        200
    );
    assert_eq!(
        client
            .post(format!("{}u", srv.url()))
            .header("X-Session", ok_sid)
            .header("X-Name", "big.bin")
            .body(vec![0u8; 200])
            .send()
            .await
            .unwrap()
            .status(),
        507
    );
    srv.stop();
}

// ============================================================================
// Feature #14 Boundaries: AccountVault, Firebase, AccountService, Sync (T2-14-01 .. T2-14-08)
// ============================================================================

#[test]
fn t2_14_01_account_vault_wrong_password_cross_uid_cross_section_and_1bit_tamper() {
    let keys = AccountKeys::derive("lena@example.com", "Correct-Pass");
    let wrong_keys = AccountKeys::derive("lena@example.com", "Wrong-Pass");
    let dk = AccountVault::new_data_key();
    let wrapped = AccountVault::wrap_data_key(&keys, "uid-1", dk.as_slice()).unwrap();

    assert!(matches!(
        AccountVault::unwrap_data_key(&wrong_keys, "uid-1", &wrapped),
        Err(VaultError::AuthenticationFailed)
    ));
    assert!(matches!(
        AccountVault::unwrap_data_key(&keys, "uid-2", &wrapped),
        Err(VaultError::AuthenticationFailed)
    ));

    let sealed = AccountVault::seal_section(&dk, "uid-1", "profile", b"secret").unwrap();
    assert!(AccountVault::open_section(&dk, "uid-1", "settings", &sealed).is_err());
    assert!(AccountVault::open_section(&dk, "uid-2", "profile", &sealed).is_err());

    // Tamper nonce, tag, ciphertext bytes
    let raw = URL_SAFE_NO_PAD
        .decode(sealed.strip_prefix("v1.").unwrap())
        .unwrap();
    for pos in [0usize, 12, raw.len() - 1] {
        let mut flipped = raw.clone();
        flipped[pos] ^= 0x01;
        let bad = format!("v1.{}", URL_SAFE_NO_PAD.encode(&flipped));
        assert!(AccountVault::open_section(&dk, "uid-1", "profile", &bad).is_err());
    }

    assert!(matches!(
        AccountVault::open(dk.as_slice(), "v2.AAAA", "ctx"),
        Err(VaultError::UnknownFormat)
    ));
    assert!(matches!(
        AccountVault::open(
            dk.as_slice(),
            &format!("v1.{}", URL_SAFE_NO_PAD.encode([0u8; 27])),
            "ctx"
        ),
        Err(VaultError::TooShort)
    ));
}

#[test]
fn t2_14_02_account_vault_firestore_rule_constraints_parity() {
    let keys = AccountKeys::derive("rule@example.com", "Pass123!");
    let dk = AccountVault::new_data_key();
    let wrapped = AccountVault::wrap_data_key(&keys, "uid-1", dk.as_slice()).unwrap();
    assert!(wrapped.starts_with(AccountVault::PREFIX));
    assert!(wrapped.len() <= 200);
    assert!(wrapped[3..].bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'));

    let sec = AccountVault::seal_section(&dk, "uid-1", "settings", br#"{"Animations":true}"#).unwrap();
    assert!(sec.starts_with(AccountVault::PREFIX));
    assert!(sec.len() <= 900_000);
    assert!(sec[3..].bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'));
}

#[tokio::test]
async fn t2_14_03_firebase_client_error_codes_redirect_302_not_found_and_4_retries_fail() {
    let srv = LoopbackFirebaseServer::start().await;
    let client =
        FirebaseClient::with_endpoints_for_tests("k", "p", srv.endpoints(), true).unwrap();

    for (code, expected_wrong_login) in [
        ("EMAIL_EXISTS", false),
        ("INVALID_LOGIN_CREDENTIALS", true),
        ("WEAK_PASSWORD : Password should be at least 6 characters", false),
        ("TOO_MANY_ATTEMPTS_TRY_LATER", false),
    ] {
        srv.push_scripted_response(ScriptedResponse::json(
            400,
            serde_json::json!({ "error": { "message": code } }).to_string(),
        ));
        let err = client.sign_in("a@b.com", "sec").await.unwrap_err();
        assert_eq!(err.is_wrong_login(), expected_wrong_login, "code={code}");
    }

    // 302 redirect is NOT followed and surfaces code "302"
    srv.push_scripted_response(
        ScriptedResponse::status(302).with_header("Location", "https://evil.example/"),
    );
    let redir_err = client.sign_in("a@b.com", "sec").await.unwrap_err();
    assert_eq!(redir_err.code.as_deref(), Some("302"));

    // 404 NOT_FOUND on get_doc -> Ok(None)
    let sess = client.sign_up("a@b.com", "sec").await.unwrap();
    assert!(client.get_doc("users/uid/sync/missing", &sess.id_token).await.unwrap().is_none());

    // 4 consecutive FAILED_PRECONDITION retries bound cleanly in AccountService::sync_async
    let dir = TempDir::new_private("t2-14-03");
    let _ro = ReadOnlyGuard::new(false);
    let set = Arc::new(Mutex::new(AppSettings::default()));
    let fr = FriendsService::new_with_endpoints(
        Arc::clone(&set),
        Arc::new(UnixIdentitySeal::new(dir.path())),
        Some(dir.path().to_path_buf()),
        InboxEndpoints::default(),
        false,
        FriendsCallbacks::default(),
    );
    let svc = AccountService::new(
        Arc::clone(&set),
        Arc::new(Mutex::new(AchievementBook::new(None))),
        fr,
        Arc::new(UnixIdentitySeal::new(dir.path())),
        dir.path().to_path_buf(),
        AccountCallbacks::default(),
        Some(client),
    )
    .unwrap();
    svc.sign_up_async("race@example.com", "Pass123!").await.unwrap();

    // Mutate a synced setting and fail 4 PATCHes -> bounded to 4 attempts, stays signed in
    {
        let mut guard = set.lock().unwrap();
        guard.animations = !guard.animations;
    }
    let before_patches = srv
        .recorded_requests()
        .iter()
        .filter(|r| r.method == "PATCH")
        .count();
    srv.set_fail_patch_precondition_count(4);
    svc.on_local_change();
    svc.sync_async().await;
    let after_patches = srv
        .recorded_requests()
        .iter()
        .filter(|r| r.method == "PATCH")
        .count();
    assert_eq!(after_patches - before_patches, 4);
    assert!(svc.signed_in());
    assert!(!svc.syncing());

    // Fail 3 PATCHes -> 4th attempt succeeds
    srv.set_fail_patch_precondition_count(3);
    svc.sync_async().await;
    let after_recover_patches = srv
        .recorded_requests()
        .iter()
        .filter(|r| r.method == "PATCH")
        .count();
    assert!(after_recover_patches >= after_patches + 4);
    assert!(svc.problem().is_none());
}

#[tokio::test]
async fn t2_14_04_account_service_fatal_errors_sign_out_and_network_error_preserves_session() {
    let _ro = ReadOnlyGuard::new(false);

    for fatal in [
        "TOKEN_EXPIRED",
        "INVALID_REFRESH_TOKEN",
        "USER_NOT_FOUND",
        "USER_DISABLED",
    ] {
        let srv = LoopbackFirebaseServer::start().await;
        let dir = TempDir::new_private("t2-14-04-fatal");
        let set = Arc::new(Mutex::new(AppSettings::default()));
        let fr = FriendsService::new_with_endpoints(
            Arc::clone(&set),
            Arc::new(UnixIdentitySeal::new(dir.path())),
            Some(dir.path().to_path_buf()),
            InboxEndpoints::default(),
            false,
            FriendsCallbacks::default(),
        );
        let fb =
            FirebaseClient::with_endpoints_for_tests("k", "p", srv.endpoints(), true).unwrap();
        let svc = AccountService::new(
            Arc::clone(&set),
            Arc::new(Mutex::new(AchievementBook::new(None))),
            fr,
            Arc::new(UnixIdentitySeal::new(dir.path())),
            dir.path().to_path_buf(),
            AccountCallbacks::default(),
            Some(fb),
        )
        .unwrap();
        svc.sign_up_async("fatal@example.com", "Pass123!").await.unwrap();
        assert!(dir.join("account.json").exists());
        svc.stop();

        // Reload from disk so session_async must use /token refresh
        let fr2 = FriendsService::new_with_endpoints(
            Arc::clone(&set),
            Arc::new(UnixIdentitySeal::new(dir.path())),
            Some(dir.path().to_path_buf()),
            InboxEndpoints::default(),
            false,
            FriendsCallbacks::default(),
        );
        let fb2 =
            FirebaseClient::with_endpoints_for_tests("k", "p", srv.endpoints(), true).unwrap();
        let svc2 = AccountService::new(
            set,
            Arc::new(Mutex::new(AchievementBook::new(None))),
            fr2,
            Arc::new(UnixIdentitySeal::new(dir.path())),
            dir.path().to_path_buf(),
            AccountCallbacks::default(),
            Some(fb2),
        )
        .unwrap();
        assert!(svc2.signed_in());

        srv.set_force_refresh_error(Some(fatal));
        svc2.sync_async().await;
        assert!(!svc2.signed_in(), "fatal={fatal} must sign out");
        assert!(!dir.join("account.json").exists(), "fatal={fatal} must delete account.json");
    }

    // Network outage preserves session and sets problem()
    let mut srv_net = LoopbackFirebaseServer::start().await;
    let dir_net = TempDir::new_private("t2-14-04-net");
    let set_net = Arc::new(Mutex::new(AppSettings::default()));
    let fr_net = FriendsService::new_with_endpoints(
        Arc::clone(&set_net),
        Arc::new(UnixIdentitySeal::new(dir_net.path())),
        Some(dir_net.path().to_path_buf()),
        InboxEndpoints::default(),
        false,
        FriendsCallbacks::default(),
    );
    let fb_net =
        FirebaseClient::with_endpoints_for_tests("k", "p", srv_net.endpoints(), true).unwrap();
    let svc_net = AccountService::new(
        set_net,
        Arc::new(Mutex::new(AchievementBook::new(None))),
        fr_net,
        Arc::new(UnixIdentitySeal::new(dir_net.path())),
        dir_net.path().to_path_buf(),
        AccountCallbacks::default(),
        Some(fb_net),
    )
    .unwrap();
    svc_net.sign_up_async("net@example.com", "Pass123!").await.unwrap();
    srv_net.shutdown();
    svc_net.sync_async().await;
    assert!(svc_net.signed_in());
    assert!(svc_net.problem().is_some());
    assert!(dir_net.join("account.json").exists());
}

#[test]
fn t2_14_05_account_file_corrupt_recovery_and_unix_identity_symlink_perm_rejections() {
    let dir = TempDir::new_private("t2-14-05");
    let acc_path = dir.join("account.json");
    fs::write(&acc_path, "{bad json").unwrap();
    let af = AccountFile::load(&acc_path);
    assert!(af.uid.is_none());

    // Missing secret.key -> unprotect fails without creating secret.key
    let uip_missing = UnixIdentityPlatform::new(dir.join("missing"));
    assert!(uip_missing.unprotect(&[0x01; 32], b"Holm account").is_err());
    assert!(!dir.join("missing/secret.key").exists());

    // Wrong length secret.key (31 / 33 bytes)
    let bad_len_dir = dir.join("badlen");
    fs::create_dir_all(&bad_len_dir).unwrap();
    for len in [31usize, 33] {
        let kp = bad_len_dir.join("secret.key");
        fs::write(&kp, vec![0xAAu8; len]).unwrap();
        SecurityGuards::set_private_permissions(&kp);
        let uip = UnixIdentityPlatform::new(&bad_len_dir);
        assert!(uip.protect(b"a", b"b").is_err());
        fs::remove_file(&kp).unwrap();
    }

    #[cfg(unix)]
    {
        use std::os::unix::fs::{PermissionsExt, symlink};
        // Broad permissions (0644, 0640) rejected
        let perm_dir = dir.join("perm");
        fs::create_dir_all(&perm_dir).unwrap();
        let uip_perm = UnixIdentityPlatform::new(&perm_dir);
        let _ = uip_perm.protect(b"hi", b"ent").unwrap();
        for mode in [0o644u32, 0o640u32] {
            fs::set_permissions(perm_dir.join("secret.key"), fs::Permissions::from_mode(mode)).unwrap();
            assert!(uip_perm.protect(b"hi", b"ent").is_err());
        }

        // Symlinked secret.key rejected
        let sym_dir = dir.join("sym");
        fs::create_dir_all(&sym_dir).unwrap();
        let target = dir.join("real.key");
        fs::write(&target, [9u8; 32]).unwrap();
        fs::set_permissions(&target, fs::Permissions::from_mode(0o600)).unwrap();
        symlink(&target, sym_dir.join("secret.key")).unwrap();
        assert!(UnixIdentityPlatform::new(&sym_dir).protect(b"a", b"b").is_err());

        // Symlinked parent directory rejected
        let link_parent = dir.join("link_parent");
        symlink(&perm_dir, &link_parent).unwrap();
        assert!(UnixIdentityPlatform::new(&link_parent).protect(b"a", b"b").is_err());
    }
}

#[test]
fn t2_14_06_unix_identity_wrong_entropy_version_02_and_short_envelope() {
    let dir = TempDir::new_private("t2-14-06");
    let uip = UnixIdentityPlatform::new(dir.path());
    let sealed = uip.protect(b"pkcs8-bytes", FriendsService::KEY_ENTROPY).unwrap();

    // Wrong entropy ("Holm account" vs "WinNotch friends key")
    assert!(uip.unprotect(&sealed, AccountService::ENTROPY).is_err());

    // Version 0x02 rejected
    let mut v2 = sealed.clone();
    v2[0] = 0x02;
    assert!(uip.unprotect(&v2, FriendsService::KEY_ENTROPY).is_err());

    // < 29 bytes rejected
    assert!(uip.unprotect(&sealed[..28], FriendsService::KEY_ENTROPY).is_err());
}

#[test]
fn t2_14_07_settings_sync_note_local_changes_ignores_local_churn() {
    let mut state = SyncState::default();
    let baseline = SettingsSync::capture(&AppSettings::default());
    SettingsSync::note_local_changes(&mut state, baseline, 1000);

    // Changing only local fields (friends_since, notch_position) produces no stamp bump
    let local_churn = AppSettings {
        friends_since: Some(999_999),
        notch_position: Some(0.25),
        ..Default::default()
    };
    let cap_churn = SettingsSync::capture(&local_churn);
    SettingsSync::note_local_changes(&mut state, cap_churn, 2000);
    assert!(state.settings_stamps.values().all(|&t| t != 2000));

    // Changing synced ClockStyle bumps stamp to 3000
    let synced_change = AppSettings {
        clock_style: "bold".to_string(),
        ..local_churn
    };
    let cap_sync = SettingsSync::capture(&synced_change);
    SettingsSync::note_local_changes(&mut state, cap_sync, 3000);
    assert_eq!(state.settings_stamps.get("ClockStyle"), Some(&3000));
}

#[test]
fn t2_14_08_friends_sync_skips_garbage_and_prunes_old_removed() {
    // Since 2.9.2 friends sync keeps only real P-256 friend keys.
    let valid_key = holm_core::sharing::crypto::base64url_encode(
        &holm_core::sharing::crypto::export_p256_spki_der(
            &holm_core::sharing::crypto::generate_p256_keypair().unwrap(),
        )
        .unwrap(),
    );
    let now_ms = 2_000_000_000_000i64;
    let mut state = SyncState {
        friends_removed: BTreeMap::from([
            ("expired-key".to_string(), now_ms - FriendsSync::ONE_YEAR_MS - 1),
            ("fresh-key".to_string(), now_ms - 1000),
        ]),
        ..Default::default()
    };
    let remote = FriendsPayload {
        friends: vec![
            SyncedFriend {
                name: "MissingKey".to_string(),
                topic: "wnf-a".to_string(),
                key: String::new(),
                ..Default::default()
            },
            SyncedFriend {
                name: "MissingTopic".to_string(),
                topic: String::new(),
                key: "k2".to_string(),
                ..Default::default()
            },
            SyncedFriend {
                name: "Valid".to_string(),
                topic: "wnf-valid".to_string(),
                key: valid_key.clone(),
                added: now_ms - 500,
                ..Default::default()
            },
        ],
        removed: BTreeMap::from([(
            "remote-expired".to_string(),
            now_ms - FriendsSync::ONE_YEAR_MS - 10,
        )]),
    };

    let (friends, payload, _) = FriendsSync::merge(&[], &mut state, Some(&remote), now_ms);
    assert_eq!(friends.len(), 1);
    assert_eq!(friends[0].key, valid_key);
    assert!(!payload.removed.contains_key("expired-key"));
    assert!(!payload.removed.contains_key("remote-expired"));
    assert!(payload.removed.contains_key("fresh-key"));
}

// ============================================================================
// Feature #15 Boundaries: holm-gif Hardened GIF Handling (T2-15-01 .. T2-15-09)
// ============================================================================

#[test]
fn t2_15_01_gif_inspector_canvas_over_2048_and_0x0_rejection() {
    let golden = load_golden_crypto();
    let over = hex::decode(golden["gif"]["rejected"][0]["hex"].as_str().unwrap()).unwrap();
    assert!(GifInspector::check(&over).is_none());
    assert!(GifDecoder::decode(&over, 320, 120).is_none());

    // 0x0 canvas with no valid frame rects
    let zero_empty = b"GIF89a\x00\x00\x00\x00\x00\x00\x00\x3B";
    assert!(GifInspector::check(zero_empty).is_none());
    assert!(GifDecoder::decode(zero_empty, 320, 120).is_none());
}

#[test]
fn t2_15_02_gif_inspector_1000_frame_and_120m_pixel_work_bomb_cap() {
    let golden = load_golden_crypto();
    let capped = golden["gif"]["trimmed_or_capped"].as_array().unwrap();

    let over_1000 = hex::decode(capped[1]["input_hex"].as_str().unwrap()).unwrap();
    let insp_1000 = GifInspector::check(&over_1000).unwrap();
    assert_eq!(insp_1000.frames, 1000);
    let dec_1000 = GifDecoder::decode(&over_1000, 320, 120).unwrap();
    assert!(dec_1000.frames.len() <= 120);

    let bomb = hex::decode(capped[2]["input_hex"].as_str().unwrap()).unwrap();
    // Since 2.9.2 a 2048x2048 canvas is over the limit: refused, no longer capped.
    assert!(GifInspector::check(&bomb).is_none());
    assert!(GifDecoder::decode(&bomb, 320, 120).is_none());
}

#[test]
fn t2_15_03_gif_inspector_bad_lzw_codesize_unknown_block_truncated_gct_and_empty() {
    let golden = load_golden_crypto();
    for case in golden["gif"]["rejected"].as_array().unwrap() {
        let bytes = hex::decode(case["hex"].as_str().unwrap()).unwrap();
        assert!(GifInspector::check(&bytes).is_none());
        assert!(GifDecoder::decode(&bytes, 320, 120).is_none());
    }
}

#[test]
fn t2_15_04_gif_inspector_zero_dimension_lsd_fallback_to_frame_bounds() {
    // LSD width=0, height=0, with valid 16x16 frame at (0,0)
    let mut gif = Vec::new();
    gif.extend_from_slice(b"GIF89a");
    gif.extend_from_slice(&0u16.to_le_bytes());
    gif.extend_from_slice(&0u16.to_le_bytes());
    gif.push(0x80); // 2-color GCT
    gif.push(0);
    gif.push(0);
    gif.extend_from_slice(&[255, 0, 0, 0, 0, 0]);
    gif.extend_from_slice(&[0x2C, 0, 0, 0, 0, 16, 0, 16, 0, 0]);
    let mut enc = weezl::encode::Encoder::new(weezl::BitOrder::Lsb, 2);
    let comp = enc.encode(&vec![0u8; 256]).unwrap();
    gif.push(2);
    gif.push(comp.len() as u8);
    gif.extend_from_slice(&comp);
    gif.push(0);
    gif.push(0x3B);

    let insp = GifInspector::check(&gif).unwrap();
    assert_eq!((insp.width, insp.height, insp.frames), (16, 16, 1));
    let dec = GifDecoder::decode(&gif, 320, 120).unwrap();
    assert_eq!((dec.width, dec.height), (16, 16));
}

/// Opaque-box `GifCache::with_folder` unsafe-URL rejection, corrupt cached-file cleanup,
/// and offline missing behavior.
///
/// Note on opaque-box scope: `GifCache::with_test_client` and `GifSearch::with_test_client`
/// are `#[cfg(test)] pub(crate)`. Live HTTP download caps (`>10 MiB` header/stream), 3-redirect
/// limit, redirect SSRF blocking, `200 OK` non-GIF content-smuggling rejection, `0o600` disk
/// writes, `KEEP_FILES = 150` pruning, and `GifSearch` HTTP `401`/`403`/`5xx` mapping reside
/// in `holm-gif`'s unit suite (`crates/holm-gif/src/cache.rs:625-989`,
/// `crates/holm-gif/src/search.rs:253-404`).
#[tokio::test]
async fn t2_15_05_gif_cache_rejects_unsafe_urls_offline_missing_and_corrupt_disk_cleanup() {
    let dir = TempDir::new_private("t2-15-05");
    let cache = GifCache::with_folder(dir.path().to_path_buf());

    // Unsafe URLs rejected immediately
    for bad in [
        "http://media.giphy.com/media/abc/giphy.gif",
        "https://127.0.0.1/abc.gif",
        "https://media.giphy.com.evil.example/abc.gif",
    ] {
        assert!(cache.load(bad, 320, 120).await.is_none(), "url={bad}");
    }

    // Corrupt cached file is deleted when load attempts it (when online & writable)
    let _ro = ReadOnlyGuard::new(false);
    let url = "https://media.giphy.com/media/corrupt123/giphy.gif";
    let p = cache.file_for(url);
    fs::write(&p, b"GIF89aCORRUPT").unwrap();
    assert!(p.exists());
    assert!(cache.load(url, 320, 120).await.is_none());
    assert!(!p.exists(), "corrupt disk file must be cleaned up");

    // Offline missing URL returns None without creating file
    cache.set_offline(true);
    assert!(cache.load(url, 320, 120).await.is_none());
    assert!(!p.exists());
}

/// Opaque-box `GifCache::with_folder` + `ReadOnlyGuard` verification: read-only mode
/// suppresses deletion of corrupt cached GIF files on disk.
///
/// See `crates/holm-gif/src/cache.rs:678-794` for live HTTP redirect SSRF & hop-limit tests
/// (requiring `#[cfg(test)] pub(crate)` `GifCache::with_test_client`).
#[tokio::test]
async fn t2_15_06_gif_cache_readonly_suppresses_disk_write_and_delete() {
    let _ro = ReadOnlyGuard::enabled();
    let dir = TempDir::new_private("t2-15-06");
    let cache = GifCache::with_folder(dir.path().to_path_buf());
    let url = "https://media.giphy.com/media/rotest/giphy.gif";
    let p = cache.file_for(url);
    fs::write(&p, b"GIF89aCORRUPT").unwrap();

    // Even on corrupt disk file, ReadOnly mode must not delete it
    assert!(cache.load(url, 320, 120).await.is_none());
    assert!(p.exists());
}

/// Opaque-box `GifDecoder::decode_with_options` cancellation flag and `MAX_BYTES` (16 MiB)
/// subsampling budget enforcement.
///
/// See `crates/holm-gif/src/cache.rs:704-730` for live HTTP `200 OK` non-GIF content-smuggling
/// download rejection (requiring `#[cfg(test)] pub(crate)` `GifCache::with_test_client`).
#[test]
fn t2_15_07_gif_decoder_cancellation_and_over_max_bytes_budget() {
    let gif = minimal_1x1_gif();
    let cancel = AtomicBool::new(true);
    assert!(
        GifDecoder::decode_with_options(
            &gif,
            DecodeOptions {
                max_side: 320,
                max_frames: 120,
                format: PixelFormat::Rgba8Premul,
                cancel: Some(&cancel),
            }
        )
        .is_none()
    );

    // 1024x1024 frame = 4 MiB per frame; 10 frames would be 40 MiB > MAX_BYTES (16 MiB) -> subsampled <= 4
    let mut big = Vec::new();
    big.extend_from_slice(b"GIF89a");
    big.extend_from_slice(&1024u16.to_le_bytes());
    big.extend_from_slice(&1024u16.to_le_bytes());
    big.push(0x80);
    big.push(0);
    big.push(0);
    big.extend_from_slice(&[0, 0, 0, 255, 255, 255]);
    let mut enc = weezl::encode::Encoder::new(weezl::BitOrder::Lsb, 2);
    let comp = enc.encode(&vec![0u8; 1024 * 1024]).unwrap();
    for _ in 0..10 {
        big.extend_from_slice(&[0x2C, 0, 0, 0, 0, 0, 4, 0, 4, 0]);
        big.push(2);
        for chunk in comp.chunks(255) {
            big.push(chunk.len() as u8);
            big.extend_from_slice(chunk);
        }
        big.push(0);
    }
    big.push(0x3B);

    let dec = GifDecoder::decode(&big, 1024, 120).unwrap();
    assert!(dec.bytes <= GifDecoder::MAX_BYTES);
    assert!(dec.frames.len() <= 4);
}

#[test]
fn t2_15_08_gif_search_key_precedence_and_parse_filters_untrusted_urls() {
    let mut s = AppSettings::default();
    assert_eq!(GifSearch::key(&s).as_deref(), GifSearch::built_in_key());
    s.gif_search_key = Some("  user-giphy-key  ".to_string());
    assert_eq!(GifSearch::key(&s).as_deref(), Some("user-giphy-key"));

    let payload = serde_json::json!({
        "data": [
            {
                "images": {
                    "fixed_height": { "url": "https://media.giphy.com/media/ok1/giphy.gif" },
                    "fixed_height_small": { "url": "https://media2.giphy.com/media/ok1/100.gif", "width": "120", "height": "90" }
                }
            },
            {
                "images": {
                    "fixed_height": { "url": "http://media.giphy.com/media/insecure/giphy.gif" },
                    "fixed_height_small": { "url": "https://evil.example/x.gif", "width": 50, "height": 50 }
                }
            },
            {
                "images": {
                    "fixed_height": { "url": "https://media.giphy.com.evil.example/spoof.gif" },
                    "fixed_height_small": { "url": "https://127.0.0.1/x.gif" }
                }
            }
        ]
    })
    .to_string();
    let parsed = GifSearch::parse(&payload);
    assert_eq!(parsed.len(), 1);
    assert_eq!(parsed[0].url, "https://media.giphy.com/media/ok1/giphy.gif");
    assert_eq!(parsed[0].preview, "https://media2.giphy.com/media/ok1/100.gif");
    assert_eq!(parsed[0].width, 120.0);
    assert_eq!(parsed[0].height, 90.0);

    assert!(GifSearch::parse("not json").is_empty());
}

#[test]
fn t2_15_09_gif_decoder_subblock_truncated_or_codesize_0_rejected() {
    // codeSize = 0
    let code_zero = vec![
        b'G', b'I', b'F', b'8', b'9', b'a', 1, 0, 1, 0, 0x80, 0, 0, 0, 0, 0, 255, 255, 255, 0x2C,
        0, 0, 0, 0, 1, 0, 1, 0, 0, 0x00, 0x02, 0x44, 0x01, 0x00, 0x3B,
    ];
    assert!(GifInspector::check(&code_zero).is_none());
    assert!(GifDecoder::decode(&code_zero, 320, 120).is_none());

    // Sub-block declares length 10 with only 2 bytes remaining
    let trunc_sub = vec![
        b'G', b'I', b'F', b'8', b'9', b'a', 1, 0, 1, 0, 0x80, 0, 0, 0, 0, 0, 255, 255, 255, 0x2C,
        0, 0, 0, 0, 1, 0, 1, 0, 0, 0x02, 0x0A, 0x44, 0x01,
    ];
    assert!(GifInspector::check(&trunc_sub).is_none());
    assert!(GifDecoder::decode(&trunc_sub, 320, 120).is_none());
}

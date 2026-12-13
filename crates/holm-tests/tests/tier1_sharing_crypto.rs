//! Opaque-box Tier 1 (happy-path) E2E test suite for Features #10–#15 & Deferred M2 checks.
//!
//! Covers:
//! - Feature #10 (`T1-10-01`..`T1-10-06`): `ShareCode`, `RelayLink`, `SecureChannel`
//! - Feature #11 (`T1-11-01`..`T1-11-06`): `NearbyService`, `FileTransfer`, `ScreenStream`
//! - Feature #12 (`T1-12-01`..`T1-12-07`): `Friends`, `FriendInvite`, `Chat`, `SendLater`, `Waves`
//! - Feature #13 (`T1-13-01`..`T1-13-06`): `PhoneShare` LAN server & `LanAddress`
//! - Feature #14 (`T1-14-01`..`T1-14-06`): `AccountKeys`, `AccountVault`, `AccountSync`, `FirebaseClient`, `AccountService`
//! - Feature #15 (`T1-15-01`..`T1-15-06`): `holm-gif` (`GifInspector`, `GifDecoder`, `GifCache`, `GifPlaybackState`)
//! - Deferred M2 (`T1-M2-DEF-01`..`T1-M2-DEF-02`): `UniquePath`, `SettingsSync`, `AchievementsSync`, `SafeDnsResolver` HTTP loopback checks

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use holm_core::account::{
    AccountCallbacks, AccountFile, AccountKeys, AccountService, AccountVault, AchievementsSync,
    FirebaseClient, FriendsSync, IdentityStep, IdentitySync, ProfilePayload, ProfileSync,
    SettingsPayload, SettingsSync, SyncSections, SyncState,
};
use holm_core::security::SafeDnsResolver;
use holm_core::settings::{AppSettings, Friend, QueuedSend};
use holm_core::sharing::{
    CancelToken, ChatReaction, ChatState, ChatStore, ChatText, FileTransfer, FriendActivity,
    FriendExt, FriendIdentity, FriendInbox, FriendInvite, FriendMessage, FriendNote,
    FriendNoteKind, FriendNotes, FriendProfile, FriendsCallbacks, FriendsService, IdentitySeal as _,
    InboxEndpoints, InviteResult, LanAddress, LanCandidate, LanInterfaceType, NearbyService,
    OwnDevice, OwnDevices, PhoneRequest, PhoneShare, PhoneShareCallbacks, RelayLink,
    SecureChannel, SendLater, ShareCode, StreamHost, StreamProtocol, TransferTimeouts, WaveLimit,
    clean_gif_url, from_typed_gif_url, new_guid_n,
};
use holm_core::tools::achievements::{AchievementBook, AchievementData};
use holm_gif::{GifCache, GifDecoder, GifInspector, GifPlaybackState, PixelFormat};
use holm_tests::{
    EnvVarGuard, LoopbackFirebaseServer, LoopbackGuard, LoopbackHttpServer, LoopbackInboxServer,
    LoopbackTcpServer, ReadOnlyGuard, ScriptedResponse, TempDir, TestSharingSystem,
    UnixIdentitySeal, load_golden_crypto,
};
use jiff::Timestamp;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, UdpSocket};
use tokio::sync::Notify;

// ============================================================================
// Helpers
// ============================================================================

async fn tcp_secure_channel_pair(key: &[u8; 32]) -> (SecureChannel, SecureChannel) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let (client_res, server_res) = tokio::join!(
        tokio::net::TcpStream::connect(addr),
        listener.accept()
    );
    let client_stream = client_res.unwrap();
    let (server_stream, _) = server_res.unwrap();
    let a = SecureChannel::new(client_stream, key, true, Some("654321".into()), true).unwrap();
    let b = SecureChannel::new(server_stream, key, false, Some("654321".into()), true).unwrap();
    (a, b)
}

fn minimal_1x1_gif(r: u8, g: u8, b: u8) -> Vec<u8> {
    vec![
        b'G', b'I', b'F', b'8', b'9', b'a', 1, 0, 1, 0, 0x80, 0, 0, r, g, b, 0, 0, 0, 0x2C, 0, 0,
        0, 0, 1, 0, 1, 0, 0, 0x02, 0x02, 0x44, 0x01, 0x00, 0x3B,
    ]
}

fn encode_lzw_indices(min_code_size: u8, indices: &[u8]) -> Vec<u8> {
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

fn build_multi_frame_gif(width: u16, height: u16, frame_count: usize, delay_cs: u16) -> Vec<u8> {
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

// ============================================================================
// Feature #10: ShareCode, RelayLink, SecureChannel (T1-10-01 .. T1-10-06)
// ============================================================================

#[test]
fn t1_10_01_share_code_round_trip_500_samples_and_try_find() {
    for _ in 0..500 {
        let secret = ShareCode::new_secret();
        let code = ShareCode::format(&secret).unwrap();
        assert!(code.starts_with("WN-"));
        assert_eq!(code.len(), 33);
        let parts: Vec<&str> = code.split('-').collect();
        assert_eq!(parts.len(), 6);
        assert_eq!(parts[0], "WN");
        for p in &parts[1..=4] {
            assert_eq!(p.len(), 5);
        }
        assert_eq!(parts[5].len(), 6);

        let noisy = format!("Hey, grab this via {} right now!", code.to_ascii_lowercase());
        let (parsed_secret, parsed_code) = ShareCode::try_find(Some(&noisy)).unwrap();
        assert_eq!(parsed_secret, secret);
        assert_eq!(parsed_code, code);
    }

    let golden = load_golden_crypto();
    for case in golden["share_code"]["cases"].as_array().unwrap() {
        let secret = hex::decode(case["secret_hex"].as_str().unwrap()).unwrap();
        let formatted = ShareCode::format(&secret).unwrap();
        assert_eq!(formatted, case["formatted_code"].as_str().unwrap());
        assert_eq!(
            hex::encode(ShareCode::key(&secret).unwrap().as_slice()),
            case["transfer_key_hex"].as_str().unwrap()
        );
        assert_eq!(
            hex::encode(ShareCode::relay_token(&secret).unwrap()),
            case["relay_token_hex"].as_str().unwrap()
        );
    }
}

#[test]
fn t1_10_02_share_code_key_separation_and_determinism() {
    let s1 = [0x11u8; ShareCode::SECRET_LENGTH];
    let s2 = [0x22u8; ShareCode::SECRET_LENGTH];

    let k1a = ShareCode::key(&s1).unwrap();
    let k1b = ShareCode::key(&s1).unwrap();
    let r1a = ShareCode::relay_token(&s1).unwrap();
    let r1b = ShareCode::relay_token(&s1).unwrap();

    assert_eq!(k1a.len(), 32);
    assert_eq!(r1a.len(), 32);
    assert_eq!(k1a.as_slice(), k1b.as_slice());
    assert_eq!(r1a, r1b);
    assert_ne!(k1a.as_slice(), r1a.as_slice());

    let k2 = ShareCode::key(&s2).unwrap();
    let r2 = ShareCode::relay_token(&s2).unwrap();
    assert_ne!(k1a.as_slice(), k2.as_slice());
    assert_ne!(r1a, r2);
}

#[tokio::test]
#[allow(clippy::await_holding_lock)]
async fn t1_10_03_relay_link_loopback_handshake_piping_and_unbuffered_leftover() {
    let _lg = LoopbackGuard::enabled();
    let secret = ShareCode::new_secret();
    let token = ShareCode::relay_token(&secret).unwrap();
    let token_hex = hex::encode(token);

    let cancel = CancelToken::new();

    // 1. Direct single-connection unbuffered leftover check: "ok\nEARLY_BYTE" in one write
    let srv_single = LoopbackTcpServer::bind().await.unwrap();
    let port_single = srv_single.port();
    let tok_hex_cl = token_hex.clone();
    let single_task = tokio::spawn(async move {
        let (mut sock, _) = srv_single.accept().await.unwrap();
        let mut buf = [0u8; 256];
        let n = sock.read(&mut buf).await.unwrap();
        let line = std::str::from_utf8(&buf[..n]).unwrap();
        assert!(line.starts_with(&format!("please relay {tok_hex_cl} for side ")));
        assert!(line.ends_with('\n'));
        sock.write_all(b"ok\nEARLY_BYTE").await.unwrap();
        sock.flush().await.unwrap();
        sock
    });
    let mut single_stream = RelayLink::connect("127.0.0.1", port_single, &token, &cancel)
        .await
        .unwrap();
    let mut direct_early = [0u8; 10];
    single_stream.read_exact(&mut direct_early).await.unwrap();
    assert_eq!(&direct_early, b"EARLY_BYTE");
    drop(single_stream);
    let _ = single_task.await.unwrap();

    // 2. Deterministic two-client relay pipe preserving unbuffered "EARLY_BYTE" on s2 -> c2
    let srv = LoopbackTcpServer::bind().await.unwrap();
    let port = srv.port();
    let s1_accepted = Arc::new(Notify::new());
    let s1_accepted_srv = Arc::clone(&s1_accepted);

    let relay_task = tokio::spawn(async move {
        let (mut s1, _) = srv.accept().await.unwrap();
        s1_accepted_srv.notify_one();
        let (mut s2, _) = srv.accept().await.unwrap();

        let mut buf1 = [0u8; 256];
        let n1 = s1.read(&mut buf1).await.unwrap();
        let line1 = std::str::from_utf8(&buf1[..n1]).unwrap().to_string();
        assert!(line1.starts_with(&format!("please relay {token_hex} for side ")));
        assert!(line1.ends_with('\n'));

        let mut buf2 = [0u8; 256];
        let n2 = s2.read(&mut buf2).await.unwrap();
        let line2 = std::str::from_utf8(&buf2[..n2]).unwrap().to_string();
        assert!(line2.starts_with(&format!("please relay {token_hex} for side ")));
        assert_ne!(line1, line2);

        // Send ok\n to c1 (s1) and ok\n + leftover peer bytes to c2 (s2)
        s1.write_all(b"ok\n").await.unwrap();
        s2.write_all(b"ok\nEARLY_BYTE").await.unwrap();
        s1.flush().await.unwrap();
        s2.flush().await.unwrap();

        let (mut r1, mut w1) = s1.into_split();
        let (mut r2, mut w2) = s2.into_split();
        let f1 = tokio::io::copy(&mut r1, &mut w2);
        let f2 = tokio::io::copy(&mut r2, &mut w1);
        let _ = tokio::join!(f1, f2);
    });

    let c1_handle = tokio::spawn({
        let c = cancel.clone();
        async move { RelayLink::connect("127.0.0.1", port, &token, &c).await }
    });
    // Wait until s1 is accepted before starting c2 so c1 -> s1 and c2 -> s2 deterministically.
    s1_accepted.notified().await;
    let c2_handle = tokio::spawn({
        let c = cancel.clone();
        async move { RelayLink::connect("127.0.0.1", port, &token, &c).await }
    });

    let mut c1 = c1_handle.await.unwrap().unwrap();
    let mut c2 = c2_handle.await.unwrap().unwrap();

    // c2 (wired to s2) must immediately observe "EARLY_BYTE" without loss
    let mut early = [0u8; 10];
    c2.read_exact(&mut early).await.unwrap();
    assert_eq!(&early, b"EARLY_BYTE");

    // Pipe "PING" from c1 -> c2 and "PONG" from c2 -> c1 deterministically
    c1.write_all(b"PING").await.unwrap();
    c1.flush().await.unwrap();
    let mut ping = [0u8; 4];
    c2.read_exact(&mut ping).await.unwrap();
    assert_eq!(&ping, b"PING");

    c2.write_all(b"PONG").await.unwrap();
    c2.flush().await.unwrap();
    let mut pong = [0u8; 4];
    c1.read_exact(&mut pong).await.unwrap();
    assert_eq!(&pong, b"PONG");

    drop(c1);
    drop(c2);
    relay_task.await.unwrap();
}

#[tokio::test]
#[allow(clippy::await_holding_lock)]
async fn t1_10_04_relay_link_localhost_ipv4_first_and_connect_with_retry() {
    let _lg = LoopbackGuard::enabled();
    let token = [0x42u8; 32];
    let cancel = CancelToken::new();

    // Test connect_with_patience against "localhost"
    let srv = LoopbackTcpServer::bind().await.unwrap();
    let port = srv.port();
    let srv_task = tokio::spawn(async move { srv.accept_and_exchange(b"ok\n").await.unwrap() });
    let s = RelayLink::connect_with_patience(
        "localhost",
        port,
        &token,
        Duration::from_secs(2),
        &cancel,
    )
    .await
    .unwrap();
    drop(s);
    let _ = srv_task.await.unwrap();

    // Test connect_with_retry recovering after initial transient connection refused
    let probe = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let retry_port = probe.local_addr().unwrap().port();
    drop(probe);

    let binder = tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(120)).await;
        let l = TcpListener::bind(("127.0.0.1", retry_port)).await.unwrap();
        let (mut sock, _) = l.accept().await.unwrap();
        let mut buf = [0u8; 256];
        let _ = sock.read(&mut buf).await;
        sock.write_all(b"ok\n").await.unwrap();
    });

    let retried = RelayLink::connect_with_retry(
        "127.0.0.1",
        retry_port,
        &token,
        Duration::from_secs(3),
        Duration::from_millis(40),
        &cancel,
    )
    .await
    .unwrap();
    drop(retried);
    binder.await.unwrap();
}

#[tokio::test]
async fn t1_10_05_secure_channel_bidirectional_empty_short_and_1mib_frames() {
    let key = [0x99u8; 32];
    let (a, b) = tcp_secure_channel_pair(&key).await;

    assert_eq!(a.verification_code(), Some("654321"));
    assert!(a.is_authenticated());
    assert!(b.is_authenticated());

    let max_payload = vec![0x5Au8; SecureChannel::MAX_PLAINTEXT];

    // A -> B: empty, UTF-8, 1 MiB
    a.send(b"").await.unwrap();
    a.send("hello 🌍".as_bytes()).await.unwrap();
    a.send(&max_payload).await.unwrap();

    assert_eq!(b.receive().await.unwrap(), b"");
    assert_eq!(b.receive().await.unwrap(), "hello 🌍".as_bytes());
    assert_eq!(b.receive().await.unwrap(), max_payload);

    // B -> A via RecvHalf
    let a_recv = a.recv_half();
    b.send(b"reply-1").await.unwrap();
    b.send(b"").await.unwrap();
    assert_eq!(a_recv.receive().await.unwrap(), b"reply-1");
    assert_eq!(a_recv.receive().await.unwrap(), b"");

    a.close().await;
    b.close().await;
}

#[tokio::test]
async fn t1_10_06_secure_channel_golden_frame_round_trip_over_tcp() {
    let golden = load_golden_crypto();
    let chan_v = &golden["secure_channel"];
    let key = hex::decode(chan_v["key_hex"].as_str().unwrap()).unwrap();
    let frame0 = &chan_v["frames"][0];
    let frame1 = &chan_v["frames"][1];
    let frame2 = &chan_v["frames"][2];

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let (c_res, s_res) = tokio::join!(tokio::net::TcpStream::connect(addr), listener.accept());
    let mut raw_peer = c_res.unwrap();
    let (chan_stream, _) = s_res.unwrap();

    // Server side is responder (initiator=false): receives dir=1 frames, sends dir=2 frame
    let responder = SecureChannel::new(chan_stream, &key, false, None, false).unwrap();
    assert!(!responder.is_authenticated());
    assert_eq!(responder.verification_code(), None);

    let wire0 = hex::decode(frame0["wire_frame_hex"].as_str().unwrap()).unwrap();
    let wire1 = hex::decode(frame1["wire_frame_hex"].as_str().unwrap()).unwrap();
    raw_peer.write_all(&wire0).await.unwrap();
    raw_peer.write_all(&wire1).await.unwrap();
    assert_eq!(
        responder.receive().await.unwrap(),
        hex::decode(frame0["plaintext_hex"].as_str().unwrap()).unwrap()
    );
    assert_eq!(
        responder.receive().await.unwrap(),
        hex::decode(frame1["plaintext_hex"].as_str().unwrap()).unwrap()
    );

    let pt2 = hex::decode(frame2["plaintext_hex"].as_str().unwrap()).unwrap();
    let expected_wire2 = hex::decode(frame2["wire_frame_hex"].as_str().unwrap()).unwrap();
    responder.send(&pt2).await.unwrap();
    let mut got_wire2 = vec![0u8; expected_wire2.len()];
    raw_peer.read_exact(&mut got_wire2).await.unwrap();
    assert_eq!(got_wire2, expected_wire2);
}

// ============================================================================
// Feature #11: NearbyService, FileTransfer, ScreenStream (T1-11-01 .. T1-11-06)
// ============================================================================

#[tokio::test]
async fn t1_11_01_nearby_service_loopback_udp_discovery_and_bye_removal() {
    let sock_a = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let port_a = sock_a.local_addr().unwrap().port();
    let sock_b = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let port_b = sock_b.local_addr().unwrap().port();
    drop(sock_a);
    drop(sock_b);

    let sys = Arc::new(TestSharingSystem::default());
    let svc_a = Arc::new(NearbyService::new(
        "Alice-PC",
        port_a,
        vec![SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), port_b)],
        sys.clone(),
    ));
    let svc_b = Arc::new(NearbyService::new(
        "Bob-PC",
        port_b,
        vec![SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), port_a)],
        sys,
    ));

    let changed = Arc::new(AtomicUsize::new(0));
    let changed_cl = Arc::clone(&changed);
    svc_a.set_on_peers_changed(Some(Arc::new(move || {
        changed_cl.fetch_add(1, Ordering::SeqCst);
    })));

    svc_a.start().unwrap();
    svc_b.start().unwrap();
    assert!(svc_a.is_running());
    assert!(svc_b.is_running());
    assert!(svc_a.tcp_port().is_some());

    let cancel = CancelToken::new();
    for _ in 0..10 {
        svc_a.refresh(&cancel).await;
        if !svc_a.peers().is_empty() && !svc_b.peers().is_empty() {
            break;
        }
    }

    let peers_a = svc_a.peers();
    assert_eq!(peers_a.len(), 1);
    assert_eq!(peers_a[0].id, svc_b.id());
    assert_eq!(peers_a[0].name, "Bob-PC");
    assert!(!peers_a[0].authenticated);
    assert!(changed.load(Ordering::SeqCst) >= 1);

    // Self-exclusion: neither peer lists itself
    assert!(!peers_a.iter().any(|p| p.id == svc_a.id()));
    assert!(!svc_b.peers().iter().any(|p| p.id == svc_b.id()));

    // Stop broadcasts "bye", removing Bob from Alice's peer list
    svc_b.stop();
    for _ in 0..20 {
        if svc_a.peers().is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    assert!(svc_a.peers().is_empty());
    svc_a.stop();
}

#[tokio::test]
async fn t1_11_02_nearby_service_live_ecdh_sas_match_and_incoming_channel() {
    let sock_a = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let port_a = sock_a.local_addr().unwrap().port();
    let sock_b = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let port_b = sock_b.local_addr().unwrap().port();
    drop(sock_a);
    drop(sock_b);

    let sys = Arc::new(TestSharingSystem::default());
    let svc_a = Arc::new(NearbyService::new(
        "Alice-PC",
        port_a,
        vec![SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), port_b)],
        sys.clone(),
    ));
    let svc_b = Arc::new(NearbyService::new(
        "Bob-PC",
        port_b,
        vec![SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), port_a)],
        sys,
    ));

    let received = Arc::new(Mutex::new(None::<(String, String)>));
    let recv_cl = Arc::clone(&received);
    let done = Arc::new(Notify::new());
    let done_cl = Arc::clone(&done);
    svc_b.set_incoming(Some(Arc::new(move |ch, remote_name| {
        let recv_cl = Arc::clone(&recv_cl);
        let done_cl = Arc::clone(&done_cl);
        Box::pin(async move {
            let sas = ch.verification_code().unwrap_or("").to_string();
            let offer = ch.receive().await.unwrap();
            let parsed = FileTransfer::parse_offer_frame(&offer).unwrap();
            *recv_cl.lock().unwrap() = Some((sas, format!("{remote_name}:{}", parsed.sender)));
            ch.send(b"ack-sas").await.unwrap();
            done_cl.notify_one();
        })
    })));

    svc_a.start().unwrap();
    svc_b.start().unwrap();
    let cancel = CancelToken::new();
    for _ in 0..10 {
        svc_a.refresh(&cancel).await;
        if !svc_a.peers().is_empty() {
            break;
        }
    }

    let bob_peer = svc_a.peers().into_iter().next().expect("discovered Bob");
    // Non-Offer first frame must be rejected cleanly by NearbyService (HOLM-SEC-005).
    let chan_bad = NearbyService::connect(&bob_peer, &cancel).await.unwrap();
    let _ = chan_bad.send(b"not-an-offer").await;
    assert!(chan_bad.receive().await.is_err());

    let chan_a = NearbyService::connect(&bob_peer, &cancel).await.unwrap();
    assert!(!chan_a.is_authenticated());
    let sas_a = chan_a.verification_code().unwrap().to_string();
    assert_eq!(sas_a.len(), 6);
    assert!(sas_a.chars().all(|c| c.is_ascii_digit()));

    let mut offer_frame = vec![FileTransfer::OFFER];
    offer_frame.extend_from_slice(br#"{"Sender":"Alice-PC","Files":[{"Name":"hello.txt","Size":1}]}"#);
    chan_a.send(&offer_frame).await.unwrap();
    assert_eq!(chan_a.receive().await.unwrap(), b"ack-sas");
    tokio::time::timeout(Duration::from_secs(3), done.notified())
        .await
        .unwrap();

    let (sas_b, tag) = received.lock().unwrap().clone().unwrap();
    assert_eq!(sas_a, sas_b);
    assert_eq!(tag, "127.0.0.1:Alice-PC");

    svc_a.stop();
    svc_b.stop();
}

#[tokio::test]
async fn t1_11_03_file_transfer_multifile_empty_file_progress_and_unique_path() {
    let dir = TempDir::new_private("t1-11-03");
    let src_dir = dir.join("src");
    let dst_dir = dir.join("dst");
    fs::create_dir_all(&src_dir).unwrap();
    fs::create_dir_all(&dst_dir).unwrap();

    let big_bytes: Vec<u8> = (0..(300 * 1024)).map(|i| (i % 251) as u8).collect();
    let big_path = src_dir.join("notes.txt");
    let empty_path = src_dir.join("empty.bin");
    fs::write(&big_path, &big_bytes).unwrap();
    fs::write(&empty_path, b"").unwrap();

    // Deferred M2 check: FileTransfer::unique_path
    fs::write(dst_dir.join("notes.txt"), b"existing").unwrap();
    let u1 = FileTransfer::unique_path(&dst_dir, "notes.txt").unwrap();
    assert_eq!(u1.file_name().unwrap().to_str().unwrap(), "notes (1).txt");
    fs::write(&u1, b"existing-1").unwrap();
    let u2 = FileTransfer::unique_path(&dst_dir, "notes.txt").unwrap();
    assert_eq!(u2.file_name().unwrap().to_str().unwrap(), "notes (2).txt");

    fs::write(dst_dir.join("README"), b"x").unwrap();
    assert_eq!(
        FileTransfer::unique_path(&dst_dir, "README")
            .unwrap()
            .file_name()
            .unwrap()
            .to_str()
            .unwrap(),
        "README (1)"
    );
    fs::write(dst_dir.join("dot."), b"x").unwrap();
    assert_eq!(
        FileTransfer::unique_path(&dst_dir, "dot.")
            .unwrap()
            .file_name()
            .unwrap()
            .to_str()
            .unwrap(),
        "dot (1)"
    );

    let (sender_ch, recv_ch) = tcp_secure_channel_pair(&[0x1Au8; 32]).await;
    let cancel = CancelToken::new();
    let send_prog = Arc::new(Mutex::new(Vec::<f64>::new()));
    let sp_cl = Arc::clone(&send_prog);
    let sp_cb: holm_core::sharing::file_transfer::ProgressCallback = Arc::new(move |p| {
        sp_cl.lock().unwrap().push(p);
    });

    let recv_prog = Arc::new(Mutex::new(Vec::<f64>::new()));
    let rp_cl = Arc::clone(&recv_prog);
    let rp_cb: holm_core::sharing::file_transfer::ProgressCallback = Arc::new(move |p| {
        rp_cl.lock().unwrap().push(p);
    });

    let seen_offer = Arc::new(Mutex::new(None));
    let so_cl = Arc::clone(&seen_offer);
    let dst_c = dst_dir.clone();
    let recv_task = tokio::spawn(async move {
        FileTransfer::receive_async(
            &recv_ch,
            Box::new(move |offer, _| {
                Box::pin(async move {
                    *so_cl.lock().unwrap() = Some(offer);
                    true
                })
            }),
            &dst_c,
            Some(&rp_cb),
            &cancel,
        )
        .await
    });

    let cancel_s = CancelToken::new();
    let sent_ok = FileTransfer::send_async(
        &sender_ch,
        "Alice",
        &[big_path, empty_path],
        Some(&sp_cb),
        &cancel_s,
        false,
    )
    .await
    .unwrap();
    assert!(sent_ok);

    let saved = recv_task.await.unwrap().unwrap().expect("accepted");
    assert_eq!(saved.len(), 2);
    assert_eq!(saved[0].file_name().unwrap().to_str().unwrap(), "notes (2).txt");
    assert_eq!(saved[1].file_name().unwrap().to_str().unwrap(), "empty.bin");
    assert_eq!(fs::read(&saved[0]).unwrap(), big_bytes);
    assert!(fs::read(&saved[1]).unwrap().is_empty());

    let offer = seen_offer.lock().unwrap().clone().unwrap();
    assert_eq!(offer.sender, "Alice");
    assert!(!offer.is_text);
    assert_eq!(offer.total_bytes(), big_bytes.len() as i64);

    assert_eq!(send_prog.lock().unwrap().last().copied(), Some(1.0));
    assert_eq!(recv_prog.lock().unwrap().last().copied(), Some(1.0));
}

#[tokio::test]
async fn t1_11_04_file_transfer_beamed_text_and_decline_flow() {
    let dir = TempDir::new_private("t1-11-04");
    let src = dir.join("clip.txt");
    let clip_dir = dir.join("clipboard");
    let decl_dir = dir.join("declined");
    fs::create_dir_all(&clip_dir).unwrap();
    fs::create_dir_all(&decl_dir).unwrap();
    fs::write(&src, b"Beamed text payload").unwrap();

    // 1. Beamed text
    let (s_ch, r_ch) = tcp_secure_channel_pair(&[0x2Bu8; 32]).await;
    let clip_c = clip_dir.clone();
    let other_dir = dir.join("other");
    let seen_is_text = Arc::new(AtomicBool::new(false));
    let sit_cl = Arc::clone(&seen_is_text);
    let r_task = tokio::spawn(async move {
        let c = CancelToken::new();
        FileTransfer::receive_with_options(
            &r_ch,
            Box::new(move |offer, _| {
                Box::pin(async move {
                    sit_cl.store(offer.is_text, Ordering::SeqCst);
                    true
                })
            }),
            Box::new(move |offer| if offer.is_text { clip_c.clone() } else { other_dir }),
            None,
            Arc::new(TestSharingSystem::default()),
            TransferTimeouts::default(),
            &c,
        )
        .await
    });
    let ok = FileTransfer::send_async(
        &s_ch,
        "Alice",
        std::slice::from_ref(&src),
        None,
        &CancelToken::new(),
        true,
    )
    .await
    .unwrap();
    assert!(ok);
    let saved = r_task.await.unwrap().unwrap().unwrap();
    assert!(seen_is_text.load(Ordering::SeqCst));
    assert!(saved[0].starts_with(&clip_dir));
    assert_eq!(fs::read(&saved[0]).unwrap(), b"Beamed text payload");

    // 2. Decline flow
    let (s2, r2) = tcp_secure_channel_pair(&[0x2Cu8; 32]).await;
    let decl_c = decl_dir.clone();
    let r2_task = tokio::spawn(async move {
        let c = CancelToken::new();
        FileTransfer::receive_async(
            &r2,
            Box::new(|_, _| Box::pin(async { false })),
            &decl_c,
            None,
            &c,
        )
        .await
    });
    let sent = FileTransfer::send_async(&s2, "Alice", &[src], None, &CancelToken::new(), false)
        .await
        .unwrap();
    assert!(!sent);
    assert!(r2_task.await.unwrap().unwrap().is_none());
    assert_eq!(fs::read_dir(&decl_dir).unwrap().count(), 0);
}

#[tokio::test]
async fn t1_11_05_file_transfer_delayed_decision_1500ms_without_deadlock() {
    let dir = TempDir::new_private("t1-11-05");
    let src = dir.join("delayed.bin");
    let dst = dir.join("out");
    fs::create_dir_all(&dst).unwrap();
    fs::write(&src, b"delayed-transfer-bytes").unwrap();

    let (s_ch, r_ch) = tcp_secure_channel_pair(&[0x3Du8; 32]).await;
    let dst_c = dst.clone();
    let r_task = tokio::spawn(async move {
        let c = CancelToken::new();
        FileTransfer::receive_async(
            &r_ch,
            Box::new(|_, _| {
                Box::pin(async {
                    tokio::time::sleep(Duration::from_millis(1500)).await;
                    true
                })
            }),
            &dst_c,
            None,
            &c,
        )
        .await
    });

    let ok = FileTransfer::send_async(&s_ch, "Alice", &[src], None, &CancelToken::new(), false)
        .await
        .unwrap();
    assert!(ok);
    let saved = r_task.await.unwrap().unwrap().unwrap();
    assert_eq!(fs::read(&saved[0]).unwrap(), b"delayed-transfer-bytes");
}

#[tokio::test]
async fn t1_11_06_screen_stream_paced_frames_ack_alive_end_fit_within_and_next_quality() {
    assert_eq!(StreamProtocol::fit_within(1920, 1080, 1280), (1280, 720));
    assert_eq!(StreamProtocol::fit_within(800, 600, 1280), (800, 600));
    assert_eq!(StreamProtocol::next_quality(60, 100.0), 63);
    assert_eq!(StreamProtocol::next_quality(60, 800.0), 50);

    let (host_ch, viewer_ch) = tcp_secure_channel_pair(&[0x4Eu8; 32]).await;
    let host = StreamHost::new();
    let changed = Arc::new(AtomicUsize::new(0));
    let ch_cl = Arc::clone(&changed);
    host.set_on_viewers_changed(Some(Arc::new(move || {
        ch_cl.fetch_add(1, Ordering::SeqCst);
    })));

    let received_frames = Arc::new(Mutex::new(Vec::<Vec<u8>>::new()));
    let rf_cl = Arc::clone(&received_frames);
    let viewer_task = tokio::spawn(async move {
        let c = CancelToken::new();
        StreamProtocol::watch_async(
            &viewer_ch,
            move |jpeg| {
                rf_cl.lock().unwrap().push(jpeg.to_vec());
            },
            Duration::from_secs(8),
            &c,
        )
        .await
    });

    let (watch, paced) = StreamProtocol::answer_async(&host_ch, &CancelToken::new())
        .await
        .unwrap();
    assert!(watch);
    assert!(paced);

    host.add("v1", "Bob", host_ch, paced);
    assert!(host.has("v1"));
    assert_eq!(host.names(), vec!["Bob".to_string()]);

    // Wait for pace_loop to send PACED and mark viewer ready
    for _ in 0..100 {
        if host.any_ready() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }

    let frame_a = b"\xFF\xD8\xFF\xE0FRAME_A".to_vec();
    let frame_b = b"\xFF\xD8\xFF\xE0FRAME_B".to_vec();

    host.publish(&frame_a);
    for _ in 0..100 {
        if host.receipts() >= 1 && host.any_ready() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(host.receipts(), 1);

    host.publish(&frame_b);
    for _ in 0..100 {
        if host.receipts() >= 2 && host.any_ready() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(host.receipts(), 2);

    // Wait > ALIVE_EVERY (3s) and publish identical frame_b -> sends ALIVE ('K'), not duplicate frame_b
    tokio::time::sleep(StreamProtocol::ALIVE_EVERY + Duration::from_millis(120)).await;
    host.publish(&frame_b);
    tokio::time::sleep(Duration::from_millis(60)).await;

    host.shutdown().await;
    let ended_cleanly = viewer_task.await.unwrap().unwrap();
    assert!(ended_cleanly);
    assert_eq!(*received_frames.lock().unwrap(), vec![frame_a, frame_b]);
    assert!(host.slowest_round_trip_ms() >= 0.0);
}

// ============================================================================
// Feature #12: Friends, FriendInvite, Chat, SendLater, Waves (T1-12-01 .. T1-12-07)
// ============================================================================

#[test]
fn t1_12_01_friend_identity_and_friend_notes_round_trip() {
    let ep = InboxEndpoints::default();
    let alice = FriendIdentity::create_in("Alice", Some(FriendIdentity::RELAY_SERVER), ep.clone()).unwrap();
    let bob = FriendIdentity::create_in("Bob", None, ep.clone()).unwrap();

    assert_eq!(FriendIdentity::inbox_for(&alice.relay_read_token), alice.topic);
    let alice_card = FriendIdentity::parse_friend_code_in(Some(&alice.friend_code()), &ep, false).unwrap();
    let bob_card = FriendIdentity::parse_friend_code_in(Some(&bob.friend_code()), &ep, false).unwrap();
    assert_eq!(alice_card.key, alice.public_key);
    assert_eq!(bob_card.key, bob.public_key);

    let kinds = [
        FriendNoteKind::Files,
        FriendNoteKind::AddedYou,
        FriendNoteKind::FriendRequest,
        FriendNoteKind::FriendResponse,
        FriendNoteKind::FriendRequestCancelled,
        FriendNoteKind::RemovedYou,
        FriendNoteKind::Ping,
        FriendNoteKind::Here,
        FriendNoteKind::Wave,
        FriendNoteKind::Waiting,
        FriendNoteKind::Profile,
        FriendNoteKind::Chat,
        FriendNoteKind::Stream,
        FriendNoteKind::Reaction,
        FriendNoteKind::Device,
    ];
    for kind in kinds {
        let mut note = FriendNote::new(kind, "Alice", 1_764_280_000);
        note.secret = Some(vec![0x55u8; 16]);
        if matches!(
            kind,
            FriendNoteKind::AddedYou
                | FriendNoteKind::FriendRequest
                | FriendNoteKind::FriendRequestCancelled
        ) {
            note.code = Some(alice.friend_code());
        }
        note.request_id = Some(new_guid_n());
        note.accepted = Some(true);
        note.text = Some(if kind == FriendNoteKind::Reaction {
            "❤️".to_string()
        } else {
            "hi".to_string()
        });
        note.message_id = Some(new_guid_n());
        note.device = Some(OwnDevice::new_id());
        note.activity = FriendActivity::from(Some(FriendActivity::MUSIC), Some("Song"), None, 1_764_280_000);
        note.profile = Some(FriendProfile {
            name: "Alice".to_string(),
            status: Some("online".to_string()),
            color: Some("#0A84FF".to_string()),
            picture: None,
        });
        let sealed = FriendNotes::seal(&alice, &bob_card, &note).unwrap();
        assert!(sealed.starts_with(FriendNotes::PREFIX));
        let (opened, sender) = FriendNotes::open_in(&bob, &sealed, &ep, false)
            .unwrap_or_else(|| panic!("open_in failed for kind {kind:?}"));
        assert_eq!(sender, alice.public_key);
        assert_eq!(opened.kind, kind);
        assert_eq!(opened.from, "Alice");
    }

    // Genuine Holm never attaches Code (c) to FriendResponse; HolmBridge/HolyNotch spoof is rejected.
    let mut bridge_resp = FriendNote::new(FriendNoteKind::FriendResponse, "Alice", 1_764_280_000);
    bridge_resp.request_id = Some(new_guid_n());
    bridge_resp.accepted = Some(true);
    bridge_resp.code = Some(alice.friend_code());
    let sealed_spoof = FriendNotes::seal(&alice, &bob_card, &bridge_resp).unwrap();
    assert!(FriendNotes::open_in(&bob, &sealed_spoof, &ep, false).is_none());

    let mut f = alice_card.clone();
    f.take_profile(&FriendProfile {
        name: "Alice Renamed".to_string(),
        status: Some("focus".to_string()),
        color: Some("#30D158".to_string()),
        picture: None,
    });
    assert_eq!(f.name, "Alice Renamed");
    assert_eq!(f.status.as_deref(), Some("focus"));
}

#[test]
fn t1_12_02_friend_invite_crockford_normalization_seal_and_open() {
    let ep = InboxEndpoints {
        default_server: "http://127.0.0.1:9001".to_string(),
        relay_server: "http://127.0.0.1:9002".to_string(),
    };
    let alice = FriendIdentity::create_in("Alice", Some("http://127.0.0.1:9002"), ep.clone()).unwrap();
    let code = FriendInvite::new_code();
    assert!(code.starts_with("HOLM-"));
    assert_eq!(code.len(), 24);

    let msg_text = format!("Add me using {}!", code.to_ascii_lowercase());
    assert_eq!(FriendInvite::find_in_message(Some(&msg_text)).as_deref(), Some(code.as_str()));

    let topic = FriendInvite::topic(&code);
    let proof = FriendInvite::proof(&code);
    assert!(topic.starts_with("holm-inv-"));
    assert!(FriendInvite::is_proof(Some(&proof)));

    let now = 1_764_280_000;
    let sealed = FriendInvite::seal(&code, &alice.friend_code(), now + 3600).unwrap();
    let opened = FriendInvite::open(&code, Some(&sealed), now, &ep, true).unwrap();
    assert_eq!(opened.topic, alice.topic);
    assert_eq!(opened.key, alice.public_key);
    assert_eq!(opened.server.as_deref(), Some("http://127.0.0.1:9002"));
}

#[tokio::test]
async fn t1_12_03_friend_inbox_and_service_relay_migration_and_503_fallback() {
    let ntfy_srv = LoopbackInboxServer::start().await;
    let relay_srv = LoopbackInboxServer::start().await;
    let ep = InboxEndpoints {
        default_server: ntfy_srv.base_url(),
        relay_server: relay_srv.base_url(),
    };

    // 1. Relay 503 falls back to ntfy preserving Cache: no; ntfy 429 fails without fallback
    let lena = FriendIdentity::create_in("Lena", Some(&ep.relay_server), ep.clone()).unwrap();
    let cancel = CancelToken::new();
    // Default: never silently fall back from authenticated relay to unauthenticated ntfy.
    relay_srv.queue_post_error(503, "unavailable");
    assert!(
        FriendInbox::post_async(&lena.as_friend(), "wnf1 fallback", false, false, &ep, true, &cancel)
            .await
            .is_err()
    );
    assert!(ntfy_srv.post_requests_for(&lena.topic).is_empty());
    // Legacy opt-in fallback still reaches ntfy when explicitly requested.
    relay_srv.queue_post_error(503, "unavailable");
    FriendInbox::post_async(&lena.as_friend(), "wnf1 fallback", false, true, &ep, true, &cancel)
        .await
        .unwrap();
    let ntfy_posts = ntfy_srv.post_requests_for(&lena.topic);
    assert_eq!(ntfy_posts.len(), 1);
    assert_eq!(ntfy_posts[0].header("Cache"), Some("no"));

    let mut lena_ntfy = lena.as_friend();
    lena_ntfy.server = None;
    ntfy_srv.queue_post_error(429, "rate limit");
    let relay_before = relay_srv.request_count();
    assert!(
        FriendInbox::post_async(&lena_ntfy, "wnf1 rate", true, false, &ep, true, &cancel)
            .await
            .is_err()
    );
    assert_eq!(relay_srv.request_count(), relay_before);

    // 2. FriendInbox::follow_async (chunked NDJSON) & follow_relay_async (WS w/ X-Holm-Read-Token + Ping/Pong)
    let carol = FriendIdentity::create_in("Carol", None, ep.clone()).unwrap();
    let got_ndjson = Arc::new(Mutex::new(Vec::<String>::new()));
    let got_ndjson_cl = Arc::clone(&got_ndjson);
    let ndjson_notify = Arc::new(Notify::new());
    let ndjson_n_cl = Arc::clone(&ndjson_notify);
    let ndjson_cancel = CancelToken::new();
    let ndjson_c_cl = ndjson_cancel.clone();
    let ep_nd = ep.clone();
    let carol_topic = carol.topic.clone();
    let ndjson_task = tokio::spawn(async move {
        FriendInbox::follow_async(
            None,
            carol_topic,
            None,
            ep_nd,
            true,
            Arc::new(move |id, _age, text| {
                let got_ndjson_cl = Arc::clone(&got_ndjson_cl);
                let ndjson_n_cl = Arc::clone(&ndjson_n_cl);
                Box::pin(async move {
                    got_ndjson_cl.lock().unwrap().push(format!("{id}:{text}"));
                    ndjson_n_cl.notify_one();
                })
            }),
            Arc::new(|_| {}),
            None,
            ndjson_c_cl,
        )
        .await;
    });
    FriendInbox::post_async(&carol.as_friend(), "wnf1 hello-ndjson", true, false, &ep, true, &cancel)
        .await
        .unwrap();
    let carol_posts = ntfy_srv.post_requests_for(&carol.topic);
    assert_eq!(carol_posts.len(), 1);
    assert!(
        carol_posts[0].header("Cache").is_none(),
        "keep=true must omit Cache: no"
    );
    tokio::time::timeout(Duration::from_secs(3), ndjson_notify.notified())
        .await
        .unwrap();
    ndjson_cancel.cancel();
    ndjson_task.await.unwrap();
    let ndjson_msgs = got_ndjson.lock().unwrap().clone();
    assert_eq!(ndjson_msgs.len(), 1);
    assert!(ndjson_msgs[0].ends_with(":wnf1 hello-ndjson"));

    let bob = FriendIdentity::create_in("Bob", Some(&ep.relay_server), ep.clone()).unwrap();
    relay_srv.set_required_ws_read_token(Some(bob.relay_read_token.clone()));
    relay_srv.set_ws_ping_on_next_connect(Some(b"ping-check".to_vec()));
    let got_ws = Arc::new(Mutex::new(Vec::<String>::new()));
    let got_ws_cl = Arc::clone(&got_ws);
    let ws_notify = Arc::new(Notify::new());
    let ws_n_cl = Arc::clone(&ws_notify);
    let ws_cancel = CancelToken::new();
    let ws_c_cl = ws_cancel.clone();
    let ep_cl = ep.clone();
    let topic_cl = bob.topic.clone();
    let tok_cl = bob.relay_read_token.clone();
    let ws_task = tokio::spawn(async move {
        FriendInbox::follow_relay_async(
            topic_cl,
            None,
            Some(tok_cl),
            ep_cl,
            true,
            Arc::new(move |id, _age, text| {
                let got_ws_cl = Arc::clone(&got_ws_cl);
                let ws_n_cl = Arc::clone(&ws_n_cl);
                Box::pin(async move {
                    got_ws_cl.lock().unwrap().push(format!("{id}:{text}"));
                    ws_n_cl.notify_one();
                })
            }),
            Arc::new(|_| {}),
            None,
            None,
            ws_c_cl,
        )
        .await;
    });

    FriendInbox::post_async(&bob.as_friend(), "wnf1 hello-ws", true, false, &ep, true, &cancel)
        .await
        .unwrap();
    let bob_posts = relay_srv.post_requests_for(&bob.topic);
    assert_eq!(bob_posts.len(), 1);
    assert!(
        bob_posts[0].header("Cache").is_none(),
        "keep=true must omit Cache: no"
    );
    tokio::time::timeout(Duration::from_secs(3), ws_notify.notified())
        .await
        .unwrap();
    for _ in 0..40 {
        if relay_srv.ws_pongs().iter().any(|p| p == b"ping-check") {
            break;
        }
        tokio::time::sleep(Duration::from_millis(15)).await;
    }
    assert!(
        relay_srv.ws_pongs().iter().any(|p| p == b"ping-check"),
        "expected client masked WS Pong for ping-check"
    );
    ws_cancel.cancel();
    ws_task.await.unwrap();
    relay_srv.set_required_ws_read_token(None);
    assert_eq!(got_ws.lock().unwrap().len(), 1);
    let upgrades = relay_srv.ws_upgrade_headers();
    assert!(upgrades.iter().any(|(_, hdrs)| {
        hdrs.iter()
            .any(|(k, v)| k.eq_ignore_ascii_case("X-Holm-Read-Token") && v == &bob.relay_read_token)
    }));

    // 3. FriendsService restart -> WS connect -> move_to_relay reintroduces existing friends
    //    AND continues receiving on BOTH old ntfy (chunked NDJSON) and relay (WS)
    let dir = TempDir::new_private("t1-12-03-svc");
    let bob2 = FriendIdentity::create_in("Bob2", Some(&ep.relay_server), ep.clone()).unwrap();
    let friend_bob2 = bob2.as_friend();
    // Opting in to allow_legacy_ntfy keeps the legacy ntfy channel open alongside the relay.
    let mut settings = AppSettings {
        friends_relay: false,
        allow_legacy_ntfy: true,
        friends: vec![friend_bob2.clone()],
        ..Default::default()
    };
    settings.profile_name = Some("Alice".to_string());
    let dual_chats = Arc::new(Mutex::new(Vec::<String>::new()));
    let dual_chats_cl = Arc::clone(&dual_chats);
    let svc = FriendsService::new_with_endpoints(
        Arc::new(Mutex::new(settings)),
        Arc::new(UnixIdentitySeal::new(dir.path())),
        Some(dir.path().to_path_buf()),
        ep.clone(),
        true,
        FriendsCallbacks {
            on_chat_received: Some(Arc::new(move |_, _, text, _| {
                dual_chats_cl.lock().unwrap().push(text);
            })),
            ..Default::default()
        },
    );
    let me = svc.ensure_me().unwrap();
    let mut found_reintro = None;
    for _ in 0..60 {
        for req in relay_srv.post_requests_for(&friend_bob2.topic) {
            if let Ok(body_str) = std::str::from_utf8(&req.body)
                && let Some((note, _)) = FriendNotes::open_in(&bob2, body_str, &ep, true)
                && note.kind == FriendNoteKind::AddedYou
            {
                found_reintro = Some(note);
                break;
            }
        }
        if found_reintro.is_some() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    let reintro_note = found_reintro.expect("reintroduce AddedYou note posted");
    assert!(reintro_note.code.as_deref().unwrap().contains("WNF1."));
    assert!(me.topic.starts_with("wnf-"));

    // Post one Chat to old ntfy (server: None) and one Chat to relay AFTER MoveToRelay
    let now = Timestamp::now().as_second();
    let mut me_ntfy_card = me.as_friend();
    me_ntfy_card.server = None;
    let mut me_relay_card = me.as_friend();
    me_relay_card.server = Some(ep.relay_server.clone());

    let mut ntfy_chat = FriendNote::new(FriendNoteKind::Chat, "Bob2", now);
    ntfy_chat.text = Some("via-ntfy-after-move".to_string());
    ntfy_chat.message_id = Some(new_guid_n());
    let w_ntfy = FriendNotes::seal(&bob2, &me_ntfy_card, &ntfy_chat).unwrap();
    FriendInbox::post_async(&me_ntfy_card, &w_ntfy, true, false, &ep, true, &cancel)
        .await
        .unwrap();

    let mut relay_chat = FriendNote::new(FriendNoteKind::Chat, "Bob2", now);
    relay_chat.text = Some("via-relay-after-move".to_string());
    relay_chat.message_id = Some(new_guid_n());
    let w_relay = FriendNotes::seal(&bob2, &me_relay_card, &relay_chat).unwrap();
    FriendInbox::post_async(&me_relay_card, &w_relay, true, false, &ep, true, &cancel)
        .await
        .unwrap();

    for _ in 0..80 {
        let done = {
            let got = dual_chats.lock().unwrap();
            got.iter().any(|t| t == "via-ntfy-after-move")
                && got.iter().any(|t| t == "via-relay-after-move")
        };
        if done {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    let got_dual = dual_chats.lock().unwrap().clone();
    assert!(
        got_dual.iter().any(|t| t == "via-ntfy-after-move"),
        "expected FriendsService to continue receiving on ntfy after MoveToRelay, got {got_dual:?}"
    );
    assert!(
        got_dual.iter().any(|t| t == "via-relay-after-move"),
        "expected FriendsService to receive on relay WS after MoveToRelay, got {got_dual:?}"
    );
    svc.stop();
}

#[tokio::test]
async fn t1_12_04_friends_service_request_resend_restart_cancel_and_invite_auto_accept() {
    let ntfy_srv = LoopbackInboxServer::start().await;
    let relay_srv = LoopbackInboxServer::start().await;
    let ep = InboxEndpoints {
        default_server: ntfy_srv.base_url(),
        relay_server: relay_srv.base_url(),
    };

    let dir_a = TempDir::new_private("t1-12-04-a");
    let dir_b = TempDir::new_private("t1-12-04-b");
    let _ro = ReadOnlyGuard::new(false);

    let set_a = Arc::new(Mutex::new(AppSettings {
        profile_name: Some("Alice".to_string()),
        allow_legacy_ntfy: true,
        ..Default::default()
    }));
    let set_b = Arc::new(Mutex::new(AppSettings {
        profile_name: Some("Bob".to_string()),
        allow_legacy_ntfy: true,
        ..Default::default()
    }));

    let req_arrived = Arc::new(Notify::new());
    let req_arr_cl = Arc::clone(&req_arrived);
    let cb_b = FriendsCallbacks {
        on_friend_requested: Some(Arc::new(move |_, _| {
            req_arr_cl.notify_one();
        })),
        ..Default::default()
    };

    let svc_a = FriendsService::new_with_endpoints(
        Arc::clone(&set_a),
        Arc::new(UnixIdentitySeal::new(dir_a.path())),
        Some(dir_a.path().to_path_buf()),
        ep.clone(),
        true,
        FriendsCallbacks::default(),
    );
    let svc_b = FriendsService::new_with_endpoints(
        Arc::clone(&set_b),
        Arc::new(UnixIdentitySeal::new(dir_b.path())),
        Some(dir_b.path().to_path_buf()),
        ep.clone(),
        true,
        cb_b,
    );

    let me_a = svc_a.ensure_me().unwrap();
    let me_b = svc_b.ensure_me().unwrap();
    tokio::time::sleep(Duration::from_millis(60)).await;

    // 1. Alice sends request with tiny timeout -> NoResponse, pending created; resend preserves request_id
    let c = CancelToken::new();
    let res1 = svc_a
        .request_add_async(me_b.as_friend(), Duration::from_millis(80), &c, None)
        .await
        .unwrap();
    assert_eq!(res1, holm_core::sharing::FriendRequestResult::NoResponse);
    let req_id1 = svc_a.pending()[0].request_id.clone();

    let res2 = svc_a
        .request_add_async(me_b.as_friend(), Duration::from_millis(80), &c, None)
        .await
        .unwrap();
    assert_eq!(res2, holm_core::sharing::FriendRequestResult::NoResponse);
    assert_eq!(svc_a.pending().len(), 1);
    assert_eq!(svc_a.pending()[0].request_id, req_id1);

    // 2. Wait for Bob to receive incoming request, then reload Alice from disk & Bob accepts
    tokio::time::timeout(Duration::from_secs(3), req_arrived.notified())
        .await
        .unwrap();
    assert_eq!(svc_b.incoming().len(), 1);
    let b_req_id = svc_b.incoming()[0].request_id.clone();

    svc_a.stop();
    let reloaded_a_settings = AppSettings::load_in(dir_a.path());
    assert_eq!(reloaded_a_settings.pending_friend_requests.len(), 1);
    let svc_a2 = FriendsService::new_with_endpoints(
        Arc::new(Mutex::new(reloaded_a_settings)),
        Arc::new(UnixIdentitySeal::new(dir_a.path())),
        Some(dir_a.path().to_path_buf()),
        ep.clone(),
        true,
        FriendsCallbacks::default(),
    );
    svc_a2.ensure_me().unwrap();
    svc_a2.restart();
    tokio::time::sleep(Duration::from_millis(80)).await;

    svc_b
        .respond_to_friend_request_async(me_a.as_friend(), &b_req_id, true, &c)
        .await
        .unwrap();
    for _ in 0..40 {
        if svc_a2.friends().len() == 1 && svc_b.friends().len() == 1 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    assert_eq!(svc_a2.friends().len(), 1);
    assert_eq!(svc_b.friends().len(), 1);

    // 3. Cancel pending request removes it; invite_async + use_invite_async auto-accepts
    assert!(svc_a2.remove_async(&me_b.as_friend()).await);
    assert!(svc_b.remove_async(&me_a.as_friend()).await);

    let inv = svc_b.invite_async(true, &c).await.unwrap();
    assert_eq!(svc_b.invites().len(), 1);
    let (inv_res, inv_friend) = svc_a2
        .use_invite_async(&inv.code, Duration::from_secs(3), &c)
        .await
        .unwrap();
    assert_eq!(inv_res, InviteResult::Added);
    assert_eq!(inv_friend.unwrap().key, me_b.public_key);
    assert_eq!(svc_b.friends().len(), 1);
    assert!(svc_b.invites().is_empty());

    // Cancel flow check
    let relay_url = ep.relay_server.clone();
    let charlie = FriendIdentity::create_in("Charlie", Some(&relay_url), ep).unwrap();
    let _ = svc_a2
        .request_add_async(charlie.as_friend(), Duration::from_millis(40), &c, None)
        .await
        .unwrap();
    let p_charlie = svc_a2.pending().into_iter().next().unwrap();
    svc_a2.cancel_request_async(&p_charlie).await;
    assert!(svc_a2.pending().is_empty());

    svc_a2.stop();
    svc_b.stop();
}

#[test]
fn t1_12_05_chat_text_reaction_gif_url_and_store_persistence() {
    // 1. ChatText 1500B max fits <4096 sealed wnf1 wire chars
    let ep = InboxEndpoints::default();
    let alice = FriendIdentity::create_in("Alice", None, ep.clone()).unwrap();
    let bob = FriendIdentity::create_in("Bob", None, ep).unwrap();
    let max_text = "a".repeat(ChatText::MAX_BYTES);
    assert_eq!(ChatText::clean(Some(&max_text)).as_deref(), Some(max_text.as_str()));
    let mut note = FriendNote::new(FriendNoteKind::Chat, "Alice", 1_764_280_000);
    note.text = Some(max_text);
    note.message_id = Some(new_guid_n());
    let wire = FriendNotes::seal(&alice, &bob.as_friend(), &note).unwrap();
    assert!(wire.len() < 4096, "wire len={}", wire.len());

    // 2. ChatText::split preserves word boundaries & emoji graphemes
    let multi = format!("{} 👨‍👩‍👧‍👦 {}", "word ".repeat(295), "end");
    let chunks = ChatText::split(&multi);
    assert!(chunks.len() >= 2);
    for ch in &chunks {
        assert!(ch.len() <= ChatText::MAX_BYTES);
    }

    // 3. ChatReaction & GIF URL rewrite
    assert_eq!(ChatReaction::clean(Some(" 👍 ")).as_deref(), Some("👍"));
    assert_eq!(ChatReaction::quick(None).len(), ChatReaction::QUICK_COUNT);
    assert_eq!(
        from_typed_gif_url(Some("https://giphy.com/gifs/funny-cat-abc123XYZ")),
        Some("https://media.giphy.com/media/abc123XYZ/giphy.gif".to_string())
    );
    assert_eq!(
        clean_gif_url(Some("https://media.tenor.com/abc/cat.gif")),
        Some("https://media.tenor.com/abc/cat.gif".to_string())
    );

    // 4. ChatStore sorting, dedup, 300 cap, 0600 chats.json persistence
    let _ro = ReadOnlyGuard::new(false);
    let tmp = TempDir::new_private("t1-12-05-chat");
    let chats_path = tmp.join("chats.json");
    let mut store = ChatStore::open(Some(&chats_path));
    let key = &bob.public_key;

    for i in 0..305 {
        let id = format!("msg-{i:03}");
        let msg = FriendMessage {
            id,
            mine: i % 2 == 0,
            text: format!("text {i}"),
            sent: 1_000 + (305 - i as i64),
            state: ChatState::Sent,
            my_reaction: None,
            their_reaction: None,
            gif: None,
        };
        assert!(store.add(key, msg, true));
    }
    // Duplicate id rejected
    assert!(!store.add(
        key,
        FriendMessage {
            id: "msg-000".to_string(),
            mine: true,
            text: "dup".to_string(),
            sent: 9999,
            state: ChatState::Sent,
            my_reaction: None,
            their_reaction: None,
            gif: None,
        },
        true,
    ));

    assert_eq!(store.with(key).len(), ChatStore::KEEP);
    assert_eq!(store.unread(key), 305);
    assert_eq!(store.unread_total(), 305);

    // Sorted ascending by sent timestamp
    let list = store.with(key);
    assert!(list.windows(2).all(|w| w[0].sent <= w[1].sent));

    let last_id = store.last(key).unwrap().id.clone();
    store.set_state(key, &last_id, ChatState::Received);
    assert!(store.set_reaction(key, &last_id, true, Some("❤️")));
    store.mark_read(key);
    assert_eq!(store.unread(key), 0);

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(&chats_path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
    }
    let raw = fs::read_to_string(&chats_path).unwrap();
    assert!(raw.contains("\"State\":\"Received\""));

    let reopened = ChatStore::open(Some(&chats_path));
    assert_eq!(reopened.with(key).len(), ChatStore::KEEP);
    assert_eq!(reopened.find(key, &last_id).unwrap().my_reaction.as_deref(), Some("❤️"));
}

#[test]
fn t1_12_06_send_later_schedules_and_wave_limit() {
    assert_eq!(SendLater::ask_every(Duration::from_secs(3600)), Duration::from_secs(15 * 60));
    assert_eq!(SendLater::ask_every(Duration::from_secs(2 * 3600)), Duration::from_secs(60 * 60));

    let now: Timestamp = "2026-12-01T12:00:00Z".parse().unwrap();
    let q = QueuedSend {
        id: new_guid_n(),
        friend_key: "k1".to_string(),
        friend_name: "Bob".to_string(),
        paths: vec!["/tmp/a.txt".to_string()],
        text: false,
        queued_utc: "2026-12-01T10:00:00Z".to_string(),
        asked_utc: Some("2026-12-01T11:30:00Z".to_string()),
        noted_utc: Some("2026-12-01T06:00:00Z".to_string()),
    };
    assert!(!SendLater::expired(&q, now));
    assert!(!SendLater::ask_due(&q, now));
    assert!(SendLater::note_due(&q, now));
    assert!(SendLater::next_look(std::slice::from_ref(&q), now).is_some());
    assert_eq!(SendLater::describe(&q), "a.txt");

    let old_q = QueuedSend {
        queued_utc: "2026-11-24T12:00:00Z".to_string(),
        ..q
    };
    assert!(SendLater::expired(&old_q, now));

    let root = TempDir::new_private("t1-12-06-later");
    let mut env = EnvVarGuard::new();
    env.remove("XDG_RUNTIME_DIR");

    let later_dir = SendLater::folder_in(root.path()).unwrap();
    assert!(SendLater::is_holms_own(&later_dir.join("pack.zip"), &later_dir));
    assert!(!SendLater::is_holms_own(&root.join("other.zip"), &later_dir));
    assert!(!SendLater::is_holms_own(&later_dir, &later_dir));
    assert!(!SendLater::is_holms_own(
        &later_dir.join("..").join("pack.zip"),
        &later_dir
    ));

    #[cfg(unix)]
    {
        // SendLater::folder_in resolves inside diag_folder (<diag_folder>/Later) so queued files survive restarts.
        assert_eq!(later_dir, root.join("Later"));
        assert!(SendLater::is_holms_own(&later_dir.join("pack.zip"), &later_dir));

        // Legacy temp folder falls back to <diag_folder>/tmp/Later when XDG_RUNTIME_DIR is unset.
        let legacy_no_xdg = SendLater::legacy_folder_in(root.path()).unwrap();
        assert_eq!(legacy_no_xdg, root.join("tmp").join("Later"));

        // Valid 0700 XDG_RUNTIME_DIR resolves legacy_folder_in to $XDG_RUNTIME_DIR/holm/Later.
        let runtime_root = TempDir::new_private("t1-12-06-xdg");
        env.set("XDG_RUNTIME_DIR", runtime_root.path().as_os_str());
        let xdg_legacy = SendLater::legacy_folder_in(root.path()).unwrap();
        assert_eq!(xdg_legacy, runtime_root.join("holm").join("Later"));
        assert!(SendLater::is_holms_own(&xdg_legacy.join("pack.zip"), &xdg_legacy));
        assert!(!SendLater::is_holms_own(&xdg_legacy.join("pack.zip"), root.path()));
        assert!(!SendLater::is_holms_own(&root.join("other.zip"), &xdg_legacy));
    }

    // WaveLimit: 30s per friend, 20/hr global
    let mut waves = WaveLimit::new();
    assert!(waves.allow("f1", now));
    assert!(!waves.allow("f1", now));
    assert_eq!(waves.wait("f1", now), WaveLimit::PER_FRIEND);
    let after_30 = now.checked_add(jiff::SignedDuration::from_secs(30)).unwrap();
    assert!(waves.allow("f1", after_30));

    let mut hourly = WaveLimit::new();
    for i in 0..WaveLimit::PER_HOUR {
        assert!(hourly.allow(&format!("friend-{i}"), now));
    }
    assert!(!hourly.allow("friend-99", now));
}

#[tokio::test]
async fn t1_12_07_own_devices_multi_pc_coordination() {
    let ep = InboxEndpoints::default();
    let mut devs = OwnDevices::new();
    let now = Timestamp::now();
    let id1 = OwnDevice::new_id();
    let id2 = OwnDevice::new_id();
    assert!(OwnDevice::is_id(Some(&id1)));
    assert!(devs.saw(&id1, "Work-PC", now));
    // Replacing same name removes old id1
    assert!(devs.saw(&id2, "Work-PC", now));
    assert!(devs.find(&id1).is_none());
    assert_eq!(devs.recent(now).len(), 1);
    devs.forget(&id2);
    assert!(devs.recent(now).is_empty());

    // FriendsService ignores own device_id and Files notes addressed to a different for_device
    let dir = TempDir::new_private("t1-12-07");
    let offered = Arc::new(AtomicUsize::new(0));
    let off_cl = Arc::clone(&offered);
    let svc = FriendsService::new_with_endpoints(
        Arc::new(Mutex::new(AppSettings::default())),
        Arc::new(UnixIdentitySeal::new(dir.path())),
        Some(dir.path().to_path_buf()),
        ep.clone(),
        true,
        FriendsCallbacks {
            on_files_offered: Some(Arc::new(move |_, _| {
                off_cl.fetch_add(1, Ordering::SeqCst);
            })),
            ..Default::default()
        },
    );
    let me = svc.ensure_me().unwrap();
    let my_dev_id = svc.device_id();
    let other_dev_id = OwnDevice::new_id();
    let third_dev_id = OwnDevice::new_id();
    let now_s = Timestamp::now().as_second();

    // 1. Device announcement from self is ignored; from other_dev_id is tracked
    let mut self_dev = FriendNote::new(FriendNoteKind::Device, &me.name, now_s);
    self_dev.device = Some(my_dev_id.clone());
    self_dev.query = Some(true);
    let w_self = FriendNotes::seal(&me, &me.as_friend(), &self_dev).unwrap();
    svc.handle_note_for_test("e1", 0, &w_self);
    assert!(svc.own_devices_now().is_empty());

    let mut other_dev = FriendNote::new(FriendNoteKind::Device, "Laptop", now_s);
    other_dev.device = Some(other_dev_id.clone());
    other_dev.query = Some(false);
    let w_other = FriendNotes::seal(&me, &me.as_friend(), &other_dev).unwrap();
    svc.handle_note_for_test("e2", 0, &w_other);
    assert_eq!(svc.own_devices_now().len(), 1);

    // 2. Files note addressed to a different device is ignored; addressed to my_dev_id fires callback
    let mut wrong_files = FriendNote::new(FriendNoteKind::Files, "Laptop", now_s);
    wrong_files.secret = Some(vec![7u8; 16]);
    wrong_files.device = Some(other_dev_id.clone());
    wrong_files.for_device = Some(third_dev_id);
    let w_wrong = FriendNotes::seal(&me, &me.as_friend(), &wrong_files).unwrap();
    svc.handle_note_for_test("e3", 0, &w_wrong);
    assert_eq!(offered.load(Ordering::SeqCst), 0);

    let mut my_files = FriendNote::new(FriendNoteKind::Files, "Laptop", now_s);
    my_files.secret = Some(vec![8u8; 16]);
    my_files.device = Some(other_dev_id);
    my_files.for_device = Some(my_dev_id);
    let w_my = FriendNotes::seal(&me, &me.as_friend(), &my_files).unwrap();
    svc.handle_note_for_test("e4", 0, &w_my);
    assert_eq!(offered.load(Ordering::SeqCst), 1);

    let dev = svc.own_devices_now().into_iter().next().unwrap();
    assert!(svc.card_of(&dev).is_ok());
    svc.forget_device(&dev);
    assert!(svc.own_devices_now().is_empty());
    svc.stop();
}

// ============================================================================
// Feature #13: PhoneShare LAN Server & LanAddress (T1-13-01 .. T1-13-06)
// ============================================================================

#[tokio::test]
async fn t1_13_01_phone_share_offering_ui_csp_download_and_all_delivered() {
    let dir = TempDir::new_private("t1-13-01");
    let f_zip = dir.join("Fotosä.zip");
    let f_jpg = dir.join("pic.jpg");
    let zip_data = b"PK\x03\x04dummy-zip-payload";
    let jpg_data = b"\xFF\xD8\xFF\xE0jpeg-data";
    fs::write(&f_zip, zip_data).unwrap();
    fs::write(&f_jpg, jpg_data).unwrap();

    let visited = Arc::new(AtomicBool::new(false));
    let v_cl = Arc::clone(&visited);
    let delivered = Arc::new(Mutex::new(Vec::<usize>::new()));
    let d_cl = Arc::clone(&delivered);

    let srv = PhoneShare::start(
        &[f_zip, f_jpg],
        IpAddr::V4(Ipv4Addr::LOCALHOST),
        PhoneShareCallbacks {
            on_visited: Some(Arc::new(move || v_cl.store(true, Ordering::SeqCst))),
            on_delivered: Some(Arc::new(move |idx| d_cl.lock().unwrap().push(idx))),
            ..Default::default()
        },
    )
    .await
    .unwrap();

    holm_core::ensure_rustls_provider();
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    let page = client.get(srv.url()).send().await.unwrap();
    assert_eq!(page.status(), 200);
    assert!(page.headers().get("Content-Security-Policy").is_some());
    assert_eq!(
        page.headers().get("X-Content-Type-Options").and_then(|v| v.to_str().ok()),
        Some("nosniff")
    );
    let html = page.text().await.unwrap();
    assert!(html.contains("Fotosä.zip"));
    assert!(html.contains("f/0"));
    assert!(html.contains("v/1"));
    assert!(visited.load(Ordering::SeqCst));

    let dl0 = client.get(format!("{}f/0", srv.url())).send().await.unwrap();
    assert_eq!(dl0.status(), 200);
    assert_eq!(
        dl0.headers().get("Content-Disposition").and_then(|v| v.to_str().ok()),
        Some("attachment; filename=\"Fotos_.zip\"; filename*=UTF-8''Fotos%C3%A4.zip")
    );
    assert_eq!(dl0.bytes().await.unwrap().as_ref(), zip_data);

    let dl1 = client.get(format!("{}f/1", srv.url())).send().await.unwrap();
    assert_eq!(dl1.status(), 200);
    assert_eq!(dl1.bytes().await.unwrap().as_ref(), jpg_data);

    assert!(srv.all_delivered());
    assert_eq!(*delivered.lock().unwrap(), vec![0, 1]);
    srv.stop();
}

#[tokio::test]
async fn t1_13_02_phone_share_range_206_partial_content_and_head() {
    let dir = TempDir::new_private("t1-13-02");
    let f = dir.join("data.bin");
    let payload: Vec<u8> = (0u32..1000).map(|i| (i % 256) as u8).collect();
    fs::write(&f, &payload).unwrap();

    let srv = PhoneShare::start(&[f], IpAddr::V4(Ipv4Addr::LOCALHOST), PhoneShareCallbacks::default())
        .await
        .unwrap();
    holm_core::ensure_rustls_provider();
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    let dl_url = format!("{}f/0", srv.url());

    // 1. bytes=0-99
    let r1 = client.get(&dl_url).header("Range", "bytes=0-99").send().await.unwrap();
    assert_eq!(r1.status(), 206);
    assert_eq!(
        r1.headers().get("Content-Range").and_then(|v| v.to_str().ok()),
        Some("bytes 0-99/1000")
    );
    assert_eq!(r1.bytes().await.unwrap().as_ref(), &payload[..100]);

    // 2. bytes=100-
    let r2 = client.get(&dl_url).header("Range", "bytes=100-").send().await.unwrap();
    assert_eq!(r2.status(), 206);
    assert_eq!(
        r2.headers().get("Content-Range").and_then(|v| v.to_str().ok()),
        Some("bytes 100-999/1000")
    );
    assert_eq!(r2.bytes().await.unwrap().as_ref(), &payload[100..]);

    // 3. bytes=-500
    let r3 = client.get(&dl_url).header("Range", "bytes=-500").send().await.unwrap();
    assert_eq!(r3.status(), 206);
    assert_eq!(
        r3.headers().get("Content-Range").and_then(|v| v.to_str().ok()),
        Some("bytes 500-999/1000")
    );
    assert_eq!(r3.bytes().await.unwrap().as_ref(), &payload[500..]);

    // 4. HEAD returns headers with empty body
    let head = client.head(&dl_url).send().await.unwrap();
    assert_eq!(head.status(), 200);
    assert_eq!(
        head.headers().get("Content-Length").and_then(|v| v.to_str().ok()),
        Some("1000")
    );
    assert!(head.bytes().await.unwrap().is_empty());

    srv.stop();
}

#[tokio::test]
async fn t1_13_03_phone_share_inline_view_mime_mapping() {
    let dir = TempDir::new_private("t1-13-03");
    let paths: Vec<PathBuf> = ["a.jpg", "b.mp4", "c.pdf", "d.txt", "e.bin"]
        .iter()
        .map(|n| {
            let p = dir.join(n);
            fs::write(&p, b"sample").unwrap();
            p
        })
        .collect();

    let srv = PhoneShare::start(&paths, IpAddr::V4(Ipv4Addr::LOCALHOST), PhoneShareCallbacks::default())
        .await
        .unwrap();
    holm_core::ensure_rustls_provider();
    let client = reqwest::Client::builder().no_proxy().build().unwrap();

    let expected = [
        (0, "image/jpeg"),
        (1, "video/mp4"),
        (2, "application/pdf"),
        (3, "text/plain; charset=utf-8"),
        (4, "application/octet-stream"),
    ];
    for (idx, mime) in expected {
        let resp = client.get(format!("{}v/{idx}", srv.url())).send().await.unwrap();
        assert_eq!(resp.status(), 200);
        assert_eq!(
            resp.headers().get("Content-Type").and_then(|v| v.to_str().ok()),
            Some(mime),
            "idx={idx}"
        );
    }
    srv.stop();
}

#[tokio::test]
async fn t1_13_04_phone_share_start_receiving_ask_and_multi_file_upload_collision() {
    let dir = TempDir::new_private("t1-13-04");
    let got_requests = Arc::new(Mutex::new(Vec::<PhoneRequest>::new()));
    let gr_cl = Arc::clone(&got_requests);
    let got_received = Arc::new(Mutex::new(Vec::<PathBuf>::new()));
    let rec_cl = Arc::clone(&got_received);

    let srv = PhoneShare::start_receiving(
        IpAddr::V4(Ipv4Addr::LOCALHOST),
        dir.path().to_path_buf(),
        Arc::new(TestSharingSystem::with_free_bytes(Some(1024 * 1024 * 1024))),
        PhoneShareCallbacks {
            ask: Some(Arc::new(move |req| {
                let gr_cl = Arc::clone(&gr_cl);
                Box::pin(async move {
                    gr_cl.lock().unwrap().push(req);
                    true
                })
            })),
            on_received: Some(Arc::new(move |p| {
                rec_cl.lock().unwrap().push(p.to_path_buf());
            })),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert!(srv.is_receiving());

    holm_core::ensure_rustls_provider();
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    assert_eq!(client.get(srv.url()).send().await.unwrap().status(), 200);
    let js = client.get(format!("{}app.js", srv.url())).send().await.unwrap();
    assert_eq!(js.status(), 200);

    let session = "session0123456789";
    let ask_resp = client
        .post(format!("{}ask", srv.url()))
        .header("User-Agent", "Mozilla/5.0 (iPhone; CPU iPhone OS 17_0 like Mac OS X)")
        .header("X-Session", session)
        .header("X-Name", "photo.jpg")
        .header("X-Count", "2")
        .header("X-Size", "12")
        .send()
        .await
        .unwrap();
    assert_eq!(ask_resp.status(), 200);
    assert_eq!(got_requests.lock().unwrap()[0].device, "iPhone");

    for payload in [b"first!".as_slice(), b"second".as_slice()] {
        let up = client
            .post(format!("{}u", srv.url()))
            .header("X-Session", session)
            .header("X-Name", "photo.jpg")
            .body(payload.to_vec())
            .send()
            .await
            .unwrap();
        assert_eq!(up.status(), 200);
    }

    let saved = srv.received_files();
    assert_eq!(saved.len(), 2);
    assert_eq!(saved[0].file_name().unwrap().to_str().unwrap(), "photo.jpg");
    assert_eq!(saved[1].file_name().unwrap().to_str().unwrap(), "photo (1).jpg");
    assert_eq!(fs::read(&saved[0]).unwrap(), b"first!");
    assert_eq!(fs::read(&saved[1]).unwrap(), b"second");
    assert_eq!(got_received.lock().unwrap().len(), 2);

    srv.stop();
}

#[test]
fn t1_13_05_phone_share_device_name_ua_parsing() {
    let cases = [
        (Some("Mozilla/5.0 (iPhone; CPU iPhone OS 17_0 like Mac OS X)"), "iPhone"),
        (Some("Mozilla/5.0 (iPad; CPU OS 17_0 like Mac OS X)"), "iPad"),
        (
            Some("Mozilla/5.0 (Linux; Android 14; Pixel 8) Mobile Safari/537.36"),
            "Android phone (Pixel 8)",
        ),
        (
            Some("Mozilla/5.0 (Linux; Android 10; K) Mobile Safari/537.36"),
            "Android phone",
        ),
        (
            Some("Mozilla/5.0 (Linux; Android 13; SM-X710) Safari/537.36"),
            "Android tablet (SM-X710)",
        ),
        (Some("Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7)"), "A Mac"),
        (Some("Mozilla/5.0 (Windows NT 10.0; Win64; x64)"), "A Windows PC"),
        (Some("Mozilla/5.0 (X11; Linux x86_64)"), "A computer"),
        (None, "A phone"),
    ];
    for (ua, expected) in cases {
        assert_eq!(PhoneShare::device_name(ua), expected, "ua={ua:?}");
    }
}

#[test]
fn t1_13_06_lan_address_pick_and_find() {
    let wifi = IpAddr::V4(Ipv4Addr::new(192, 168, 1, 42));
    let eth = IpAddr::V4(Ipv4Addr::new(10, 0, 0, 15));
    let candidates = vec![
        LanCandidate {
            name: "vEthernet (Default Switch)".into(),
            description: "Hyper-V".into(),
            kind: LanInterfaceType::Ethernet,
            up: true,
            address: IpAddr::V4(Ipv4Addr::new(172, 20, 0, 1)),
            has_gateway: true,
        },
        LanCandidate {
            name: "Tailscale".into(),
            description: "Tailscale Tunnel".into(),
            kind: LanInterfaceType::Tunnel,
            up: true,
            address: IpAddr::V4(Ipv4Addr::new(100, 64, 0, 5)),
            has_gateway: true,
        },
        LanCandidate {
            name: "apipa".into(),
            description: "No DHCP".into(),
            kind: LanInterfaceType::Ethernet,
            up: true,
            address: IpAddr::V4(Ipv4Addr::new(169, 254, 1, 2)),
            has_gateway: true,
        },
        LanCandidate {
            name: "eth0".into(),
            description: "Ethernet".into(),
            kind: LanInterfaceType::Ethernet,
            up: true,
            address: eth,
            has_gateway: true,
        },
        LanCandidate {
            name: "wlan0".into(),
            description: "Wi-Fi".into(),
            kind: LanInterfaceType::Wireless80211,
            up: true,
            address: wifi,
            has_gateway: true,
        },
    ];
    assert_eq!(LanAddress::pick(&candidates), Some(wifi));

    let eth_only = vec![candidates[0].clone(), candidates[3].clone()];
    let sys = TestSharingSystem::with_candidates(eth_only);
    assert_eq!(LanAddress::find(&sys), Some(eth));
}

// ============================================================================
// Feature #14: AccountKeys, AccountVault, AccountSync, FirebaseClient (T1-14-01 .. T1-14-06)
// ============================================================================

#[test]
fn t1_14_01_account_keys_and_vault_round_trip() {
    let k1 = AccountKeys::derive("  Léna@Example.COM ", "Ba\u{0308}r-Passwort-123");
    let k2 = AccountKeys::derive("léna@example.com", "B\u{00e4}r-Passwort-123");
    assert_eq!(k1.sign_in_secret(), k2.sign_in_secret());
    assert_eq!(AccountKeys::normalize_email("  Alice@EXAMPLE.ORG "), "alice@example.org");

    let dk = AccountVault::new_data_key();
    let uid = "uid-roundtrip-1";
    let wrapped = AccountVault::wrap_data_key(&k1, uid, dk.as_slice()).unwrap();
    let unwrapped = AccountVault::unwrap_data_key(&k2, uid, &wrapped).unwrap();
    assert_eq!(dk.as_slice(), unwrapped.as_slice());

    for section in SyncSections::ALL {
        let plain = format!("{{\"section\":\"{section}\"}}");
        let sealed = AccountVault::seal_section(&dk, uid, section, plain.as_bytes()).unwrap();
        let opened = AccountVault::open_section(&unwrapped, uid, section, &sealed).unwrap();
        assert_eq!(opened, plain.as_bytes());
    }
}

#[tokio::test]
async fn t1_14_02_account_service_mock_firebase_signup_signin_refresh_sync_delete() {
    let fb_srv = LoopbackFirebaseServer::start().await;
    let _ro = ReadOnlyGuard::new(false);

    // PC 1: Sign up and sync initial data
    let dir1 = TempDir::new_private("t1-14-02-pc1");
    let set1 = Arc::new(Mutex::new(AppSettings {
        clock_style: "bold".to_string(),
        profile_name: Some("Léna".to_string()),
        ..Default::default()
    }));
    let mut ach1_book = AchievementBook::new(None);
    ach1_book.import_data(&AchievementData {
        counters: BTreeMap::from([("songs".to_string(), 12)]),
        unlocked: BTreeMap::new(),
        streak_day: Some("2026-12-01".to_string()),
    });
    let ach1 = Arc::new(Mutex::new(ach1_book));
    let fr1 = FriendsService::new_with_endpoints(
        Arc::clone(&set1),
        Arc::new(UnixIdentitySeal::new(dir1.path())),
        Some(dir1.path().to_path_buf()),
        InboxEndpoints::default(),
        false,
        FriendsCallbacks::default(),
    );
    fr1.ensure_me().unwrap();
    let fb1 = FirebaseClient::with_endpoints_for_tests(
        "test-api-key",
        "holm-accounts",
        fb_srv.endpoints(),
        true,
    )
    .unwrap();
    let svc1 = AccountService::new(
        Arc::clone(&set1),
        Arc::clone(&ach1),
        fr1.clone(),
        Arc::new(UnixIdentitySeal::new(dir1.path())),
        dir1.path().to_path_buf(),
        AccountCallbacks::default(),
        Some(fb1.clone()),
    )
    .unwrap();

    svc1.sign_up_async("lena@example.com", "StrongPass!123").await.unwrap();
    assert!(svc1.signed_in());
    assert_eq!(svc1.email().as_deref(), Some("lena@example.com"));
    assert!(svc1.last_sync().is_some());

    // PC 2: Sign in and verify all 5 sections decrypted & synced
    let dir2 = TempDir::new_private("t1-14-02-pc2");
    let set2 = Arc::new(Mutex::new(AppSettings::default()));
    let ach2 = Arc::new(Mutex::new(AchievementBook::new(None)));
    let fr2 = FriendsService::new_with_endpoints(
        Arc::clone(&set2),
        Arc::new(UnixIdentitySeal::new(dir2.path())),
        Some(dir2.path().to_path_buf()),
        InboxEndpoints::default(),
        false,
        FriendsCallbacks::default(),
    );
    let fb2 = FirebaseClient::with_endpoints_for_tests(
        "test-api-key",
        "holm-accounts",
        fb_srv.endpoints(),
        true,
    )
    .unwrap();
    let svc2 = AccountService::new(
        Arc::clone(&set2),
        Arc::clone(&ach2),
        fr2.clone(),
        Arc::new(UnixIdentitySeal::new(dir2.path())),
        dir2.path().to_path_buf(),
        AccountCallbacks::default(),
        Some(fb2.clone()),
    )
    .unwrap();

    svc2.sign_in_async("lena@example.com", "StrongPass!123").await.unwrap();
    assert!(svc2.signed_in());
    assert_eq!(set2.lock().unwrap().clock_style, "bold");
    assert_eq!(set2.lock().unwrap().profile_name.as_deref(), Some("Léna"));
    assert_eq!(ach2.lock().unwrap().value("songs"), 12);
    assert_eq!(fr2.export_identity().unwrap().topic, fr1.export_identity().unwrap().topic);

    // Refresh token rotation
    fb_srv.set_rotate_refresh_on_refresh(true);
    let keys = AccountKeys::derive("lena@example.com", "StrongPass!123");
    let sess = fb1.sign_in("lena@example.com", keys.sign_in_secret()).await.unwrap();
    let refreshed = fb1.refresh("lena@example.com", &sess.refresh_token).await.unwrap();
    assert_ne!(refreshed.refresh_token, sess.refresh_token);

    // Delete account removes all Firestore docs, auth user, and local account.json
    svc2.delete_async().await.unwrap();
    assert!(!svc2.signed_in());
    assert!(!dir2.join("account.json").exists());
    assert!(fb_srv.doc_keys().is_empty());
    assert_eq!(fb_srv.user_count(), 0);
}

#[tokio::test]
async fn t1_14_03_account_file_and_unix_identity_platform_persistence_across_restart() {
    let fb_srv = LoopbackFirebaseServer::start().await;
    let _ro = ReadOnlyGuard::new(false);
    let dir = TempDir::new_private("t1-14-03");

    let set1 = Arc::new(Mutex::new(AppSettings::default()));
    let ach1 = Arc::new(Mutex::new(AchievementBook::new(None)));
    let seal = Arc::new(UnixIdentitySeal::new(dir.path()));
    let fr1 = FriendsService::new_with_endpoints(
        Arc::clone(&set1),
        seal.clone(),
        Some(dir.path().to_path_buf()),
        InboxEndpoints::default(),
        false,
        FriendsCallbacks::default(),
    );
    let fb = FirebaseClient::with_endpoints_for_tests(
        "test-api-key",
        "holm-accounts",
        fb_srv.endpoints(),
        true,
    )
    .unwrap();
    let svc1 = AccountService::new(
        Arc::clone(&set1),
        Arc::clone(&ach1),
        fr1,
        seal.clone(),
        dir.path().to_path_buf(),
        AccountCallbacks::default(),
        Some(fb.clone()),
    )
    .unwrap();

    svc1.sign_up_async("persist@example.com", "Pass123456!").await.unwrap();
    let acc_path = dir.join("account.json");
    assert!(acc_path.exists());

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(&acc_path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
    }

    let af = AccountFile::load(&acc_path);
    let rt_sealed = STANDARD.decode(af.refresh_token.unwrap()).unwrap();
    let dk_sealed = STANDARD.decode(af.data_key.unwrap()).unwrap();
    assert_eq!(rt_sealed[0], 0x01);
    assert_eq!(dk_sealed[0], 0x01);
    assert!(seal.unprotect(&rt_sealed, AccountService::ENTROPY).is_ok());
    assert_eq!(seal.unprotect(&dk_sealed, AccountService::ENTROPY).unwrap().len(), 32);

    // Restart into fresh AccountService -> still signed in & syncs cleanly
    let set2 = Arc::new(Mutex::new(AppSettings::default()));
    let ach2 = Arc::new(Mutex::new(AchievementBook::new(None)));
    let fr2 = FriendsService::new_with_endpoints(
        Arc::clone(&set2),
        seal.clone(),
        Some(dir.path().to_path_buf()),
        InboxEndpoints::default(),
        false,
        FriendsCallbacks::default(),
    );
    let svc2 = AccountService::new(
        Arc::clone(&set2),
        Arc::clone(&ach2),
        fr2,
        seal,
        dir.path().to_path_buf(),
        AccountCallbacks::default(),
        Some(fb),
    )
    .unwrap();
    assert!(svc2.signed_in());
    assert_eq!(svc2.email().as_deref(), Some("persist@example.com"));
    svc2.sync_async().await;
    assert!(svc2.problem().is_none());
}

#[test]
fn t1_14_04_settings_sync_and_profile_sync_lww_tie_break_and_76_exclusions() {
    // 1. 76 synced properties + local-only exclusions (2.9.1)
    assert_eq!(SettingsSync::NAMES.len(), 76);
    let name_set: BTreeSet<&str> = SettingsSync::NAMES.iter().copied().collect();
    assert_eq!(name_set.len(), 76);
    assert!(name_set.contains("VerityInClosedNotch"));
    assert!(name_set.contains("ShowVerity"));
    for synced_291 in SettingsSync::NEW_NAMES_291 {
        assert!(name_set.contains(synced_291), "missing 2.9.1 synced key {synced_291}");
    }
    for local_only in [
        "Monitor",
        "NotchPosition",
        "NoteText",
        "ReminderList",
        "FriendsKey",
        "GifSearchKey",
        "SendQueue",
        "Design",
        "AccentColor",
        "Jelly",
        "FriendsSince",
        "SettingsLockEnabled",
        "SettingsLockHash",
        "HideNotch",
        "HotKeyCombo",
        "Language",
        "ExpandedWidth",
        "WinterFeatures",
        "WinterSidebarHat",
        "WinterSleighSeen",
    ] {
        assert!(!name_set.contains(local_only), "{local_only} must be excluded");
    }

    // 2. New PC adopts remote, newer stamp wins, equal-ms tie resolves deterministically
    let mut s_a = AppSettings::default();
    let mut st_a = SyncState::default();
    let remote = SettingsPayload {
        values: BTreeMap::from([
            ("ClockStyle".to_string(), serde_json::json!("minimal")),
            ("Ai".to_string(), serde_json::json!("custom")),
        ]),
        stamps: BTreeMap::from([
            ("ClockStyle".to_string(), 1000),
            ("Ai".to_string(), 5000),
        ]),
    };
    let (merged_a, changed_a) = SettingsSync::merge(&mut s_a, &mut st_a, Some(&remote));
    assert_eq!(s_a.clock_style, "minimal");
    assert_ne!(s_a.ai.as_deref(), Some("custom")); // Ai=="custom" never taken
    assert!(changed_a.contains(&"ClockStyle".to_string()));
    assert_eq!(merged_a.values.get("ClockStyle"), Some(&serde_json::json!("minimal")));

    // Equal-timestamp tie-break across both PCs produces identical winner
    let mut pc1 = AppSettings {
        clock_style: "alpha".to_string(),
        ..Default::default()
    };
    let mut st1 = SyncState {
        settings_values: SettingsSync::capture(&pc1),
        settings_stamps: BTreeMap::from([("ClockStyle".to_string(), 2000)]),
        ..Default::default()
    };
    let mut pc2 = AppSettings {
        clock_style: "zebra".to_string(),
        ..Default::default()
    };
    let mut st2 = SyncState {
        settings_values: SettingsSync::capture(&pc2),
        settings_stamps: BTreeMap::from([("ClockStyle".to_string(), 2000)]),
        ..Default::default()
    };
    let p1 = SettingsPayload {
        values: st1.settings_values.clone(),
        stamps: st1.settings_stamps.clone(),
    };
    let p2 = SettingsPayload {
        values: st2.settings_values.clone(),
        stamps: st2.settings_stamps.clone(),
    };
    SettingsSync::merge(&mut pc1, &mut st1, Some(&p2));
    SettingsSync::merge(&mut pc2, &mut st2, Some(&p1));
    assert_eq!(pc1.clock_style, pc2.clock_style);

    // 3. ProfileSync LWW
    let mut sp = AppSettings {
        profile_name: Some("Local".to_string()),
        ..Default::default()
    };
    let mut p_state = SyncState::default();
    let remote_prof = ProfilePayload {
        name: Some("Remote".to_string()),
        status: Some("focus".to_string()),
        color: Some("#0A84FF".to_string()),
        picture: None,
        stamp: 9000,
    };
    let (out_p, applied) = ProfileSync::merge(&mut sp, &mut p_state, Some(&remote_prof), 1000);
    assert!(applied);
    assert_eq!(sp.profile_name.as_deref(), Some("Remote"));
    assert_eq!(out_p.name.as_deref(), Some("Remote"));
    assert!(!ProfileSync::hash(&out_p).is_empty());
}

#[test]
fn t1_14_05_achievements_sync_and_friends_sync_merge() {
    let local = AchievementData {
        counters: BTreeMap::from([("songs".to_string(), 10), ("timers".to_string(), 5)]),
        unlocked: BTreeMap::from([("timer-10".to_string(), 2000)]),
        streak_day: Some("2026-11-30".to_string()),
    };
    let remote = AchievementData {
        counters: BTreeMap::from([("songs".to_string(), 25)]),
        unlocked: BTreeMap::from([
            ("timer-10".to_string(), 1500),
            ("songs-10".to_string(), 1800),
        ]),
        streak_day: Some("2026-12-01".to_string()),
    };
    let merged = AchievementsSync::merge(&local, Some(&remote));
    assert_eq!(merged.counters.get("songs"), Some(&25));
    assert_eq!(merged.counters.get("timers"), Some(&5));
    assert_eq!(merged.unlocked.get("timer-10"), Some(&1500));
    assert_eq!(merged.unlocked.get("songs-10"), Some(&1800));
    assert_eq!(merged.streak_day.as_deref(), Some("2026-12-01"));

    // FriendsSync: add / remove / re-add
    // Since 2.9.2 friends sync keeps only real P-256 friend keys.
    let p256_key = || {
        holm_core::sharing::crypto::base64url_encode(
            &holm_core::sharing::crypto::export_p256_spki_der(
                &holm_core::sharing::crypto::generate_p256_keypair().unwrap(),
            )
            .unwrap(),
        )
    };
    let (key_a, key_b) = (p256_key(), p256_key());
    let f1 = Friend {
        name: "Alice".to_string(),
        topic: "wnf-a".to_string(),
        key: key_a.clone(),
        ..Default::default()
    };
    let f2 = Friend {
        name: "Bob".to_string(),
        topic: "wnf-b".to_string(),
        key: key_b.clone(),
        ..Default::default()
    };
    let mut state = SyncState {
        friends_known: vec![key_a.clone()],
        friends_added: BTreeMap::from([(key_a.clone(), 100)]),
        ..Default::default()
    };
    let remote_friends = holm_core::account::FriendsPayload {
        friends: vec![holm_core::account::SyncedFriend::from_friend(&f2, 200)],
        removed: BTreeMap::from([(key_a.clone(), 300)]),
    };
    let (new_list, payload, changed) =
        FriendsSync::merge(&[f1], &mut state, Some(&remote_friends), 400);
    assert!(changed);
    assert_eq!(new_list.len(), 1);
    assert_eq!(new_list[0].key, key_b);
    assert!(payload.removed.contains_key(&key_a));
}

#[tokio::test]
async fn t1_14_06_identity_sync_state_machine_and_optimistic_concurrency_retry() {
    // 1. All 4 IdentityStep branches
    let empty_state = SyncState::default();
    assert_eq!(
        IdentitySync::decide(Some("fp-a"), 0, None, &empty_state, None),
        IdentityStep::Upload
    );
    assert_eq!(
        IdentitySync::decide(None, 0, Some("fp-b"), &empty_state, None),
        IdentityStep::Adopt
    );
    assert_eq!(
        IdentitySync::decide(Some("fp-a"), 1, Some("fp-b"), &empty_state, None),
        IdentityStep::Ask
    );
    assert_eq!(
        IdentitySync::decide(Some("fp-a"), 1, Some("fp-b"), &empty_state, Some(true)),
        IdentityStep::Adopt
    );
    assert_eq!(
        IdentitySync::decide(Some("fp-a"), 1, Some("fp-b"), &empty_state, Some(false)),
        IdentityStep::Upload
    );
    assert_eq!(
        IdentitySync::decide(Some("fp-a"), 0, Some("fp-a"), &empty_state, None),
        IdentityStep::Nothing
    );

    // 2. Ask -> choose_identity_async + FAILED_PRECONDITION retry
    let fb_srv = LoopbackFirebaseServer::start().await;
    let _ro = ReadOnlyGuard::new(false);

    // First PC signs up with its own identity & 1 friend
    let dir1 = TempDir::new_private("t1-14-06-pc1");
    let set1 = Arc::new(Mutex::new(AppSettings::default()));
    let fr1 = FriendsService::new_with_endpoints(
        Arc::clone(&set1),
        Arc::new(UnixIdentitySeal::new(dir1.path())),
        Some(dir1.path().to_path_buf()),
        InboxEndpoints::default(),
        false,
        FriendsCallbacks::default(),
    );
    let me1 = fr1.ensure_me().unwrap();
    let fb1 = FirebaseClient::with_endpoints_for_tests(
        "k",
        "holm-accounts",
        fb_srv.endpoints(),
        true,
    )
    .unwrap();
    let svc1 = AccountService::new(
        set1,
        Arc::new(Mutex::new(AchievementBook::new(None))),
        fr1,
        Arc::new(UnixIdentitySeal::new(dir1.path())),
        dir1.path().to_path_buf(),
        AccountCallbacks::default(),
        Some(fb1),
    )
    .unwrap();
    svc1.sign_up_async("id@example.com", "Pass123456!").await.unwrap();

    // Second PC already has its own identity + a friend -> Ask triggered
    let dir2 = TempDir::new_private("t1-14-06-pc2");
    let dummy_friend = FriendIdentity::create_in("Pal", None, InboxEndpoints::default())
        .unwrap()
        .as_friend();
    let set2 = Arc::new(Mutex::new(AppSettings {
        friends: vec![dummy_friend],
        ..Default::default()
    }));
    let fr2 = FriendsService::new_with_endpoints(
        Arc::clone(&set2),
        Arc::new(UnixIdentitySeal::new(dir2.path())),
        Some(dir2.path().to_path_buf()),
        InboxEndpoints::default(),
        false,
        FriendsCallbacks::default(),
    );
    fr2.ensure_me().unwrap();

    let asked = Arc::new(AtomicBool::new(false));
    let asked_cl = Arc::clone(&asked);
    let fb2 = FirebaseClient::with_endpoints_for_tests(
        "k",
        "holm-accounts",
        fb_srv.endpoints(),
        true,
    )
    .unwrap();
    let svc2 = AccountService::new(
        set2,
        Arc::new(Mutex::new(AchievementBook::new(None))),
        fr2.clone(),
        Arc::new(UnixIdentitySeal::new(dir2.path())),
        dir2.path().to_path_buf(),
        AccountCallbacks {
            on_identity_question: Some(Arc::new(move || asked_cl.store(true, Ordering::SeqCst))),
            ..Default::default()
        },
        Some(fb2),
    )
    .unwrap();
    svc2.sign_in_async("id@example.com", "Pass123456!").await.unwrap();
    assert!(asked.load(Ordering::SeqCst));

    // Inject 1 FAILED_PRECONDITION race; choose_identity_async(true) retries and converges!
    fb_srv.set_fail_patch_precondition_count(1);
    svc2.choose_identity_async(true).await;
    assert_eq!(fr2.export_identity().unwrap().topic, me1.topic);
    assert!(svc2.problem().is_none());
}

// ============================================================================
// Feature #15: holm-gif Hardened GIF Handling (T1-15-01 .. T1-15-06)
// ============================================================================

#[test]
fn t1_15_01_gif_inspector_and_decoder_valid_rgba_and_bgra() {
    let gif = minimal_1x1_gif(10, 20, 30);
    let insp = GifInspector::check(&gif).unwrap();
    assert_eq!((insp.width, insp.height, insp.frames), (1, 1, 1));

    let rgba = GifDecoder::decode_with_options(
        &gif,
        holm_gif::DecodeOptions {
            max_side: 320,
            max_frames: 120,
            format: PixelFormat::Rgba8Premul,
            cancel: None,
        },
    )
    .unwrap();
    assert_eq!(rgba.frames[0].pixels, vec![10, 20, 30, 255]);

    let bgra = GifDecoder::decode_with_options(
        &gif,
        holm_gif::DecodeOptions {
            max_side: 320,
            max_frames: 120,
            format: PixelFormat::Bgra8Premul,
            cancel: None,
        },
    )
    .unwrap();
    assert_eq!(bgra.frames[0].pixels, vec![30, 20, 10, 255]);
}

#[test]
fn t1_15_02_gif_inspector_truncated_frame_recovery() {
    let full = build_multi_frame_gif(4, 4, 2, 5);
    let truncated = &full[..full.len() - 6];
    let repaired = GifInspector::check(truncated).unwrap();
    assert_eq!(repaired.frames, 1);
    assert_eq!(repaired.data.last().copied(), Some(0x3B));
    let anim = GifDecoder::decode(&repaired.data, 320, 120).unwrap();
    assert_eq!(anim.frames.len(), 1);
}

#[test]
fn t1_15_03_gif_decoder_downscale_and_frame_stepping() {
    let big = build_multi_frame_gif(640, 480, 2, 5);
    let scaled = GifDecoder::decode(&big, 320, 120).unwrap();
    assert_eq!((scaled.width, scaled.height), (320, 240));

    assert_eq!(GifDecoder::step(150, 120), 2);
    let many = build_multi_frame_gif(2, 2, 150, 5);
    let decoded = GifDecoder::decode(&many, 320, 120).unwrap();
    assert!(decoded.frames.len() <= 120);
    assert_eq!(decoded.total_duration_ms, 150 * 50);
}

#[test]
fn t1_15_04_gif_decoder_disposal_2_and_disposal_3_restore_previous() {
    // 2x1 canvas:
    // GCT: 0 = red (255,0,0), 1 = green (0,255,0), 2 = blue (0,0,255), 3 = black
    // Frame 0 (disposal 0, none): full 2x1 red
    // Frame 1 (disposal 3, restore previous): left pixel green
    // Frame 2 (disposal 2, restore background): right pixel blue -> frame 2 starts from frame 0 (red, red), blits blue on right => [red, blue]
    // Frame 3: transparent right pixel -> after disposal 2 of right pixel, right pixel becomes transparent [0,0,0,0]!
    let mut gif = Vec::new();
    gif.extend_from_slice(b"GIF89a");
    gif.extend_from_slice(&2u16.to_le_bytes());
    gif.extend_from_slice(&1u16.to_le_bytes());
    gif.push(0x81); // 4-color GCT
    gif.push(0);
    gif.push(0);
    gif.extend_from_slice(&[255, 0, 0, 0, 255, 0, 0, 0, 255, 0, 0, 0]);

    // Frame 0: full 2x1 index 0 (red), disposal 0
    gif.extend_from_slice(&[0x21, 0xF9, 0x04, 0x00, 5, 0, 0, 0]);
    gif.extend_from_slice(&[0x2C, 0, 0, 0, 0, 2, 0, 1, 0, 0]);
    gif.extend_from_slice(&encode_lzw_indices(2, &[0, 0]));

    // Frame 1: 1x1 at (0,0) index 1 (green), disposal 3 (bits 2..4 = 3 -> 0x0C)
    gif.extend_from_slice(&[0x21, 0xF9, 0x04, 0x0C, 5, 0, 0, 0]);
    gif.extend_from_slice(&[0x2C, 0, 0, 0, 0, 1, 0, 1, 0, 0]);
    gif.extend_from_slice(&encode_lzw_indices(2, &[1]));

    // Frame 2: 1x1 at (1,0) index 2 (blue), disposal 2 (0x08)
    gif.extend_from_slice(&[0x21, 0xF9, 0x04, 0x08, 5, 0, 0, 0]);
    gif.extend_from_slice(&[0x2C, 1, 0, 0, 0, 1, 0, 1, 0, 0]);
    gif.extend_from_slice(&encode_lzw_indices(2, &[2]));

    // Frame 3: 1x1 at (1,0) transparent (index 3, flag 0x01)
    gif.extend_from_slice(&[0x21, 0xF9, 0x04, 0x01, 5, 0, 3, 0]);
    gif.extend_from_slice(&[0x2C, 1, 0, 0, 0, 1, 0, 1, 0, 0]);
    gif.extend_from_slice(&encode_lzw_indices(2, &[3]));
    gif.push(0x3B);

    let anim = GifDecoder::decode(&gif, 320, 120).unwrap();
    assert_eq!(anim.frames.len(), 4);
    assert_eq!(anim.frames[0].pixels, vec![255, 0, 0, 255, 255, 0, 0, 255]);
    assert_eq!(anim.frames[1].pixels, vec![0, 255, 0, 255, 255, 0, 0, 255]);
    // Disposal 3 restored left pixel to red before frame 2 blitted blue on right:
    assert_eq!(anim.frames[2].pixels, vec![255, 0, 0, 255, 0, 0, 255, 255]);
    // Disposal 2 cleared right pixel before frame 3 blitted transparent pixel:
    assert_eq!(anim.frames[3].pixels, vec![255, 0, 0, 255, 0, 0, 0, 0]);
}

/// Opaque-box `GifCache` disk-seeding, `file_for` naming, `release_decoded`, offline mode,
/// `KEEP_DECODED` (24-item) LRU eviction, and `KEEP_BYTES` (96 MiB) memory-budget eviction.
///
/// Note on opaque-box scope: `GifCache::with_folder` forces `https_only(true)` +
/// `SafeDnsResolver::new(false)` and `GifCache::with_test_client` is `#[cfg(test)] pub(crate)`.
/// Live HTTP CDN fetch, `0o600` disk-save permissions (`SecurityGuards::write_private_file`),
/// and `KEEP_FILES = 150` disk pruning reside in `holm-gif`'s unit suite
/// (`crates/holm-gif/src/cache.rs:625-989`).
#[tokio::test]
async fn t1_15_05_gif_cache_disk_seed_file_for_release_decoded_offline_and_memory_lru() {
    let dir = TempDir::new_private("t1-15-05");
    let cache = GifCache::with_folder(dir.path().to_path_buf());
    let gif = minimal_1x1_gif(12, 34, 56);

    // Seed 26 trusted CDN files on disk
    let mut urls = Vec::new();
    for i in 0..26 {
        let u = format!("https://media.giphy.com/media/item{i}/giphy.gif");
        let p = cache.file_for(&u);
        let fname = p.file_name().unwrap().to_str().unwrap();
        assert_eq!(fname.len(), 36);
        assert!(fname[..32].chars().all(|c| matches!(c, '0'..='9' | 'A'..='F')));
        fs::write(&p, &gif).unwrap();
        urls.push(u);
    }

    for u in &urls {
        let anim = cache.load(u, 320, 120).await.unwrap();
        assert_eq!((anim.width, anim.height), (1, 1));
    }

    // Switch offline: check retained 24 items FIRST (so misses don't trigger further LRU evictions),
    // then verify the oldest 2 evicted entries return None offline.
    cache.set_offline(true);
    for u in &urls[2..] {
        assert!(cache.load(u, 320, 120).await.is_some());
    }
    assert!(cache.load(&urls[0], 320, 120).await.is_none());
    assert!(cache.load(&urls[1], 320, 120).await.is_none());

    // release_decoded clears all memory entries -> offline returns None for everything
    cache.release_decoded();
    assert!(cache.load(&urls[25], 320, 120).await.is_none());

    // Verify KEEP_BYTES (96 MiB) memory budget eviction even when entry count (7) <= KEEP_DECODED (24):
    // 4 frames x 1024x1024 RGBA = 16 MiB per decoded animation; 7 items = 112 MiB > 96 MiB.
    let dir_mem = TempDir::new_private("t1-15-05-mem");
    let mem_cache = GifCache::with_folder(dir_mem.path().to_path_buf());
    let big_16mib_gif = build_multi_frame_gif(1024, 1024, 4, 5);
    let mut mem_urls = Vec::new();
    for i in 0..7 {
        let u = format!("https://media.giphy.com/media/mem16m_{i}/giphy.gif");
        fs::write(mem_cache.file_for(&u), &big_16mib_gif).unwrap();
        mem_urls.push(u);
    }
    for u in &mem_urls {
        let anim = mem_cache.load(u, 1024, 120).await.unwrap();
        assert_eq!(anim.bytes, 16 * 1024 * 1024);
    }
    mem_cache.set_offline(true);
    for u in &mem_urls[1..] {
        assert!(mem_cache.load(u, 1024, 120).await.is_some());
    }
    assert!(
        mem_cache.load(&mem_urls[0], 1024, 120).await.is_none(),
        "oldest 16 MiB entry must be evicted when total > KEEP_BYTES (96 MiB)"
    );
}

#[test]
fn t1_15_06_gif_playback_state_25fps_cap_and_visibility_window_hover_gating() {
    let anim = Arc::new(
        GifDecoder::decode(
            &load_golden_crypto()["gif"]["valid"][1]["hex"]
                .as_str()
                .map(|h| hex::decode(h).unwrap())
                .unwrap(),
            320,
            120,
        )
        .unwrap(),
    );
    const { assert!(GifPlaybackState::MIN_FRAME_DELAY_MS == 40); }

    let mut player = GifPlaybackState::new(anim, true, true);
    assert!(!player.should_tick()); // hover_only requires hovered=true

    player.set_hovered(true);
    assert!(player.should_tick());
    assert_eq!(player.advance_if_due(1000), None); // baseline
    assert_eq!(player.advance_if_due(1099), None);
    assert_eq!(player.advance_if_due(1100), Some(1)); // frame 0 delay = 100ms
    assert_eq!(player.current_delay_ms(), 50); // frame 1 delay = 50ms >= 40ms
    assert_eq!(player.advance_if_due(1150), Some(0));

    // Gating pauses & resets baseline so resuming later doesn't jump
    player.set_window_active(false);
    assert!(!player.should_tick());
    player.set_window_active(true);
    assert_eq!(player.advance_if_due(5000), None);
    assert_eq!(player.advance_if_due(5100), Some(1));

    player.set_visible(false);
    assert!(!player.should_tick());
    player.set_visible(true);
    player.set_attached(false);
    assert!(!player.should_tick());
    player.set_attached(true);
    player.set_animate_enabled(false);
    assert!(!player.should_tick());
}

// ============================================================================
// Deferred M2 HTTP / Sync Checks
// ============================================================================

#[tokio::test]
async fn t1_m2_def_safe_dns_resolver_http_loopback_client() {
    holm_core::ensure_rustls_provider();
    let srv = LoopbackHttpServer::start_scripted(vec![
        ScriptedResponse::ok("pong"),
        ScriptedResponse::ok("pong"),
    ])
    .await;

    // 1. Disallowed: reqwest using SafeDnsResolver::with_loopback_allowed(false) never hits server
    let blocked_client = reqwest::Client::builder()
        .dns_resolver(Arc::new(SafeDnsResolver::with_loopback_allowed(false)))
        .no_proxy()
        .build()
        .unwrap();
    assert!(
        blocked_client
            .get(format!("http://localhost:{}/ping", srv.port()))
            .send()
            .await
            .is_err()
    );
    assert_eq!(srv.request_count(), 0);

    // Also FriendInbox::post_async & FirebaseClient::with_endpoints_for_tests(..., false) reject loopback
    let lena = FriendIdentity::create_in("Lena", None, InboxEndpoints::default()).unwrap();
    let mut f = lena.as_friend();
    f.server = Some(srv.base_url());
    assert!(
        FriendInbox::post_async(
            &f,
            "wnf1 x",
            false,
            false,
            &InboxEndpoints::default(),
            false,
            &CancelToken::new(),
        )
        .await
        .is_err()
    );
    assert!(
        FirebaseClient::with_endpoints_for_tests(
            "k",
            "p",
            holm_core::account::FirebaseEndpoints {
                auth_base_url: srv.base_url(),
                token_url: srv.url("/token"),
                firestore_base_url: srv.base_url(),
            },
            false,
        )
        .is_err()
    );
    assert_eq!(srv.request_count(), 0);

    // 2. Allowed: SafeDnsResolver::with_loopback_allowed(true) reaches loopback server cleanly
    let allowed_client = reqwest::Client::builder()
        .dns_resolver(Arc::new(SafeDnsResolver::with_loopback_allowed(true)))
        .no_proxy()
        .build()
        .unwrap();
    let resp = allowed_client
        .get(format!("http://localhost:{}/ping", srv.port()))
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), 200);
    assert_eq!(resp.text().await.unwrap(), "pong");
    assert_eq!(srv.request_count(), 1);
}

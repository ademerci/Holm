//! M4 client: memory 25 s after start, then one wss:// connection to the local test server
//! (certificate checked by the platform verifier against the system store), memory 25 s later.
//! Usage: probe-tls <port> [wait-seconds, default 25]
use std::{net::TcpStream, sync::Arc, thread::sleep, time::Duration};

use rustls::{ClientConfig, ClientConnection, StreamOwned, pki_types::ServerName};
use rustls_platform_verifier::ConfigVerifierExt;
use tungstenite::{Message, client};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let port: u16 = args.get(1).and_then(|p| p.parse().ok()).expect("usage: probe-tls <port> [seconds]");
    let wait = Duration::from_secs(args.get(2).and_then(|s| s.parse().ok()).unwrap_or(25));

    sleep(wait);
    let before = memory();

    rustls::crypto::aws_lc_rs::default_provider().install_default().expect("provider");
    let config = ClientConfig::with_platform_verifier().expect("platform verifier");
    let name = ServerName::try_from("localhost").unwrap();
    let conn = ClientConnection::new(Arc::new(config), name).expect("tls client");
    let tcp = TcpStream::connect(("127.0.0.1", port)).expect("connect 127.0.0.1"); // never a live host
    let tls = StreamOwned::new(conn, tcp);
    let (mut ws, _) = client("wss://localhost/m4", tls).expect("tls + websocket handshake (certificate check)");
    ws.send(Message::text("m4")).expect("send");
    let echo = ws.read().expect("read echo");
    assert_eq!(echo, Message::text("m4"), "echo mismatch");

    sleep(wait); // the connection stays open while measuring
    let after = memory();
    let _ = ws.close(None);
    let _ = ws.flush();

    println!("| M4 TLS probe ({}) | private MiB | working set / resident MiB |", std::env::consts::OS);
    println!("|---|---|---|");
    println!("| before connecting | {:.2} | {:.2} |", before.0, before.1);
    println!("| connected | {:.2} | {:.2} |", after.0, after.1);
    println!("| growth | {:.2} | {:.2} |", after.0 - before.0, after.1 - before.1);
    println!("certificate check: passed (platform verifier)");
}

const MIB: f64 = 1024.0 * 1024.0;

/// (private, working set) in MiB.
#[cfg(windows)]
fn memory() -> (f64, f64) {
    use windows_sys::Win32::System::{ProcessStatus::*, Threading::GetCurrentProcess};
    let mut c: PROCESS_MEMORY_COUNTERS_EX = unsafe { std::mem::zeroed() };
    c.cb = size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
    let ok = unsafe { GetProcessMemoryInfo(GetCurrentProcess(), &mut c as *mut _ as *mut _, c.cb) };
    assert!(ok != 0, "GetProcessMemoryInfo failed");
    (c.PrivateUsage as f64 / MIB, c.WorkingSetSize as f64 / MIB)
}

/// (anonymous resident, resident) in MiB from /proc/self/status.
#[cfg(not(windows))]
fn memory() -> (f64, f64) {
    let s = std::fs::read_to_string("/proc/self/status").expect("/proc/self/status");
    let kib = |key: &str| {
        s.lines().find(|l| l.starts_with(key)).and_then(|l| l.split_whitespace().nth(1)).and_then(|v| v.parse::<f64>().ok()).expect(key)
    };
    (kib("RssAnon:") / 1024.0, kib("VmRSS:") / 1024.0)
}

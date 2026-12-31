//! M4 local test server: wss on 127.0.0.1 only, echoes text until the client closes.
//! The certificate and key are made anew by the CI job each run (never real Holm keys).
//! Usage: probe-tls-server <port> <server-cert.pem> <server-key.pem>
use std::{net::TcpListener, sync::Arc};

use rustls::{
    ServerConfig, ServerConnection, StreamOwned,
    pki_types::{CertificateDer, PrivateKeyDer, pem::PemObject},
};
use tungstenite::{Message, accept};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    assert!(args.len() == 4, "usage: probe-tls-server <port> <cert.pem> <key.pem>");
    let certs: Vec<CertificateDer> = CertificateDer::pem_file_iter(&args[2]).expect("cert file").map(|c| c.expect("cert")).collect();
    let key = PrivateKeyDer::from_pem_file(&args[3]).expect("key file");
    let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    let config = ServerConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .expect("versions")
        .with_no_client_auth()
        .with_single_cert(certs, key)
        .expect("server cert");
    let config = Arc::new(config);

    let listener = TcpListener::bind(("127.0.0.1", args[1].parse::<u16>().expect("port"))).expect("bind 127.0.0.1");
    println!("listening on 127.0.0.1:{}", args[1]);
    let (tcp, _) = listener.accept().expect("accept");
    let tls = StreamOwned::new(ServerConnection::new(config).expect("tls server"), tcp);
    let mut ws = accept(tls).expect("websocket handshake");
    loop {
        match ws.read() {
            Ok(m @ Message::Text(_)) => ws.send(m).expect("echo"),
            Ok(Message::Close(_)) | Err(_) => break,
            Ok(_) => {}
        }
    }
    println!("client closed");
}

//! The system's name lookup and TCP connect: the one place in Holm that opens a TCP connection (`dialler.md` T1).
use std::{
    io,
    net::{SocketAddr, TcpStream, ToSocketAddrs},
    time::Duration,
};

/// Name lookup and TCP connect. Both block; the dialler runs them on helper threads. Tests give a recording fake.
pub trait Wire: Send + Sync {
    fn lookup(&self, host: &str, port: u16) -> io::Result<Vec<SocketAddr>>;
    fn connect(&self, addr: SocketAddr, timeout: Duration) -> io::Result<TcpStream>;
}

/// The system's wire.
pub struct SystemWire;

impl Wire for SystemWire {
    fn lookup(&self, host: &str, port: u16) -> io::Result<Vec<SocketAddr>> {
        Ok((host, port).to_socket_addrs()?.collect())
    }

    fn connect(&self, addr: SocketAddr, timeout: Duration) -> io::Result<TcpStream> {
        TcpStream::connect_timeout(&addr, timeout.max(Duration::from_millis(1)))
    }
}

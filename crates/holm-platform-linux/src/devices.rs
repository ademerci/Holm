//! Devices and network that need no bus (platform-linux.md S.3, D.1, D.4): the cheap start checks of the capability rows
//! `AppVolume` to `Dictation`, the battery folder, and the adapter list from `getifaddrs`.

use std::collections::BTreeMap;
use std::ffi::{CStr, CString};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, UdpSocket};
use std::path::Path;

use holm_platform::Adapter;

use crate::pure::sys;

/// S.3: a library is there if it loads; it is unloaded again at once.
pub fn library_loads(name: &str) -> bool {
    let Ok(c) = CString::new(name) else {
        return false;
    };
    let h = unsafe { libc::dlopen(c.as_ptr(), libc::RTLD_LAZY | libc::RTLD_LOCAL) };
    if h.is_null() {
        return false;
    }
    unsafe { libc::dlclose(h) };
    true
}

/// S.3: the session bus if `DBUS_SESSION_BUS_ADDRESS` is set or `$XDG_RUNTIME_DIR/bus` exists.
pub fn session_bus(address: Option<&str>, runtime_dir: Option<&str>) -> bool {
    address.is_some_and(|a| !a.is_empty())
        || runtime_dir
            .filter(|d| d.starts_with('/'))
            .is_some_and(|d| Path::new(d).join("bus").exists())
}

/// S.3: the system bus if its socket exists.
pub fn system_bus(socket: &Path) -> bool {
    socket.exists()
}

/// S.3: BlueZ with an adapter needs the system bus and an `hci` entry in the bluetooth class folder.
pub fn bluetooth_adapter(system_bus: bool, class_folder: &Path) -> bool {
    system_bus
        && std::fs::read_dir(class_folder)
            .into_iter()
            .flatten()
            .flatten()
            .any(|e| e.file_name().to_string_lossy().starts_with("hci"))
}

/// S.3 and F.6: Handy found by the helper program rule.
pub fn handy(path_var: &str) -> bool {
    sys::find_helper(path_var, "handy").is_some()
}

/// D.1: whether the folder holds a computer battery (capability `Battery`).
pub fn has_battery(power_folder: &Path) -> bool {
    sys::battery(power_folder).percent.is_some()
}

fn prefix(mask: &[u8]) -> u32 {
    mask.iter().map(|b| b.count_ones()).sum()
}

fn sockaddr_ip(sa: *const libc::sockaddr) -> Option<(IpAddr, Vec<u8>)> {
    if sa.is_null() {
        return None;
    }
    match unsafe { (*sa).sa_family } as i32 {
        libc::AF_INET => {
            let s = unsafe { &*(sa as *const libc::sockaddr_in) };
            let b = s.sin_addr.s_addr.to_ne_bytes();
            Some((IpAddr::V4(Ipv4Addr::from(b)), b.to_vec()))
        }
        libc::AF_INET6 => {
            let s = unsafe { &*(sa as *const libc::sockaddr_in6) };
            Some((
                IpAddr::V6(Ipv6Addr::from(s.sin6_addr.s6_addr)),
                s.sin6_addr.s6_addr.to_vec(),
            ))
        }
        _ => None,
    }
}

/// The address the system picks for a UDP socket "connected" to a documentation address (sends nothing).
fn route_source() -> Vec<IpAddr> {
    let pick = |bind: &str, to: &str| {
        let s = UdpSocket::bind(bind).ok()?;
        s.connect(to).ok()?;
        s.local_addr().ok().map(|a| a.ip())
    };
    pick("0.0.0.0:0", "192.0.2.1:9")
        .or_else(|| pick("[::]:0", "[2001:db8::1]:9"))
        .into_iter()
        .collect()
}

/// D.4: every interface that is up and running, without loopback; addresses as `address/prefix`.
pub fn adapters() -> Vec<Adapter> {
    adapters_in(Path::new("/sys/class/net"))
}

pub fn adapters_in(net_class: &Path) -> Vec<Adapter> {
    let mut head: *mut libc::ifaddrs = std::ptr::null_mut();
    if unsafe { libc::getifaddrs(&mut head) } != 0 {
        return Vec::new();
    }
    let want = (libc::IFF_UP | libc::IFF_RUNNING) as u32;
    let mut by_name: BTreeMap<String, Vec<(IpAddr, String)>> = BTreeMap::new();
    let mut p = head;
    while !p.is_null() {
        let i = unsafe { &*p };
        p = i.ifa_next;
        if i.ifa_flags & want != want || i.ifa_flags & libc::IFF_LOOPBACK as u32 != 0 {
            continue;
        }
        let name = unsafe { CStr::from_ptr(i.ifa_name) }
            .to_string_lossy()
            .into_owned();
        let row = by_name.entry(name).or_default();
        if let (Some((ip, _)), Some((_, mask))) =
            (sockaddr_ip(i.ifa_addr), sockaddr_ip(i.ifa_netmask))
        {
            row.push((ip, format!("{ip}/{}", prefix(&mask))));
        }
    }
    unsafe { libc::freeifaddrs(head) };
    let source = route_source();
    by_name
        .into_iter()
        .map(|(name, addrs)| {
            let dir = net_class.join(&name);
            let kind = std::fs::read_to_string(dir.join("type")).ok();
            Adapter {
                tunnel: dir.join("tun_flags").exists()
                    || kind.as_deref().map(str::trim) != Some("1"),
                default_route: addrs.iter().any(|(ip, _)| source.contains(ip)),
                description: name.clone(),
                windows_vpn: false,
                addresses: addrs.into_iter().map(|(_, a)| a).collect(),
                name,
            }
        })
        .collect()
}

/// D.4 without NetworkManager: online while any interface but loopback is up and running.
pub fn online_without_network_manager() -> bool {
    !adapters().is_empty()
}

/// M.3: a cover file opened with `O_NOFOLLOW | O_NONBLOCK` (a pipe cannot hold the job), regular by `fstat`, at most
/// 8 MiB. The reading runs on a spare thread that is left behind after 6 s; the answer is none then.
pub fn read_cover_file(p: &Path) -> Option<Vec<u8>> {
    read_cover_file_within(p, std::time::Duration::from_secs(6))
}

pub fn read_cover_file_within(p: &Path, limit: std::time::Duration) -> Option<Vec<u8>> {
    use std::io::Read;
    use std::os::unix::fs::OpenOptionsExt;
    let p = p.to_path_buf();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let r = (|| {
            let f = std::fs::OpenOptions::new()
                .read(true)
                .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_CLOEXEC)
                .open(&p)
                .ok()?;
            let m = f.metadata().ok()?;
            if !m.is_file() || m.len() > crate::pure::media::COVER_MAX as u64 {
                return None;
            }
            let mut out = Vec::new();
            f.take(crate::pure::media::COVER_MAX as u64 + 1)
                .read_to_end(&mut out)
                .ok()?;
            (out.len() <= crate::pure::media::COVER_MAX).then_some(out)
        })();
        let _ = tx.send(r);
    });
    rx.recv_timeout(limit).ok().flatten()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn library_check_loads_and_refuses() {
        assert!(library_loads("libc.so.6"));
        assert!(!library_loads("libholm-not-there.so.0"));
        assert!(!library_loads("bad\0name"));
    }

    #[test]
    fn bus_checks() {
        let d = sys::temp("bus");
        assert!(session_bus(Some("unix:path=/x"), None));
        assert!(!session_bus(Some(""), None));
        assert!(!session_bus(None, d.to_str()));
        assert!(!session_bus(None, Some("relative")));
        std::fs::write(d.join("bus"), b"").unwrap();
        assert!(session_bus(None, d.to_str()));
        assert!(system_bus(&d.join("bus")));
        assert!(!system_bus(&d.join("none")));
    }

    #[test]
    fn bluetooth_needs_bus_and_hci() {
        let d = sys::temp("bt");
        assert!(!bluetooth_adapter(true, &d));
        std::fs::create_dir(d.join("hci0")).unwrap();
        assert!(bluetooth_adapter(true, &d));
        assert!(!bluetooth_adapter(false, &d));
        assert!(!bluetooth_adapter(true, &d.join("missing")));
    }

    #[test]
    fn handy_by_path_rule() {
        use std::os::unix::fs::PermissionsExt;
        let d = sys::temp("handy");
        let f = d.join("handy");
        std::fs::write(&f, b"#!/bin/sh\n").unwrap();
        std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert!(handy(d.to_str().unwrap()));
        assert!(!handy("."));
        assert!(!handy(""));
    }

    #[test]
    fn real_adapters_skip_loopback() {
        let list = adapters();
        assert!(
            list.iter()
                .all(|a| a.name != "lo" && a.description == a.name && !a.windows_vpn)
        );
        for a in &list {
            assert!(a.addresses.iter().all(|s| s.contains('/')), "{a:?}");
        }
        assert!(list.iter().filter(|a| a.default_route).count() <= list.len());
        assert_eq!(online_without_network_manager(), !list.is_empty());
    }

    #[test]
    fn prefix_counts_mask_bits() {
        assert_eq!(prefix(&[255, 255, 255, 0]), 24);
        assert_eq!(prefix(&[0; 16]), 0);
    }
}

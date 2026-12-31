//! Which VPN is connected, from the adapters that are up (`notifications.md` S3, NTF-019).

use std::net::IpAddr;

/// One adapter that is up.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Adapter {
    pub name: String,
    pub description: String,
    /// A connection made in Windows' own VPN settings; `name` is then the user's name for it.
    pub windows_vpn: bool,
    pub tunnel: bool,
    pub addresses: Vec<IpAddr>,
    pub default_route: bool,
}

const NEVER: [&str; 14] = [
    "hyper-v",
    "vethernet",
    "virtualbox",
    "vmware",
    "loopback",
    "teredo",
    "isatap",
    "6to4",
    "ip-https",
    "bluetooth",
    "wsl",
    "docker",
    "npcap",
    "kernel debug",
];

/// The words of NTF-019, first fit wins.
const WORDS: [(&str, &str); 27] = [
    ("nordlynx", "NordVPN"),
    ("nordvpn", "NordVPN"),
    ("protonvpn", "Proton VPN"),
    ("proton vpn", "Proton VPN"),
    ("mullvad", "Mullvad"),
    ("expressvpn", "ExpressVPN"),
    ("surfshark", "Surfshark"),
    ("cyberghost", "CyberGhost"),
    ("windscribe", "Windscribe"),
    ("private internet access", "PIA"),
    ("cloudflare warp", "Cloudflare WARP"),
    ("anyconnect", "Cisco AnyConnect"),
    ("cisco", "Cisco VPN"),
    ("pangp", "GlobalProtect"),
    ("globalprotect", "GlobalProtect"),
    ("forticlient", "FortiClient"),
    ("fortinet", "FortiClient"),
    ("pulse secure", "Pulse Secure"),
    ("ivanti", "Ivanti"),
    ("sonicwall", "SonicWall"),
    ("check point", "Check Point"),
    ("zscaler", "Zscaler"),
    ("wireguard", "WireGuard"),
    ("openvpn", "OpenVPN"),
    ("tap-windows", "OpenVPN"),
    ("wintun", "VPN"),
    ("vpn", "VPN"),
];

/// The plain name of an unnamed tunnel: the line then shows no name.
pub const PLAIN: &str = "VPN";
pub const EXIT_NODE: &str = "Tailscale · exit node";

fn in_tailnet(a: &IpAddr) -> bool {
    match a {
        IpAddr::V4(v) => {
            let o = v.octets();
            o[0] == 100 && (o[1] & 0xC0) == 64
        }
        IpAddr::V6(v) => {
            let s = v.segments();
            s[0] == 0xfd7a && s[1] == 0x115c && s[2] == 0xa1e0
        }
    }
}

fn one(a: &Adapter, unix_names: bool) -> Option<String> {
    let text = format!("{} {}", a.name, a.description).to_lowercase();
    if NEVER.iter().any(|w| text.contains(w)) {
        return None;
    }
    if text.contains("tailscale") {
        return a.addresses.iter().any(in_tailnet).then(|| {
            if a.default_route {
                EXIT_NODE.to_string()
            } else {
                "Tailscale".to_string()
            }
        });
    }
    if a.windows_vpn {
        return Some(a.name.clone());
    }
    if let Some((_, n)) = WORDS.iter().find(|(w, _)| text.contains(w)) {
        return Some(n.to_string());
    }
    if unix_names {
        let n = a.name.to_lowercase();
        if n.starts_with("wg") {
            return Some("WireGuard".into());
        }
        if n.starts_with("ppp") {
            return Some(PLAIN.into());
        }
        if n.starts_with("tun") || n.starts_with("utun") {
            return a
                .addresses
                .iter()
                .any(|x| x.is_ipv4())
                .then(|| PLAIN.into());
        }
    }
    a.tunnel.then(|| PLAIN.into())
}

/// S3: the name of the connected VPN, or none.
pub fn name(adapters: &[Adapter], unix_names: bool) -> Option<String> {
    let found: Vec<String> = adapters.iter().filter_map(|a| one(a, unix_names)).collect();
    if let Some(x) = found.iter().find(|n| *n == EXIT_NODE) {
        return Some(x.clone());
    }
    found
        .iter()
        .find(|n| *n != "Tailscale")
        .or(found.first())
        .cloned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ad(name: &str, desc: &str, addrs: &[&str]) -> Adapter {
        Adapter {
            name: name.into(),
            description: desc.into(),
            addresses: addrs.iter().map(|a| a.parse().unwrap()).collect(),
            ..Adapter::default()
        }
    }

    #[test]
    fn vpn_name_table() {
        let wg = ad("wg-home", "WireGuard Tunnel", &["10.0.0.2"]);
        assert_eq!(
            name(std::slice::from_ref(&wg), false).as_deref(),
            Some("WireGuard")
        );
        let hv = ad(
            "vEthernet (Default Switch)",
            "Hyper-V Virtual Ethernet Adapter",
            &[],
        );
        assert_eq!(name(&[hv], false), None);
        // Not up means not in the list at all.
        assert_eq!(name(&[], false), None);
        let ts = ad("Tailscale", "Tailscale Tunnel", &["100.101.1.2"]);
        assert_eq!(
            name(std::slice::from_ref(&ts), false).as_deref(),
            Some("Tailscale")
        );
        let ts_exit = Adapter {
            default_route: true,
            ..ts.clone()
        };
        assert_eq!(
            name(std::slice::from_ref(&ts_exit), false).as_deref(),
            Some(EXIT_NODE)
        );
        let nord = ad("NordLynx", "NordLynx Tunnel", &["10.5.0.2"]);
        assert_eq!(
            name(&[ts.clone(), nord.clone()], false).as_deref(),
            Some("NordVPN")
        );
        assert_eq!(name(&[nord, ts_exit], false).as_deref(), Some(EXIT_NODE));
        // Tailscale outside its own network counts not.
        assert_eq!(name(&[ad("tailscale0", "", &["192.168.1.2"])], true), None);
        assert_eq!(
            name(&[ad("tailscale0", "", &["fd7a:115c:a1e0::1"])], true).as_deref(),
            Some("Tailscale")
        );
    }

    #[test]
    fn linux_interface_names() {
        assert_eq!(name(&[ad("tun0", "", &["fe80::1"])], true), None);
        assert_eq!(
            name(&[ad("tun0", "", &["10.8.0.2"])], true).as_deref(),
            Some(PLAIN)
        );
        assert_eq!(
            name(&[ad("wg0", "", &[])], true).as_deref(),
            Some("WireGuard")
        );
        assert_eq!(name(&[ad("ppp0", "", &[])], true).as_deref(), Some(PLAIN));
        // Windows does not go by interface names.
        assert_eq!(name(&[ad("tun0", "", &["10.8.0.2"])], false), None);
        let mut t = ad("tun0", "", &[]);
        t.tunnel = true;
        // On Linux a tun without IPv4 is no VPN, its tunnel flag does not count.
        assert_eq!(name(&[t.clone()], true), None);
        assert_eq!(name(&[t], false).as_deref(), Some(PLAIN));
    }

    #[test]
    fn windows_own_connection_and_words() {
        let mut w = ad("Office", "WAN Miniport (IKEv2)", &[]);
        w.windows_vpn = true;
        assert_eq!(name(&[w], false).as_deref(), Some("Office"));
        assert_eq!(
            name(&[ad("x", "Cisco AnyConnect Secure Mobility", &[])], false).as_deref(),
            Some("Cisco AnyConnect")
        );
        assert_eq!(
            name(&[ad("x", "TAP-Windows Adapter V9", &[])], false).as_deref(),
            Some("OpenVPN")
        );
        assert_eq!(name(&[ad("x", "Docker VPN thing", &[])], false), None);
    }
}

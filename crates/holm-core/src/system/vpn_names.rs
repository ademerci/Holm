use std::net::IpAddr;

/// Subset of .NET `NetworkInterfaceType` needed by `VpnNames` and `NetworkInfo`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NetworkInterfaceType {
    Unknown,
    Ethernet,
    Wireless80211,
    Ppp,
    Tunnel,
    Loopback,
    Other(i32),
}

/// A network adapter as far as the VPN check cares.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NetAdapter {
    pub name: String,
    pub description: String,
    pub kind: NetworkInterfaceType,
    pub up: bool,
    pub addresses: Option<Vec<IpAddr>>,
    pub carries_internet: bool,
}

impl NetAdapter {
    pub fn new(
        name: impl Into<String>,
        description: impl Into<String>,
        kind: NetworkInterfaceType,
        up: bool,
    ) -> Self {
        Self {
            name: name.into(),
            description: description.into(),
            kind,
            up,
            addresses: None,
            carries_internet: false,
        }
    }

    pub fn with_addresses(mut self, addresses: Vec<IpAddr>) -> Self {
        self.addresses = Some(addresses);
        self
    }

    pub fn with_carries_internet(mut self, carries_internet: bool) -> Self {
        self.carries_internet = carries_internet;
        self
    }
}

/// Which adapter is a VPN and what to call it.
pub struct VpnNames;

impl VpnNames {
    /// Words in an adapter's name or description, and the label to show. First match wins.
    const KNOWN: &[(&'static str, &'static str)] = &[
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

    /// Virtual adapters that aren't VPNs, even when they're tunnels.
    const NOT_VPN: &[&'static str] = &[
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

    /// The name of the VPN among these adapters, or `None` if none is connected.
    pub fn find(adapters: &[NetAdapter]) -> Option<String> {
        let mut tailnet: Option<String> = None;
        for adapter in adapters {
            if !adapter.up {
                continue;
            }
            if adapter.kind == NetworkInterfaceType::Ppp {
                let trimmed = adapter.name.trim();
                return Some(if trimmed.is_empty() {
                    "VPN".to_string()
                } else {
                    trimmed.to_string()
                });
            }
            let text = format!("{} {}", adapter.name, adapter.description).to_lowercase();
            if Self::NOT_VPN.iter().any(|w| text.contains(w)) {
                continue;
            }
            if text.contains("tailscale") {
                if let Some(addresses) = &adapter.addresses
                    && !addresses.iter().copied().any(Self::is_tailnet_address)
                {
                    continue;
                }
                if adapter.carries_internet {
                    return Some("Tailscale · exit node".to_string());
                }
                tailnet = Some("Tailscale".to_string());
                continue;
            }
            for &(word, label) in Self::KNOWN {
                if text.contains(word) {
                    return Some(label.to_string());
                }
            }
            if adapter.kind == NetworkInterfaceType::Tunnel {
                return Some("VPN".to_string());
            }
        }
        tailnet
    }

    /// Tailscale's addresses: `100.64.0.0/10` and `fd7a:115c:a1e0::/48`.
    pub fn is_tailnet_address(address: IpAddr) -> bool {
        let addr = match address {
            IpAddr::V6(v6) => match v6.to_ipv4_mapped() {
                Some(v4) => IpAddr::V4(v4),
                None => IpAddr::V6(v6),
            },
            IpAddr::V4(v4) => IpAddr::V4(v4),
        };
        match addr {
            IpAddr::V4(v4) => {
                let b = v4.octets();
                b[0] == 100 && (b[1] & 0xC0) == 64
            }
            IpAddr::V6(v6) => {
                let b = v6.octets();
                b[0] == 0xFD
                    && b[1] == 0x7A
                    && b[2] == 0x11
                    && b[3] == 0x5C
                    && b[4] == 0xA1
                    && b[5] == 0xE0
            }
        }
    }

    /// Tunnel recognition by Linux/macOS interface names (`wg*`, `ppp*`, `tun*`/`utun*` with IPv4).
    pub fn unix_tunnel(adapters: &[NetAdapter]) -> Option<String> {
        for adapter in adapters {
            if !adapter.up {
                continue;
            }
            let name = adapter.name.to_lowercase();
            let has_ipv4 = adapter
                .addresses
                .as_ref()
                .is_some_and(|addrs| addrs.iter().any(|a| a.is_ipv4()));
            if name.starts_with("wg") {
                return Some("WireGuard".to_string());
            }
            if name.starts_with("ppp") {
                return Some("VPN".to_string());
            }
            if name.starts_with("tun") && has_ipv4 {
                return Some("VPN".to_string());
            }
            if name.starts_with("utun") && has_ipv4 {
                return Some("VPN".to_string());
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn adapter(
        name: &str,
        desc: &str,
        kind: NetworkInterfaceType,
        up: bool,
    ) -> NetAdapter {
        NetAdapter::new(name, desc, kind, up)
    }

    #[test]
    fn recognizes_windows_vpns_and_tailscale_precedence() {
        assert_eq!(
            VpnNames::find(&[adapter("NordLynx", "NordLynx Tunnel", NetworkInterfaceType::Tunnel, true)]).as_deref(),
            Some("NordVPN")
        );
        assert_eq!(
            VpnNames::find(&[adapter("ProtonVPN", "ProtonVPN Tunnel", NetworkInterfaceType::Tunnel, true)]).as_deref(),
            Some("Proton VPN")
        );
        assert_eq!(
            VpnNames::find(&[adapter("wg-home", "WireGuard Tunnel", NetworkInterfaceType::Tunnel, true)]).as_deref(),
            Some("WireGuard")
        );
        assert_eq!(
            VpnNames::find(&[adapter("OpenVPN", "TAP-Windows Adapter V9", NetworkInterfaceType::Ethernet, true)]).as_deref(),
            Some("OpenVPN")
        );
        assert_eq!(
            VpnNames::find(&[adapter("Local Area Connection", "Cisco AnyConnect Secure Mobility", NetworkInterfaceType::Ethernet, true)]).as_deref(),
            Some("Cisco AnyConnect")
        );
        assert_eq!(
            VpnNames::find(&[adapter("Ethernet 2", "PANGP Virtual Ethernet Adapter", NetworkInterfaceType::Ethernet, true)]).as_deref(),
            Some("GlobalProtect")
        );
        assert_eq!(
            VpnNames::find(&[adapter("Mullvad", "Mullvad Tunnel", NetworkInterfaceType::Tunnel, true)]).as_deref(),
            Some("Mullvad")
        );
        assert_eq!(
            VpnNames::find(&[adapter("Work VPN", "WAN Miniport (IKEv2)", NetworkInterfaceType::Ppp, true)]).as_deref(),
            Some("Work VPN")
        );
        assert_eq!(
            VpnNames::find(&[adapter("Tailscale", "Tailscale Tunnel", NetworkInterfaceType::Other(53), true)
                .with_addresses(vec!["100.70.215.36".parse().unwrap()])]).as_deref(),
            Some("Tailscale")
        );
        assert_eq!(
            VpnNames::find(&[adapter("Tailscale", "Tailscale Tunnel", NetworkInterfaceType::Other(53), true)
                .with_addresses(vec!["fd7a:115c:a1e0::1".parse().unwrap()])
                .with_carries_internet(true)]).as_deref(),
            Some("Tailscale · exit node")
        );
        // Full VPN wins over non-exit Tailscale
        assert_eq!(
            VpnNames::find(&[
                adapter("Tailscale", "Tailscale Tunnel", NetworkInterfaceType::Other(53), true)
                    .with_addresses(vec!["100.70.215.36".parse().unwrap()]),
                adapter("Mullvad", "Mullvad Tunnel", NetworkInterfaceType::Tunnel, true),
            ])
            .as_deref(),
            Some("Mullvad")
        );
    }

    #[test]
    fn ignores_non_vpn_disconnected_and_non_tailnet() {
        let ignored = [
            adapter("vEthernet (WSL)", "Hyper-V Virtual Ethernet Adapter", NetworkInterfaceType::Ethernet, true),
            adapter("vEthernet (DockerNAT)", "Hyper-V Virtual Ethernet Adapter", NetworkInterfaceType::Ethernet, true),
            adapter("Teredo Tunneling Pseudo-Interface", "", NetworkInterfaceType::Tunnel, true),
            adapter("Bluetooth Network Connection", "", NetworkInterfaceType::Ethernet, true),
            adapter("OpenVPN", "TAP-Windows Adapter V9", NetworkInterfaceType::Ethernet, false),
            adapter("Tailscale", "Tailscale Tunnel", NetworkInterfaceType::Other(53), true)
                .with_addresses(vec!["fe80::1".parse().unwrap(), "169.254.12.3".parse().unwrap()]),
        ];
        for item in ignored {
            assert_eq!(VpnNames::find(&[item]), None);
        }
    }

    #[test]
    fn unix_tunnel_recognition() {
        assert_eq!(
            VpnNames::unix_tunnel(&[adapter("wg0", "", NetworkInterfaceType::Unknown, true)]).as_deref(),
            Some("WireGuard")
        );
        assert_eq!(
            VpnNames::unix_tunnel(&[adapter("ppp0", "", NetworkInterfaceType::Ppp, true)]).as_deref(),
            Some("VPN")
        );
        assert_eq!(
            VpnNames::unix_tunnel(&[adapter("tun0", "", NetworkInterfaceType::Unknown, true)
                .with_addresses(vec!["10.8.0.2".parse().unwrap()])]).as_deref(),
            Some("VPN")
        );
        assert_eq!(
            VpnNames::unix_tunnel(&[adapter("utun0", "", NetworkInterfaceType::Unknown, true)
                .with_addresses(vec!["fe80::1".parse().unwrap()])]),
            None
        );
        assert_eq!(
            VpnNames::unix_tunnel(&[adapter("utun2", "", NetworkInterfaceType::Unknown, true)
                .with_addresses(vec!["10.9.0.1".parse().unwrap()])]).as_deref(),
            Some("VPN")
        );
    }
}

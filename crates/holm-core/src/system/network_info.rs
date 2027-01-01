use std::collections::HashSet;
use std::net::{IpAddr, Ipv6Addr};

use super::speed_test::{NetworkLink, SpeedTest};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NetworkDetails {
    pub adapter: Option<String>,
    pub mac: Option<String>,
    pub addresses: Vec<IpAddr>,
    pub gateways: Vec<IpAddr>,
    pub dns: Vec<IpAddr>,
    pub dhcp: Option<bool>,
    pub dns_suffix: Option<String>,
}

/// Network adapter formatting, IP filtering, and Wi-Fi/Ethernet detail rows.
pub struct NetworkInfo;

impl NetworkInfo {
    /// `"A4-5E-60-12-AB-CD"`, or `None` when empty or all zero bytes.
    pub fn format_mac(bytes: &[u8]) -> Option<String> {
        if bytes.is_empty() || bytes.iter().all(|&b| b == 0) {
            return None;
        }
        Some(
            bytes
                .iter()
                .map(|b| format!("{b:02X}"))
                .collect::<Vec<_>>()
                .join("-"),
        )
    }

    /// Formats an address without any `%scope` suffix (`"fe80::1%12"` -> `"fe80::1"`).
    pub fn show(address: IpAddr) -> String {
        Self::show_str(&address.to_string())
    }

    /// Strips `%scope` suffix from a textual IP address string (`"fe80::1%12"` -> `"fe80::1"`).
    pub fn show_str(address: &str) -> String {
        match address.find('%') {
            Some(idx) => address[..idx].to_string(),
            None => address.to_string(),
        }
    }

    pub fn is_unspecified(addr: IpAddr) -> bool {
        addr.is_unspecified()
    }

    pub fn is_ipv6_link_local(addr: IpAddr) -> bool {
        match addr {
            IpAddr::V6(v6) => (v6.segments()[0] & 0xFFC0) == 0xFE80,
            IpAddr::V4(_) => false,
        }
    }

    pub fn is_ipv6_site_local(addr: IpAddr) -> bool {
        match addr {
            IpAddr::V6(v6) => (v6.segments()[0] & 0xFFC0) == 0xFEC0,
            IpAddr::V4(_) => false,
        }
    }

    pub fn filter_unicast_addresses(addrs: impl IntoIterator<Item = IpAddr>) -> Vec<IpAddr> {
        let mut out: Vec<IpAddr> = addrs
            .into_iter()
            .filter(|a| !a.is_loopback() && !Self::is_ipv6_link_local(*a))
            .collect();
        out.sort_by_key(|a| if a.is_ipv6() { 1u8 } else { 0u8 });
        out
    }

    pub fn filter_gateways(addrs: impl IntoIterator<Item = IpAddr>) -> Vec<IpAddr> {
        addrs
            .into_iter()
            .filter(|a| !Self::is_unspecified(*a))
            .collect()
    }

    pub fn filter_dns(addrs: impl IntoIterator<Item = IpAddr>) -> Vec<IpAddr> {
        addrs
            .into_iter()
            .filter(|a| !Self::is_ipv6_site_local(*a))
            .collect()
    }

    pub fn rows(link: Option<&NetworkLink>, details: Option<&NetworkDetails>) -> Vec<(String, String)> {
        Self::rows_for_os(link, details, cfg!(windows))
    }

    pub fn rows_for_os(
        link: Option<&NetworkLink>,
        details: Option<&NetworkDetails>,
        is_windows: bool,
    ) -> Vec<(String, String)> {
        let mut rows = Vec::new();
        let mut add = |label: &str, value: Option<String>| {
            if let Some(v) = value
                && !v.trim().is_empty()
            {
                rows.push((label.to_string(), v));
            }
        };

        if link.is_none() && details.is_none() {
            return rows;
        }
        add(
            "Connection",
            link.map(|l| if l.is_wifi { "Wi-Fi" } else { "Ethernet" }.to_string()),
        );
        if let Some(l) = link
            && l.is_wifi
        {
            let net = match l.ssid.as_deref() {
                Some(s) if !s.trim().is_empty() => Some(s.trim().to_string()),
                _ if is_windows => Some("Name hidden by Windows (location is off)".to_string()),
                _ => None,
            };
            add("Network", net);
            add("Signal", l.signal_bars.map(|b| format!("{b} of 5 bars")));
        }
        if let Some(l) = link
            && l.link_bits_per_second > 0
        {
            add("Link speed", Some(SpeedTest::format_link_speed(l.link_bits_per_second)));
        }
        if let Some(d) = details {
            add(
                "IPv4 address",
                d.addresses
                    .iter()
                    .find(|a| a.is_ipv4())
                    .map(|a| Self::show(*a)),
            );
            add(
                "IPv6 address",
                d.addresses
                    .iter()
                    .find(|a| a.is_ipv6())
                    .map(|a| Self::show(*a)),
            );
            add("Gateway", Some(join_distinct(&d.gateways)));
            add("DNS servers", Some(join_distinct(&d.dns)));
            add(
                "DHCP",
                match d.dhcp {
                    Some(true) => Some("On".to_string()),
                    Some(false) => Some("Off (fixed address)".to_string()),
                    None => None,
                },
            );
            add("DNS suffix", d.dns_suffix.clone());
            add("MAC address", d.mac.clone());
            add("Adapter", d.adapter.clone());
        }
        rows
    }
}

fn join_distinct(addrs: &[IpAddr]) -> String {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for addr in addrs {
        let s = NetworkInfo::show(*addr);
        if seen.insert(s.clone()) {
            out.push(s);
        }
    }
    out.join(", ")
}

#[allow(dead_code)]
fn _check_v6_type(_: Ipv6Addr) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn format_mac_and_show_scope() {
        assert_eq!(
            NetworkInfo::format_mac(&[0xA4, 0x5E, 0x60, 0x12, 0xAB, 0xCD]).as_deref(),
            Some("A4-5E-60-12-AB-CD")
        );
        assert_eq!(NetworkInfo::format_mac(&[]), None);
        assert_eq!(NetworkInfo::format_mac(&[0, 0, 0, 0, 0, 0]), None);
        assert_eq!(NetworkInfo::show_str("fe80::1%12"), "fe80::1");
        assert_eq!(NetworkInfo::show("192.168.1.10".parse().unwrap()), "192.168.1.10");
    }

    #[test]
    fn filters_link_local_loopback_unspecified_and_site_local_dns() {
        let addrs = NetworkInfo::filter_unicast_addresses([
            "fe80::1".parse().unwrap(),
            "127.0.0.1".parse().unwrap(),
            "2001:db8::1".parse().unwrap(),
            "192.168.1.50".parse().unwrap(),
        ]);
        assert_eq!(
            addrs,
            vec![
                "192.168.1.50".parse::<IpAddr>().unwrap(),
                "2001:db8::1".parse::<IpAddr>().unwrap(),
            ]
        );

        let dns = NetworkInfo::filter_dns([
            "fec0:0:0:ffff::1".parse().unwrap(),
            "fec0:0:0:ffff::2".parse().unwrap(),
            "1.1.1.1".parse().unwrap(),
        ]);
        assert_eq!(dns, vec!["1.1.1.1".parse::<IpAddr>().unwrap()]);

        let gw = NetworkInfo::filter_gateways([
            "0.0.0.0".parse().unwrap(),
            "::".parse().unwrap(),
            "192.168.1.1".parse().unwrap(),
        ]);
        assert_eq!(gw, vec!["192.168.1.1".parse::<IpAddr>().unwrap()]);
    }

    #[test]
    fn rows_builds_ordered_non_empty_entries() {
        assert!(NetworkInfo::rows(None, None).is_empty());
        let link = NetworkLink {
            is_wifi: true,
            ssid: Some("HomeNet".to_string()),
            signal_bars: Some(5),
            link_bits_per_second: 1_000_000_000,
            adapter_id: None,
        };
        let details = NetworkDetails {
            adapter: Some("Intel Wi-Fi 6E".to_string()),
            mac: Some("A4-5E-60-12-AB-CD".to_string()),
            addresses: vec!["192.168.1.25".parse().unwrap()],
            gateways: vec!["192.168.1.1".parse().unwrap(), "192.168.1.1".parse().unwrap()],
            dns: vec!["1.1.1.1".parse().unwrap(), "9.9.9.9".parse().unwrap()],
            dhcp: Some(true),
            dns_suffix: None,
        };
        let rows = NetworkInfo::rows_for_os(Some(&link), Some(&details), false);
        assert_eq!(
            rows,
            vec![
                ("Connection".into(), "Wi-Fi".into()),
                ("Network".into(), "HomeNet".into()),
                ("Signal".into(), "5 of 5 bars".into()),
                ("Link speed".into(), "1 Gbps".into()),
                ("IPv4 address".into(), "192.168.1.25".into()),
                ("Gateway".into(), "192.168.1.1".into()),
                ("DNS servers".into(), "1.1.1.1, 9.9.9.9".into()),
                ("DHCP".into(), "On".into()),
                ("MAC address".into(), "A4-5E-60-12-AB-CD".into()),
                ("Adapter".into(), "Intel Wi-Fi 6E".into()),
            ]
        );
    }
}

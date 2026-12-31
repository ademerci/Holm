//! Address rules of `dialler.md` (*Limits*, step 6), the server check of `formats-identity.md` 6.4
//! and the reading of the `Relay` setting of `formats-channel.md` 5.1 step 1.
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

/// `dialler.md` *Limits*: a public address.
pub fn is_public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(a) => v4_public(a),
        IpAddr::V6(a) => match a.to_ipv4_mapped() {
            Some(v4) => v4_public(v4),
            None => {
                let s = a.segments();
                s[0] & 0xE000 == 0x2000
                    && !(s[0] == 0x2001 && s[1] == 0x0db8)
                    && !(s[0] == 0x2001 && s[1] == 0)
                    && s[0] != 0x2002
            }
        },
    }
}

const V4_NOT_PUBLIC: [(u32, u32); 13] = [
    (0x0000_0000, 8),
    (0x0A00_0000, 8),
    (0x6440_0000, 10),
    (0x7F00_0000, 8),
    (0xA9FE_0000, 16),
    (0xAC10_0000, 12),
    (0xC000_0000, 24),
    (0xC000_0200, 24),
    (0xC0A8_0000, 16),
    (0xC612_0000, 15),
    (0xC633_6400, 24),
    (0xCB00_7100, 24),
    (0xE000_0000, 3),
];

fn v4_public(a: Ipv4Addr) -> bool {
    let n = u32::from(a);
    !V4_NOT_PUBLIC
        .iter()
        .any(|&(net, len)| n >> (32 - len) == net >> (32 - len))
}

/// `dialler.md` step 6: this computer or its network. `interfaces` are (address, mask) pairs.
pub fn is_local(ip: IpAddr, interfaces: &[(IpAddr, IpAddr)]) -> bool {
    let ip = match ip {
        IpAddr::V6(a) => a.to_ipv4_mapped().map_or(ip, IpAddr::V4),
        v4 => v4,
    };
    let fixed = match ip {
        IpAddr::V4(a) => a == Ipv4Addr::LOCALHOST || a.octets()[..2] == [169, 254],
        IpAddr::V6(a) => a == Ipv6Addr::LOCALHOST || a.segments()[0] & 0xFFC0 == 0xFE80,
    };
    fixed
        || interfaces
            .iter()
            .any(|&(addr, mask)| match (ip, addr, mask) {
                (IpAddr::V4(i), IpAddr::V4(a), IpAddr::V4(m)) => {
                    let m = u32::from(m);
                    m != 0 && u32::from(i) & m == u32::from(a) & m
                }
                (IpAddr::V6(i), IpAddr::V6(a), IpAddr::V6(m)) => {
                    let m = u128::from(m);
                    m != 0 && u128::from(i) & m == u128::from(a) & m
                }
                _ => false,
            })
}

const PRIVATE_SUFFIXES: [&str; 7] = [
    ".local",
    ".localhost",
    ".lan",
    ".internal",
    ".home",
    ".test",
    ".invalid",
];

/// `dialler.md` step 4: a DNS name with a dot that is not a private-looking name. `host` is lower case.
pub fn is_public_name(host: &str) -> bool {
    host.contains('.') && host != "localhost" && !PRIVATE_SUFFIXES.iter().any(|s| host.ends_with(s))
}

/// Lower case, one trailing dot removed, brackets of an IPv6 literal removed.
pub fn norm_host(host: &str) -> String {
    let inner = host.strip_prefix('[').and_then(|h| h.strip_suffix(']'));
    let h = inner
        .filter(|i| i.parse::<Ipv6Addr>().is_ok())
        .unwrap_or(host);
    h.strip_suffix('.').unwrap_or(h).to_ascii_lowercase()
}

/// `formats-identity.md` 6.4. The text is the one after 6.3 step 7 (trimmed, trailing `/` removed by the caller).
// shortcut: lives in holm-net until holm-base has it (6.4 names holm-base); see docs/findings-pkg-0-6.md.
pub fn check_server(text: &str, dev_relay: Option<&str>) -> bool {
    server_host_port(text, dev_relay).is_some()
}

/// Host (as `norm_host`) and port of a server text that passes 6.4.
pub fn server_host_port(text: &str, dev_relay: Option<&str>) -> Option<(String, u16)> {
    let b = text.as_bytes();
    if b.len() < 8
        || b.len() > 2048
        || !b
            .iter()
            .all(|&c| (0x21..=0x7E).contains(&c) && !b"@?#%\\".contains(&c))
    {
        return None;
    }
    if let Some(dev) = dev_relay
        && let (Some(t), Some(d)) = (loose_host_port(text), loose_host_port(dev))
        && t == d
        && rule8(&t.0)
    {
        return Some(t);
    }
    if !b[..8].eq_ignore_ascii_case(b"https://") {
        return None;
    }
    let rest = &text[8..];
    let (authority, tail) = rest.split_at(rest.find('/').unwrap_or(rest.len()));
    if !(tail.is_empty() || tail == "/") {
        return None;
    }
    let (host, after) = if authority.starts_with('[') {
        let end = authority.find(']')?;
        (&authority[..=end], &authority[end + 1..])
    } else {
        authority.split_at(authority.find(':').unwrap_or(authority.len()))
    };
    if !(after.is_empty() || after == ":443") {
        return None;
    }
    let ok = if let Some(inner) = host.strip_prefix('[') {
        inner
            .trim_end_matches(']')
            .parse::<Ipv6Addr>()
            .is_ok_and(|a| is_public(IpAddr::V6(a)))
    } else {
        name_or_v4_ok(host)
    };
    let h = norm_host(host);
    (ok && rule8(&h)).then_some((h, 443))
}

fn name_or_v4_ok(host: &str) -> bool {
    let h = host.strip_suffix('.').unwrap_or(host);
    if h.is_empty() || h.len() > 253 {
        return false;
    }
    let labels_ok = h.split('.').all(|l| {
        !l.is_empty()
            && l.len() <= 63
            && l.bytes()
                .all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-')
            && l.as_bytes()[0].is_ascii_alphanumeric()
    });
    if !labels_ok {
        return false;
    }
    let last = h.rsplit('.').next().unwrap_or("");
    let numeric = last.bytes().all(|c| c.is_ascii_digit())
        || last.get(..2).is_some_and(|p| p.eq_ignore_ascii_case("0x"))
            && last[2..].bytes().all(|c| c.is_ascii_hexdigit());
    if numeric {
        // std refuses leading zeros, short and hex forms; the host as written (a trailing dot refuses it)
        return host.parse::<Ipv4Addr>().is_ok_and(v4_public);
    }
    is_public_name(&h.to_ascii_lowercase())
}

fn rule8(h: &str) -> bool {
    let sub = |d: &str| h == d || h.ends_with(&format!(".{d}"));
    !h.contains("holynotch") && !sub("elifox.ch") && !sub("62-83-85-236.sslip.io")
}

/// The `dev_relay` reading of 6.4 rule 2 and of a dev address: `http://` or `https://`, host, any decimal port.
pub fn loose_host_port(text: &str) -> Option<(String, u16)> {
    let lower = text.get(..8).unwrap_or(text).to_ascii_lowercase();
    let (rest, default) = if lower.starts_with("https://") {
        (&text[8..], 443)
    } else if lower.starts_with("http://") {
        (&text[7..], 80)
    } else {
        return None;
    };
    let (authority, tail) = rest.split_at(rest.find('/').unwrap_or(rest.len()));
    if !(tail.is_empty() || tail == "/") {
        return None;
    }
    let (host, after) = if authority.starts_with('[') {
        let end = authority.find(']')?;
        (&authority[..=end], &authority[end + 1..])
    } else {
        authority.split_at(authority.find(':').unwrap_or(authority.len()))
    };
    let port = match after.strip_prefix(':') {
        None if after.is_empty() => default,
        Some(p) if !p.is_empty() && p.bytes().all(|c| c.is_ascii_digit()) => p.parse().ok()?,
        _ => return None,
    };
    (!host.is_empty()).then(|| (norm_host(host), port))
}

/// `formats-channel.md` 5.1 step 1: host and port of the `Relay` setting, `None` when it reads as none.
pub fn read_relay_setting(value: Option<&str>) -> Option<(String, u16)> {
    let v = value?;
    if v.chars().all(char::is_whitespace) {
        return None;
    }
    let (host, port) = v.rsplit_once(':')?;
    let p = port.trim_matches(|c| ('\u{9}'..='\u{d}').contains(&c) || c == ' ');
    let digits = p.strip_prefix('+').unwrap_or(p);
    if host.is_empty() || digits.is_empty() || !digits.bytes().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let sig = digits.trim_start_matches('0');
    let port: u16 = if sig.len() > 5 {
        return None;
    } else {
        sig.parse().ok()?
    };
    if port == 0 {
        return None;
    }
    let unbracketed = host
        .strip_prefix('[')
        .and_then(|h| h.strip_suffix(']'))
        .filter(|inner| {
            let addr = match inner.split_once('%') {
                Some((a, zone)) if !zone.is_empty() => a,
                Some(_) => return false,
                None => inner,
            };
            addr.parse::<Ipv6Addr>().is_ok()
        });
    Some((unbracketed.unwrap_or(host).to_string(), port))
}

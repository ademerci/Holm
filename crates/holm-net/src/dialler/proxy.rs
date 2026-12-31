//! Proxy answers (`dialler.md` step 2) and the Linux environment rules, as pure functions the Linux backend calls.

/// One HTTP proxy, reached without TLS and used with `CONNECT`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Proxy {
    pub host: String,
    pub port: u16,
    pub user: Option<String>,
    pub password: Option<String>,
}

/// The system's answer for one address. An empty `Proxies` list is `ProxyRefused`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProxyAnswer {
    Direct,
    Proxies(Vec<Proxy>),
}

/// Linux step 2: the first readable, non-empty variable of `https_proxy`, `HTTPS_PROXY`, `all_proxy`, `ALL_PROXY` decides.
/// `None`: no variable decides (the backend then reads the GNOME or KDE manual settings).
pub fn env_proxy(
    get: impl Fn(&str) -> Option<String>,
    host: &str,
    port: u16,
) -> Option<ProxyAnswer> {
    let proxy = ["https_proxy", "HTTPS_PROXY", "all_proxy", "ALL_PROXY"]
        .iter()
        .filter_map(|n| get(n).filter(|v| !v.is_empty()))
        .find_map(|v| parse_proxy_value(&v))?;
    let excluded = ["no_proxy", "NO_PROXY"]
        .iter()
        .find_map(|n| get(n).filter(|v| !v.is_empty()))
        .is_some_and(|list| no_proxy_matches(&list, host, port));
    Some(match proxy {
        _ if excluded => ProxyAnswer::Direct,
        (true, p) => ProxyAnswer::Proxies(vec![p]),
        // a scheme other than http is read and then left out
        (false, _) => ProxyAnswer::Proxies(Vec::new()),
    })
}

/// `[scheme://][user[:password]@]host[:port]`; `(is http, proxy)`, `None` when it cannot be read.
pub fn parse_proxy_value(v: &str) -> Option<(bool, Proxy)> {
    let (http, rest) = match v.split_once("://") {
        Some((s, r)) => (s.eq_ignore_ascii_case("http"), r),
        None => (true, v),
    };
    let rest = &rest[..rest.find('/').unwrap_or(rest.len())];
    let (userinfo, hostport) = match rest.rsplit_once('@') {
        Some((u, h)) => (Some(u), h),
        None => (None, rest),
    };
    let (host, port) = if let Some(h) = hostport.strip_prefix('[') {
        let (h, after) = h.split_once(']')?;
        (h, after)
    } else {
        let i = hostport.find(':').unwrap_or(hostport.len());
        (&hostport[..i], &hostport[i..])
    };
    let port = match port.strip_prefix(':') {
        None if port.is_empty() => 80,
        Some(p) => p.parse::<u16>().ok().filter(|&p| p != 0)?,
        None => return None,
    };
    if host.is_empty() {
        return None;
    }
    let (user, password) = match userinfo {
        Some(u) => match u.split_once(':') {
            Some((a, b)) => (Some(pct(a)), Some(pct(b))),
            None => (Some(pct(u)), None),
        },
        None => (None, None),
    };
    Some((
        http,
        Proxy {
            host: host.to_string(),
            port,
            user,
            password,
        },
    ))
}

fn pct(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let hex = |c: u8| (c as char).to_digit(16);
        if b[i] == b'%'
            && let (Some(h), Some(l)) = (
                b.get(i + 1).and_then(|&c| hex(c)),
                b.get(i + 2).and_then(|&c| hex(c)),
            )
        {
            out.push((h * 16 + l) as u8);
            i += 3;
            continue;
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// `no_proxy` (and a GNOME or KDE exception list): `*` all; a name and its subdomains (leading `.` or `*.` ignored);
/// `name:port` only that port. Address ranges are not understood.
pub fn no_proxy_matches(list: &str, host: &str, port: u16) -> bool {
    let host = host.trim_end_matches('.').to_ascii_lowercase();
    list.split(',')
        .map(str::trim)
        .filter(|e| !e.is_empty())
        .any(|e| {
            if e == "*" {
                return true;
            }
            let (name, p) = match e.rsplit_once(':') {
                Some((n, p))
                    if !p.is_empty()
                        && p.bytes().all(|c| c.is_ascii_digit())
                        && !n.contains(':') =>
                {
                    (n, p.parse::<u16>().ok())
                }
                _ => (e, None),
            };
            let name = name
                .strip_prefix("*.")
                .or_else(|| name.strip_prefix('.'))
                .unwrap_or(name);
            let name = name.trim_end_matches('.').to_ascii_lowercase();
            p.is_none_or(|p| p == port) && (host == name || host.ends_with(&format!(".{name}")))
        })
}

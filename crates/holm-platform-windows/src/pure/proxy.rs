//! The proxy answer's fixed part (C.28): the `https` entry of the proxy text and the bypass list.

/// Of `http=…;https=…` the `https` entry; of a bare `host:port` list every entry.
pub fn fixed_entries(text: &str) -> Vec<String> {
    let parts: Vec<&str> = text
        .split([';', ' '])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    if parts.iter().any(|p| p.contains('=')) {
        parts
            .iter()
            .filter_map(|p| p.strip_prefix("https="))
            .map(str::to_string)
            .collect()
    } else {
        parts.iter().map(|p| p.to_string()).collect()
    }
}

fn wild(pat: &str, s: &str) -> bool {
    match pat.split_once('*') {
        None => pat == s,
        Some((head, rest)) => {
            s.starts_with(head)
                && (head.len()..=s.len()).any(|i| s.is_char_boundary(i) && wild(rest, &s[i..]))
        }
    }
}

/// Whether the host is in the bypass list: entries split at `;` or blanks, `*` as wildcard, `<local>` = names without a dot.
pub fn bypassed(host: &str, list: &str) -> bool {
    let h = host.to_ascii_lowercase();
    list.split([';', ' '])
        .map(str::trim)
        .filter(|e| !e.is_empty())
        .any(|e| {
            if e.eq_ignore_ascii_case("<local>") {
                !h.contains('.')
            } else {
                wild(&e.to_ascii_lowercase(), &h)
            }
        })
}

/// The answer of `lookup` (C.28). shortcut: own type, as `holm-net`'s `ProxyAnswer` is out of this crate's reach
/// (docs/findings-pkg-1-2-g4.md 3); `holm` maps it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProxyAnswer {
    Direct,
    /// `host:port` entries in order.
    Via(Vec<String>),
}

/// The host of `scheme://[user@]host[:port]/…`, lower case; brackets of an IPv6 address kept off.
pub fn host_of(url: &str) -> String {
    let rest = url.split_once("://").map_or(url, |(_, r)| r);
    let auth = rest.split(['/', '?', '#']).next().unwrap_or("");
    let auth = auth.rsplit_once('@').map_or(auth, |(_, h)| h);
    let host = match auth.strip_prefix('[') {
        Some(v6) => v6.split(']').next().unwrap_or(""),
        None => auth.split(':').next().unwrap_or(""),
    };
    host.to_ascii_lowercase()
}

/// The fixed proxy text with its bypass list, used when no automatic answer came.
pub fn fixed(proxy: Option<&str>, bypass: Option<&str>, url: &str) -> ProxyAnswer {
    let entries = proxy.map(fixed_entries).unwrap_or_default();
    if entries.is_empty() || bypass.is_some_and(|b| bypassed(&host_of(url), b)) {
        ProxyAnswer::Direct
    } else {
        ProxyAnswer::Via(entries)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bypass_table() {
        let list = "*.corp.example; 10.*  <local>;Intranet";
        for (host, want) in [
            ("a.corp.example", true),
            ("corp.example", false),
            ("10.1.2.3", true),
            ("printer", true),
            ("intranet", true),
            ("example.com", false),
        ] {
            assert_eq!(bypassed(host, list), want, "{host}");
        }
    }

    #[test]
    fn entries() {
        assert_eq!(fixed_entries("http=a:80;https=b:443"), ["b:443"]);
        assert_eq!(fixed_entries("a:80 b:81"), ["a:80", "b:81"]);
        assert!(fixed_entries("http=a:80").is_empty());
    }

    #[test]
    fn fixed_answers() {
        let u = "https://user@Host.corp.example:8443/x?y";
        assert_eq!(host_of(u), "host.corp.example");
        assert_eq!(host_of("https://[::1]:80/"), "::1");
        assert_eq!(fixed(None, None, u), ProxyAnswer::Direct);
        assert_eq!(
            fixed(Some("p:8080"), Some("*.corp.example"), u),
            ProxyAnswer::Direct
        );
        assert_eq!(
            fixed(Some("http=a:1;https=b:2"), Some("<local>"), u),
            ProxyAnswer::Via(vec!["b:2".into()])
        );
    }
}

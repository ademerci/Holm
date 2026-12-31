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
}

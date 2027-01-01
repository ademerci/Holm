//! Addresses of `formats-neighbours.md`: the escape of 2.1, the normalisation of 2.3 and the lenient
//! percent-decoding of 5.4. Shared by `holm-wire` (Focumon picture, GIF links) and `holm-data` (`otpauth`).

/// RFC 3986 escape of UTF-8 (2.1): unreserved stay, everything else `%XX` with capital hex.
pub fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if is_unreserved(b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn is_unreserved(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~')
}

fn hex(b: u8) -> Option<u8> {
    (b as char).to_digit(16).map(|d| d as u8)
}

/// Percent-decoding of 5.4: an escape that is not two hex digits, or whose bytes are not valid UTF-8, stays as
/// written. `+` stays a plus.
pub fn decode_lenient(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = String::new();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%'
            && let Some((bytes, n)) = escape_run(b, i)
        {
            {
                // Decode the run piece by piece: each valid UTF-8 sequence becomes its character.
                let mut k = 0;
                while k < bytes.len() {
                    let len = utf8_len(bytes[k]);
                    match len
                        .and_then(|l| bytes.get(k..k + l))
                        .and_then(|s| std::str::from_utf8(s).ok())
                    {
                        Some(ch) => {
                            out.push_str(ch);
                            k += ch.len();
                        }
                        None => {
                            out.push_str(&s[i + 3 * k..i + 3 * k + 3]);
                            k += 1;
                        }
                    }
                }
                i += n;
                continue;
            }
        }
        let ch = s[i..].chars().next().expect("char");
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

/// The bytes of consecutive well-formed escapes starting at `i`, and their length in the text.
fn escape_run(b: &[u8], mut i: usize) -> Option<(Vec<u8>, usize)> {
    let start = i;
    let mut v = Vec::new();
    while i + 2 < b.len() && b[i] == b'%' {
        match (hex(b[i + 1]), hex(b[i + 2])) {
            (Some(h), Some(l)) => v.push(h * 16 + l),
            _ => break,
        }
        i += 3;
    }
    (!v.is_empty()).then_some((v, i - start))
}

fn utf8_len(lead: u8) -> Option<usize> {
    match lead {
        0x00..=0x7F => Some(1),
        0xC2..=0xDF => Some(2),
        0xE0..=0xEF => Some(3),
        0xF0..=0xF4 => Some(4),
        _ => None,
    }
}

/// An absolute address split and normalised by 2.3.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Url {
    /// Small letters.
    pub scheme: String,
    /// The user part before `@`, as written; `Some("")` for an empty one.
    pub user: Option<String>,
    /// Small letters.
    pub host: String,
    /// `None`: the default port (also an empty one or `:443` for `https`).
    pub port: Option<u16>,
    pub path: String,
    pub query: Option<String>,
    pub fragment: Option<String>,
}

impl Url {
    /// Parses `<scheme>://[user@]host[:port]` then `/`, `?`, `#` or the end (2.3). White space (09, 0A, 0D, 20) at
    /// both ends is ignored. The host may hold only ASCII letters, digits, `-`, `.`, `_` and must not end in `..`.
    pub fn parse(text: &str) -> Option<Url> {
        let t = text.trim_matches(|c| matches!(c, '\t' | '\n' | '\r' | ' '));
        let colon = t.find("://")?;
        let scheme = &t[..colon];
        if scheme.is_empty()
            || !scheme.starts_with(|c: char| c.is_ascii_alphabetic())
            || !scheme
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
        {
            return None;
        }
        let rest = &t[colon + 3..];
        let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
        let (auth, tail) = rest.split_at(end);
        let (user, hostport) = match auth.rfind('@') {
            Some(a) => (Some(auth[..a].to_owned()), &auth[a + 1..]),
            None => (None, auth),
        };
        let (host, port) = match hostport.find(':') {
            Some(c) => (&hostport[..c], Some(&hostport[c + 1..])),
            None => (hostport, None),
        };
        if host.is_empty()
            || host.ends_with("..")
            || !host
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_'))
        {
            return None;
        }
        let scheme = scheme.to_ascii_lowercase();
        let port = match port {
            None | Some("") => None,
            Some(p) => {
                if !p.bytes().all(|b| b.is_ascii_digit()) {
                    return None;
                }
                let digits = p.trim_start_matches('0');
                let v: u32 = if digits.len() > 5 {
                    u32::MAX
                } else {
                    digits.parse().unwrap_or(0)
                };
                if v > 65535 {
                    return None;
                }
                Some(v as u16)
            }
        };
        let port = port.filter(|&p| !(scheme == "https" && p == 443));
        let (before_frag, fragment) = match tail.find('#') {
            Some(h) => (&tail[..h], Some(&tail[h + 1..])),
            None => (tail, None),
        };
        let (path, query) = match before_frag.find('?') {
            Some(q) => (&before_frag[..q], Some(&before_frag[q + 1..])),
            None => (before_frag, None),
        };
        Some(Url {
            scheme,
            user,
            host: host.to_ascii_lowercase(),
            port,
            path: norm_path(path),
            query: query.map(|q| norm_part(&q.replace('\\', "%5C"))),
            fragment: fragment.map(|f| norm_part(&f.replace('\\', "%5C"))),
        })
    }
}

impl std::fmt::Display for Url {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}://", self.scheme)?;
        if let Some(u) = &self.user {
            write!(f, "{u}@")?;
        }
        f.write_str(&self.host)?;
        if let Some(p) = self.port {
            write!(f, ":{p}")?;
        }
        f.write_str(&self.path)?;
        if let Some(q) = &self.query {
            write!(f, "?{q}")?;
        }
        if let Some(x) = &self.fragment {
            write!(f, "#{x}")?;
        }
        Ok(())
    }
}

/// Step 2 then steps 3 to 5 for a path.
fn norm_path(path: &str) -> String {
    let path = path.replace('\\', "/");
    if path.is_empty() {
        return "/".into();
    }
    let is_dot = |s: &str| s == "." || s.eq_ignore_ascii_case("%2e");
    let is_dotdot = |s: &str| {
        let l = s.to_ascii_lowercase();
        matches!(l.as_str(), ".." | ".%2e" | "%2e." | "%2e%2e")
    };
    let segs: Vec<&str> = path.split('/').skip(1).collect();
    let mut out: Vec<&str> = Vec::new();
    let n = segs.len();
    for (i, s) in segs.iter().enumerate() {
        let last = i + 1 == n;
        if is_dot(s) {
            if last {
                out.push("");
            }
        } else if is_dotdot(s) {
            out.pop();
            if last {
                out.push("");
            }
        } else {
            out.push(s);
        }
    }
    norm_part(&format!("/{}", out.join("/")))
}

/// Steps 3 to 5 for a path, query or fragment.
fn norm_part(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = String::new();
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        if c == b'%' {
            match escape_run(b, i) {
                None => {
                    out.push_str("%25");
                    i += 1;
                }
                Some((bytes, n)) => {
                    let mut k = 0;
                    while k < bytes.len() {
                        let written = &s[i + 3 * k..i + 3 * k + 3];
                        let x = bytes[k];
                        if x < 0x80 {
                            if is_unreserved(x) {
                                out.push(x as char);
                            } else {
                                out.push_str(written);
                            }
                            k += 1;
                            continue;
                        }
                        let ok = utf8_len(x)
                            .and_then(|l| bytes.get(k..k + l))
                            .and_then(|s| std::str::from_utf8(s).ok())
                            .filter(|ch| *ch != "\u{FFFD}");
                        match ok {
                            Some(ch) => {
                                for y in ch.bytes() {
                                    out.push_str(&format!("%{y:02X}"));
                                }
                                k += ch.len();
                            }
                            None => {
                                out.push_str(written);
                                k += 1;
                            }
                        }
                    }
                    i += n;
                }
            }
            continue;
        }
        let ch = s[i..].chars().next().expect("char");
        let bad = ch.is_control()
            || !ch.is_ascii()
            || matches!(ch, ' ' | '"' | '<' | '>' | '^' | '`' | '{' | '|' | '}');
        if bad {
            let mut buf = [0; 4];
            for y in ch.encode_utf8(&mut buf).bytes() {
                out.push_str(&format!("%{y:02X}"));
            }
        } else {
            out.push(ch);
        }
        i += ch.len_utf8();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn n(s: &str) -> String {
        Url::parse(s).unwrap().to_string()
    }

    #[test]
    fn escape_2_1() {
        assert_eq!(escape("São Paulo"), "S%C3%A3o%20Paulo");
        assert_eq!(escape("a/b~"), "a%2Fb~");
    }

    #[test]
    fn ur_vectors() {
        let g = "https://media.giphy.com";
        assert_eq!(
            n("https://MEDIA.GIPHY.COM./A.gif?q=ü#f%41"),
            "https://media.giphy.com./A.gif?q=%C3%BC#fA"
        );
        assert_eq!(n(&format!("{g}/a/./b/../c.gif")), format!("{g}/a/c.gif"));
        assert_eq!(n(&format!("{g}/a\\b.gif")), format!("{g}/a/b.gif"));
        assert_eq!(
            n(&format!("{g}/%c3%bc%41%2f%2F%20|{{}}.gif")),
            format!("{g}/%C3%BCA%2f%2F%20%7C%7B%7D.gif")
        );
        assert_eq!(n(&format!("{g}/%zz%4.gif")), format!("{g}/%25zz%254.gif"));
        assert_eq!(n(&format!("{g}/%2e%2e/x.gif")), format!("{g}/x.gif"));
        assert_eq!(n("HTTPS://media.giphy.com:443"), format!("{g}/"));
        assert_eq!(n(&format!("{g}/a?b/../c\\d")), format!("{g}/a?b/../c%5Cd"));
        assert_eq!(
            n(&format!("{g}/%e2%80%ae%ef%bf%bd.gif")),
            format!("{g}/%E2%80%AE%ef%bf%bd.gif")
        );
        assert_eq!(
            n(&format!("{g}/%ff%c3%28.gif")),
            format!("{g}/%ff%c3%28.gif")
        );
        assert_eq!(Url::parse("otpauth://totp/a\\b").unwrap().path, "/a/b");
        assert_eq!(Url::parse("otpauth://totp/x/%2e%2e/y").unwrap().path, "/y");
        assert_eq!(
            Url::parse("otpauth://totp/A%c3%bc%ff%41 b").unwrap().path,
            "/A%C3%BC%ffA%20b"
        );
        assert_eq!(Url::parse("https://h/a//b/.").unwrap().path, "/a//b/");
    }

    #[test]
    fn refused_forms() {
        for s in [
            "https:\\\\host",
            "https:/host",
            "https:host",
            "https:///host",
            "//host",
            "https://ho\tst/",
            "https://host../",
            "https://h:65536/",
        ] {
            assert!(Url::parse(s).is_none(), "{s}");
        }
        assert_eq!(Url::parse(" https://h:00443/x ").unwrap().port, None);
    }

    #[test]
    fn lenient_decode() {
        assert_eq!(decode_lenient("a+b%2Bc"), "a+b+c");
        assert_eq!(decode_lenient("%zz%ff%41%c3%bc"), "%zz%ffAü");
    }
}

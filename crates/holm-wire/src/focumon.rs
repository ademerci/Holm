//! Focumon requests (`formats-neighbours.md` 3.3 to 3.6): the head, the status, the monster's name and the picture
//! address. The listener thread of `holm-net` calls these; nothing here touches a socket.

use holm_base::json::{self, Node, Value};
use holm_base::url::Url;

/// The longest head (3.3 step 1).
pub const MAX_HEAD: usize = 8192;
/// The largest body (3.3 step 4.8).
pub const MAX_BODY: usize = 4096;

/// 3.4: the whole reply for a code.
pub fn reply(code: u16) -> Vec<u8> {
    let reason = match code {
        204 => "No Content",
        400 => "Bad Request",
        403 => "Forbidden",
        405 => "Method Not Allowed",
        _ => "Payload Too Large",
    };
    format!(
        "HTTP/1.1 {code} {reason}\r\nContent-Length: 0\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n"
    )
    .into_bytes()
}

/// Where the head ends in the bytes received so far: `Some(n)` with `n` the first body byte, `None` while it may
/// still come, `Err(400)` once 8192 bytes hold no end (3.3 step 1).
pub fn head_end(received: &[u8]) -> Result<Option<usize>, u16> {
    let window = &received[..received.len().min(MAX_HEAD)];
    match window.windows(4).position(|w| w == b"\r\n\r\n") {
        Some(p) => Ok(Some(p + 4)),
        None if received.len() >= MAX_HEAD => Err(400),
        None => Ok(None),
    }
}

fn latin1_ws(c: char) -> bool {
    matches!(c as u32, 0x09..=0x0D | 0x20 | 0x85 | 0xA0)
}

/// 3.3 steps 2 to 4: judges a head (without its closing empty line); `Ok` is the `Content-Length`.
pub fn judge_head(head: &[u8]) -> Result<usize, u16> {
    let text: String = head.iter().map(|&b| b as char).collect();
    let mut lines = text.split("\r\n");
    let first = lines.next().unwrap_or("");
    let parts: Vec<&str> = first.split(' ').collect();
    let line_ok = parts.len() == 3 && parts[2].starts_with("HTTP/1.");
    let mut headers: Vec<(String, String)> = Vec::new();
    for l in lines {
        if let Some(c) = l.find(':') {
            let name = l[..c].trim_matches(latin1_ws).to_ascii_lowercase();
            let value = l[c + 1..].trim_matches(latin1_ws).to_owned();
            headers.retain(|(n, _)| *n != name);
            headers.push((name, value));
        }
    }
    let get = |n: &str| {
        headers
            .iter()
            .find(|(k, _)| k == n)
            .map(|(_, v)| v.as_str())
    };
    if !line_ok {
        return Err(400);
    }
    if parts[0] != "POST" {
        return Err(405);
    }
    if parts[1] != "/focumon" {
        return Err(403);
    }
    if !matches!(get("host"), Some("127.0.0.1:47631" | "localhost:47631")) {
        return Err(403);
    }
    if !get("origin")
        .is_some_and(|o| o.starts_with("chrome-extension://") || o.starts_with("moz-extension://"))
    {
        return Err(403);
    }
    if get("x-holm-focumon") != Some("1") {
        return Err(403);
    }
    let len = get("content-length")
        .filter(|v| !v.is_empty() && v.bytes().all(|b| b.is_ascii_digit()))
        .and_then(|v| v.parse::<i32>().ok())
        .ok_or(400u16)?;
    if len as usize > MAX_BODY {
        return Err(413);
    }
    Ok(len as usize)
}

/// One whole request as far as received, closed by the peer after `received` (3.3 steps 1 to 6).
pub fn read_request(received: &[u8], now_ms: i64) -> Result<Status, u16> {
    let end = head_end(received)?.ok_or(400u16)?;
    let len = judge_head(&received[..end - 4])?;
    let body = received.get(end..end + len).ok_or(400u16)?;
    read_status(body, now_ms)
}

/// A phase that shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Focus,
    Break,
    Idle,
}

/// A checked status (3.3 step 7).
#[derive(Clone, Debug, PartialEq)]
pub enum Status {
    Gone,
    Shown {
        phase: Phase,
        down: bool,
        /// Milliseconds on the caller's clock: now ± seconds.
        anchor_ms: i64,
        name: String,
        picture: Option<String>,
    },
}

fn depth(n: &Node) -> usize {
    match &n.value {
        Value::List(l) => 1 + l.iter().map(depth).max().unwrap_or(0),
        Value::Object(m) => 1 + m.iter().map(|(_, v)| depth(v)).max().unwrap_or(0),
        _ => 0,
    }
}

/// The last member of that name (2.2 item 2).
pub(crate) fn member<'a>(n: &'a Node, name: &str) -> Option<&'a Node> {
    match &n.value {
        Value::Object(m) => m
            .iter()
            .rev()
            .find(|(k, _)| k.as_deref() == Ok(name))
            .map(|(_, v)| v),
        _ => None,
    }
}

pub(crate) fn number(n: &Node) -> Option<f64> {
    matches!(n.value, Value::Number)
        .then(|| n.raw.parse::<f64>().ok())
        .flatten()
}

pub(crate) fn text(n: &Node) -> Option<&str> {
    match &n.value {
        Value::Text(Ok(s)) => Some(s),
        _ => None,
    }
}

/// 3.3 step 6: the body of a request.
pub fn read_status(body: &[u8], now_ms: i64) -> Result<Status, u16> {
    if body.starts_with(&[0xEF, 0xBB, 0xBF]) {
        return Err(400);
    }
    let body = String::from_utf8_lossy(body);
    let root = json::parse(body.as_bytes(), json::Source::Network).map_err(|_| 400u16)?;
    if !matches!(root.value, Value::Object(_)) || depth(&root) > 4 {
        return Err(400);
    }
    let v = member(&root, "v").ok_or(400u16)?;
    let whole = matches!(v.value, Value::Number) && !v.raw.contains(['.', 'e', 'E']);
    if !whole || v.raw.parse::<i32>() != Ok(1) {
        return Err(400);
    }
    let phase = match member(&root, "phase").and_then(text).ok_or(400u16)? {
        "gone" => return Ok(Status::Gone),
        "focus" => Phase::Focus,
        "break" => Phase::Break,
        "idle" => Phase::Idle,
        _ => return Err(400),
    };
    let down = member(&root, "down").is_some_and(|d| d.value == Value::Bool(true));
    let anchor_ms = if phase == Phase::Idle {
        now_ms
    } else {
        let s = member(&root, "seconds").and_then(number).ok_or(400u16)?;
        if !(0.0..=86400.0).contains(&s) {
            return Err(400);
        }
        let ms = (s * 1000.0).round() as i64;
        if down { now_ms + ms } else { now_ms - ms }
    };
    let name = clean_name(member(&root, "monster").and_then(text).unwrap_or(""));
    let picture = member(&root, "image")
        .and_then(text)
        .and_then(picture_address);
    Ok(Status::Shown {
        phase,
        down,
        anchor_ms,
        name,
        picture,
    })
}

/// 3.5: the monster's name, at most 40 units, never a lone surrogate half.
pub fn clean_name(s: &str) -> String {
    let spaced: String = s
        .chars()
        .map(|c| {
            if c.is_control() || c == '\u{2028}' || c == '\u{2029}' {
                ' '
            } else {
                c
            }
        })
        .collect();
    let joined = spaced
        .split(' ')
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    let mut out = String::new();
    let mut units = 0;
    for c in joined.chars() {
        if units + c.len_utf16() > 40 {
            break;
        }
        units += c.len_utf16();
        out.push(c);
    }
    out.trim_end().to_owned()
}

/// 3.6: the normalised picture address, or `None` when it is dropped.
pub fn picture_address(s: &str) -> Option<String> {
    if s.trim().is_empty() || s.encode_utf16().count() > 300 {
        return None;
    }
    if s.contains(['?', '#', '\\']) || s.contains("..") || s.to_ascii_lowercase().contains("%2e") {
        return None;
    }
    let u = Url::parse(s)?;
    if u.scheme != "https" || u.port.is_some() || u.user.as_deref().is_some_and(|x| !x.is_empty()) {
        return None;
    }
    if u.host != "focumon.com" && !u.host.ends_with(".focumon.com") {
        return None;
    }
    let p = u.path.to_ascii_lowercase();
    let folder = p.starts_with("/assets/focumon/mini/") || p.starts_with("/assets/focumon/battle/");
    let kind = [".png", ".webp", ".gif"].iter().any(|e| p.ends_with(e));
    (folder && kind).then(|| u.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    // 2026-12-27 10:00:00 UTC as milliseconds of the day is enough: anchors are differences.
    const NOW: i64 = 36_000_000;

    fn st(body: &str) -> Result<Status, u16> {
        read_status(body.as_bytes(), NOW)
    }

    fn shown(body: &str) -> (Phase, bool, i64, String, Option<String>) {
        match st(body).unwrap() {
            Status::Shown {
                phase,
                down,
                anchor_ms,
                name,
                picture,
            } => (phase, down, anchor_ms, name, picture),
            Status::Gone => panic!("gone"),
        }
    }

    #[test]
    fn fo_status_vectors() {
        let a = shown(
            r#"{"v":1,"phase":"focus","down":false,"seconds":1500,"monster":"Breeze","image":"https://www.focumon.com/assets/focumon/mini/breeze.png"}"#,
        );
        assert_eq!(
            a,
            (
                Phase::Focus,
                false,
                NOW - 1_500_000,
                "Breeze".into(),
                Some("https://www.focumon.com/assets/focumon/mini/breeze.png".into())
            )
        );
        let b = shown(
            r#"{"v":1,"phase":"break","down":true,"seconds":300.5,"monster":" A\u0007B ","image":"https://evil.example/x.png"}"#,
        );
        assert_eq!(b, (Phase::Break, true, NOW + 300_500, "A B".into(), None));
        assert_eq!(
            shown(r#"{"v":1,"phase":"idle"}"#),
            (Phase::Idle, false, NOW, String::new(), None)
        );
        assert_eq!(st(r#"{"v":1,"phase":"gone"}"#), Ok(Status::Gone));
        for bad in [
            r#"{"v":1.0,"phase":"focus","seconds":1}"#,
            r#"{"v":2,"phase":"focus","seconds":1}"#,
            r#"{"v":1,"phase":"focus"}"#,
            r#"{"v":1,"phase":"focus","seconds":86401}"#,
            r#"{"v":1,"phase":"focus","seconds":"5"}"#,
            r#"{"v":1,"phase":"Focus","seconds":5}"#,
            r#"{"a":{"b":{"c":{"d":{}}}}}"#,
            r#"{"v":1,"phase":"focus","seconds":1e400}"#,
        ] {
            assert_eq!(st(bad), Err(400), "{bad}");
        }
        assert_eq!(
            shown(r#"{"v":1,"phase":"focus","seconds":5,"x":{"a":{"b":{}}}}"#).2,
            NOW - 5000
        );
        assert_eq!(
            shown(r#"{"v":1,"phase":"focus","seconds":1e3}"#).2,
            NOW - 1_000_000
        );
        let long = format!(
            r#"{{"v":1,"phase":"idle","monster":"{} bcd"}}"#,
            "a".repeat(39)
        );
        assert_eq!(shown(&long).3, "a".repeat(39));
        assert_eq!(st("\u{FEFF}{\"v\":1,\"phase\":\"gone\"}"), Err(400));
        assert_eq!(
            shown(r#"{"v":1,"v":1,"phase":"focus","phase":"idle"}"#).0,
            Phase::Idle
        );
    }

    #[test]
    fn fo_picture_vectors() {
        let p = picture_address;
        assert_eq!(
            p("https://www.focumon.com/assets/focumon/battle/x.GIF").as_deref(),
            Some("https://www.focumon.com/assets/focumon/battle/x.GIF")
        );
        assert!(p("https://cdn.focumon.com/assets/focumon/mini/a.webp").is_some());
        assert_eq!(
            p("https://WWW.Focumon.com/assets/focumon/mini/Owl.PNG").as_deref(),
            Some("https://www.focumon.com/assets/focumon/mini/Owl.PNG")
        );
        let w = "https://www.focumon.com/assets/focumon";
        for bad in [
            format!("{w}/mini/../a.png"),
            format!("{w}/mini/a.png?x=1"),
            format!("{w}/mini/%2E%2E/a.png"),
            format!("{w}/logo.png"),
            "http://www.focumon.com/assets/focumon/mini/a.png".into(),
            "https://www.focumon.com:8443/assets/focumon/mini/a.png".into(),
            "https://u@www.focumon.com/assets/focumon/mini/a.png".into(),
            format!("{w}/mini/a.jpg"),
            "https://focumon.com.evil.example/assets/focumon/mini/a.png".into(),
            format!("{w}/mini/{}.png", "a".repeat(300)),
        ] {
            assert_eq!(p(&bad), None, "{bad}");
        }
        assert!(p("https://@focumon.com:443/assets/focumon/mini/a.png").is_some());
    }

    fn head(lines: &[&str]) -> Vec<u8> {
        lines.join("\r\n").into_bytes()
    }

    #[test]
    fn fo_head_vectors() {
        let good = [
            "POST /focumon HTTP/1.1",
            "Host: 127.0.0.1:47631",
            "Origin: chrome-extension://abc",
            "X-Holm-Focumon: 1",
        ];
        let with = |extra: &[&str], swap: Option<(usize, &str)>| {
            let mut v: Vec<&str> = good.to_vec();
            if let Some((i, s)) = swap {
                v[i] = s;
            }
            v.extend_from_slice(extra);
            judge_head(&head(&v))
        };
        assert_eq!(with(&["Content-Length: 20"], None), Ok(20));
        assert_eq!(
            with(
                &["Content-Length: 20"],
                Some((2, "Origin: https://www.focumon.com"))
            ),
            Err(403)
        );
        assert_eq!(
            judge_head(&head(&[
                "OPTIONS /focumon HTTP/1.1",
                "Host: 127.0.0.1:47631"
            ])),
            Err(405)
        );
        let moz = Some((2, "Origin: moz-extension://abc"));
        assert_eq!(with(&[], moz), Err(400));
        assert_eq!(with(&["Content-Length: +5"], moz), Err(400));
        assert_eq!(with(&["Content-Length: 4097"], moz), Err(413));
        assert_eq!(
            with(&["Content-Length: 5"], Some((1, "Host: LOCALHOST:47631"))),
            Err(403)
        );
        assert_eq!(
            with(
                &["Content-Length: 5"],
                Some((0, "POST /focumon?x HTTP/1.1"))
            ),
            Err(403)
        );
        assert_eq!(
            with(&["Content-Length: 5"], Some((0, "POST /focumon HTTP/2"))),
            Err(400)
        );
        assert_eq!(
            with(&["Content-Length: 5"], Some((0, "post /focumon HTTP/1.1"))),
            Err(405)
        );
        let h11 = head(&[
            "POST /focumon HTTP/1.1",
            "host:   localhost:47631  ",
            "origin:chrome-extension://",
            "x-holm-focumon: 1",
            "content-length: 05",
        ]);
        assert_eq!(judge_head(&h11), Ok(5));
    }

    #[test]
    fn whole_requests() {
        let body = r#"{"v":1,"phase":"gone"}"#;
        let req = format!(
            "POST /focumon HTTP/1.1\r\nHost: 127.0.0.1:47631\r\nOrigin: chrome-extension://x\r\nX-Holm-Focumon: 1\r\nContent-Length: {}\r\n\r\n{body}trailing",
            body.len()
        );
        assert_eq!(read_request(req.as_bytes(), NOW), Ok(Status::Gone));
        assert_eq!(
            read_request(&req.as_bytes()[..req.len() - 12], NOW),
            Err(400)
        );
        assert_eq!(head_end(&vec![b'a'; 8192]), Err(400));
        assert_eq!(head_end(b"POST"), Ok(None));
        assert_eq!(reply(204), b"HTTP/1.1 204 No Content\r\nContent-Length: 0\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n");
        assert!(reply(413).starts_with(b"HTTP/1.1 413 Payload Too Large\r\n"));
    }
}

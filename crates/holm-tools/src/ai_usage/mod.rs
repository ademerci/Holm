//! AI usage readers (`formats-neighbours.md` 9, `ai-usage.md` steps 7 to 9): Anthropic's usage answer, Codex's
//! limit reports and tool calls, Claude's step text and sign-in file. Pure functions over bytes; the jobs of the
//! program read the files and send the requests.

use holm_base::json::{self, Node, Value};
use holm_base::time::ticks_of;

pub mod log;
mod vendors;
pub use vendors::*;

const TICKS_PER_SECOND: i64 = 10_000_000;
/// Ticks of 1970-01-01.
const UNIX_TICKS: i64 = 621_355_968_000_000_000;

/// One limit as the page and the rings show it.
#[derive(Clone, Debug, PartialEq)]
pub struct Limit {
    /// The kind as the vendor names it (`session`, `weekly_opus`, `primary`, …).
    pub id: String,
    pub name: String,
    /// 0..100.
    pub percent: f64,
    /// Ticks (100 ns since year 1, UTC).
    pub reset: Option<i64>,
    pub window_minutes: Option<u32>,
    /// The group the page shows it under (`By model`, `Gemini Models`, …).
    pub group: Option<String>,
    /// Paused by the vendor (Cursor `enabled: false`, Antigravity `disabled`).
    pub paused: bool,
}

fn member<'a>(n: &'a Node, name: &str) -> Option<&'a Node> {
    match &n.value {
        Value::Object(m) => m
            .iter()
            .rev()
            .find(|(k, _)| k.as_deref() == Ok(name))
            .map(|(_, v)| v),
        _ => None,
    }
}

fn text(n: Option<&Node>) -> Option<&str> {
    match n.map(|n| &n.value) {
        Some(Value::Text(Ok(s))) => Some(s),
        _ => None,
    }
}

fn number(n: Option<&Node>) -> Option<f64> {
    let n = n?;
    matches!(n.value, Value::Number)
        .then(|| n.raw.parse::<f64>().ok())
        .flatten()
}

fn whole<T: std::str::FromStr>(n: Option<&Node>) -> Option<T> {
    let n = n?;
    (matches!(n.value, Value::Number) && !n.raw.contains(['.', 'e', 'E']))
        .then(|| n.raw.parse().ok())
        .flatten()
}

fn is_object(n: Option<&Node>) -> bool {
    matches!(n.map(|n| &n.value), Some(Value::Object(_)))
}

/// A *time text* (2.2 item 5), as ticks in UTC.
/// shortcut: local to this module; move to `holm-base` when a second reader needs it.
pub fn time_text(s: &str) -> Option<i64> {
    let s = s.trim();
    let b = s.as_bytes();
    let num = |r: std::ops::Range<usize>| -> Option<i64> {
        let t = s.get(r)?;
        (!t.is_empty() && t.bytes().all(|c| c.is_ascii_digit()))
            .then(|| t.parse().ok())
            .flatten()
    };
    if b.len() < 10 || b[4] != b'-' || b[7] != b'-' {
        return None;
    }
    let (y, mo, d) = (num(0..4)?, num(5..7)?, num(8..10)?);
    let mut i = 10;
    let (mut h, mut mi, mut sec, mut frac) = (0, 0, 0, 0i64);
    let mut carry = 0i64;
    if i < b.len()
        && matches!(b[i], b'T' | b't' | b' ')
        && b.get(i + 1).is_some_and(u8::is_ascii_digit)
    {
        h = num(i + 1..i + 3)?;
        if b.get(i + 3) != Some(&b':') {
            return None;
        }
        mi = num(i + 4..i + 6)?;
        i += 6;
        if b.get(i) == Some(&b':') {
            sec = num(i + 1..i + 3)?;
            i += 3;
            if b.get(i) == Some(&b'.') {
                let start = i + 1;
                let mut j = start;
                while b.get(j).is_some_and(u8::is_ascii_digit) {
                    j += 1;
                }
                if j == start {
                    return None;
                }
                let digits = &s[start..j];
                let mut f: i64 = format!("{:0<7}", &digits[..digits.len().min(7)])
                    .parse()
                    .ok()?;
                if digits.len() > 7 && digits.as_bytes()[7] >= b'5' {
                    f += 1;
                }
                if f == TICKS_PER_SECOND {
                    f = 0;
                    carry = TICKS_PER_SECOND;
                }
                frac = f;
                i = j;
            }
        }
    }
    let mut offset_min = 0i64;
    match b.get(i) {
        None => {}
        Some(b'Z' | b'z') if i + 1 == b.len() => {}
        Some(&c @ (b'+' | b'-')) => {
            let rest = &s[i + 1..];
            let (oh, om) = match rest.len() {
                2 => (num(i + 1..i + 3)?, 0),
                4 => (num(i + 1..i + 3)?, num(i + 3..i + 5)?),
                5 if rest.as_bytes()[2] == b':' => (num(i + 1..i + 3)?, num(i + 4..i + 6)?),
                _ => return None,
            };
            if om >= 60 || oh * 60 + om > 14 * 60 {
                return None;
            }
            offset_min = (oh * 60 + om) * if c == b'-' { -1 } else { 1 };
        }
        _ => return None,
    }
    let t = ticks_of(y, mo, d, h, mi, sec, frac)? + carry - offset_min * 60 * TICKS_PER_SECOND;
    let max = ticks_of(9999, 12, 31, 23, 59, 59, TICKS_PER_SECOND - 1)?;
    (0..=max).contains(&t).then_some(t)
}

/// Unix seconds as ticks, inside years 1 to 9999.
fn unix_ticks(secs: f64) -> Option<i64> {
    let t = secs * TICKS_PER_SECOND as f64 + UNIX_TICKS as f64;
    let max = ticks_of(9999, 12, 31, 23, 59, 59, TICKS_PER_SECOND - 1)? as f64;
    (t.is_finite() && (0.0..=max).contains(&t)).then_some(t as i64)
}

/// 9.9 step 4: the title case of .NET 10 after `_` became a space.
pub fn title_case(kind: &str) -> String {
    let s = kind.replace('_', " ");
    let mut out = String::new();
    let mut word = String::new();
    let flush = |w: &mut String, out: &mut String| {
        let letters: Vec<char> = w.chars().filter(|c| c.is_alphabetic()).collect();
        if !letters.is_empty() && letters.iter().all(|c| c.is_uppercase()) {
            out.push_str(w);
        } else {
            let mut first = true;
            for c in w.chars() {
                if c.is_alphabetic() && first {
                    out.extend(c.to_uppercase());
                    first = false;
                } else if c.is_alphabetic() {
                    out.extend(c.to_lowercase());
                } else {
                    out.push(c);
                }
            }
        }
        w.clear();
    };
    for c in s.chars() {
        if c.is_alphanumeric() || c == '\'' {
            word.push(c);
        } else {
            flush(&mut word, &mut out);
            out.push(c);
        }
    }
    flush(&mut word, &mut out);
    out
}

fn anthropic_name(kind: &str) -> String {
    match kind {
        "session" | "five_hour" => "Current session".into(),
        "seven_day" | "weekly_all" | "weekly" => "Weekly · all models".into(),
        "seven_day_opus" | "weekly_opus" => "Weekly · Opus".into(),
        "weekly_scoped" => "Weekly · model-scoped".into(),
        k => title_case(k),
    }
}

fn anthropic_window(kind: &str) -> Option<u32> {
    match kind {
        "session" | "five_hour" => Some(300),
        k if k.starts_with("weekly") || k.starts_with("seven_day") => Some(10080),
        _ => None,
    }
}

/// Any failure of a vendor answer: the last numbers stay.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Malformed;

fn object_root(body: &[u8]) -> Result<Node, Malformed> {
    if body.starts_with(&[0xEF, 0xBB, 0xBF]) {
        return Err(Malformed);
    }
    let t = String::from_utf8_lossy(body);
    let root = json::parse(t.as_bytes(), json::Source::Network).map_err(|_| Malformed)?;
    if is_object(Some(&root)) {
        Ok(root)
    } else {
        Err(Malformed)
    }
}

/// 9.9 *Answer*: Anthropic's usage.
pub fn anthropic(body: &[u8]) -> Result<Vec<Limit>, Malformed> {
    let root = object_root(body)?;
    let mut listed = Vec::new();
    if let Some(Value::List(items)) = member(&root, "limits").map(|l| &l.value) {
        for it in items {
            let (Some(kind), Some(p), Some(reset)) = (
                text(member(it, "kind")),
                number(member(it, "percent")).filter(|p| p.is_finite()),
                text(member(it, "resets_at")).and_then(time_text),
            ) else {
                continue;
            };
            listed.push(Limit {
                id: kind.to_owned(),
                name: anthropic_name(kind),
                percent: p.clamp(0.0, 100.0),
                reset: Some(reset),
                window_minutes: anthropic_window(kind),
                group: None,
                paused: false,
            });
        }
    }
    let mut out = listed.clone();
    for (field, ids) in [
        ("five_hour", &["session", "five_hour"][..]),
        ("seven_day", &["seven_day", "weekly_all", "weekly"][..]),
    ] {
        let Some(o) = member(&root, field).filter(|o| is_object(Some(o))) else {
            continue;
        };
        let Some(p) = number(member(o, "utilization")).filter(|p| p.is_finite()) else {
            continue;
        };
        let p = p.clamp(0.0, 100.0);
        let reset = text(member(o, "resets_at")).and_then(time_text);
        let name = anthropic_name(field);
        let twin = listed.iter().any(|l| {
            ids.contains(&l.id.as_str())
                || l.name == name
                || matches!((l.reset, reset), (Some(a), Some(b)) if (a - b).abs() <= TICKS_PER_SECOND && (l.percent - p).abs() <= 0.5)
        });
        if !twin {
            out.push(Limit {
                id: field.to_owned(),
                name,
                percent: p,
                reset,
                window_minutes: anthropic_window(field),
                group: None,
                paused: false,
            });
        }
    }
    let first = |l: &Limit| !matches!(l.id.as_str(), "session" | "five_hour");
    out.sort_by_key(first); // stable: the rest keep their order
    Ok(out)
}

/// AI-006: the name of a Codex limit by its window (in lower case; the page writes it capitalised).
pub fn window_name(minutes: Option<u32>) -> String {
    match minutes {
        Some(10080) => "weekly limit".into(),
        Some(1440) => "daily limit".into(),
        Some(m) if m % 60 == 0 => format!("{}-hour limit", m / 60),
        Some(m) => format!("{m}-minute limit"),
        None => "reported limit".into(),
    }
}

/// What one Codex line gave (9.4).
#[derive(Clone, Debug, PartialEq, Default)]
pub struct CodexLine {
    pub folder: Option<String>,
    pub total_tokens: Option<i64>,
    /// `Some` replaces the whole set of limits; with the report time in ticks, if any.
    pub limits: Option<(Vec<Limit>, Option<i64>)>,
    pub step: Option<String>,
    /// `Some(true)` ended, `Some(false)` at work again.
    pub ended: Option<bool>,
}

/// *On one line* (9.3): line breaks and FF become one space, then trimmed.
pub fn one_line(s: &str) -> String {
    s.replace("\r\n", " ")
        .chars()
        .map(|c| {
            if matches!(
                c,
                '\r' | '\n' | '\u{85}' | '\u{2028}' | '\u{2029}' | '\u{C}'
            ) {
                ' '
            } else {
                c
            }
        })
        .collect::<String>()
        .trim()
        .to_owned()
}

/// *Cut to n* (9.3): longer than n units keeps n − 1, trimmed at the end, plus `…`.
pub fn cut(s: &str, n: usize) -> String {
    if s.encode_utf16().count() <= n {
        return s.to_owned();
    }
    let mut u = 0;
    let kept: String = s
        .chars()
        .take_while(|c| {
            u += c.len_utf16();
            u < n
        })
        .collect();
    format!("{}…", kept.trim_end())
}

/// A Claude *count*: any number cut towards zero, missing, not a number or negative gives 0.
fn claude_count(n: Option<&Node>) -> i64 {
    number(n)
        .filter(|v| *v > 0.0)
        .map(|v| v.trunc().min(i64::MAX as f64) as i64)
        .unwrap_or(0)
}

/// 9.4: one Codex line (marker checks included).
pub fn codex_line(raw: &str) -> CodexLine {
    let mut out = CodexLine::default();
    if ["\"task_complete\"", "\"turn_aborted\""]
        .iter()
        .any(|m| raw.contains(m))
    {
        out.ended = Some(true);
    } else if ["\"task_started\"", "\"user_message\""]
        .iter()
        .any(|m| raw.contains(m))
    {
        out.ended = Some(false);
    }
    let parsed = [
        "\"token_count\"",
        "\"session_meta\"",
        "\"function_call\"",
        "\"local_shell_call\"",
        "\"custom_tool_call\"",
    ];
    if !parsed.iter().any(|m| raw.contains(m)) {
        return out;
    }
    let Ok(root) = json::parse(raw.as_bytes(), json::Source::File) else {
        return out;
    };
    let Some(payload) = member(&root, "payload").filter(|p| is_object(Some(p))) else {
        return out;
    };
    if text(member(&root, "type")) == Some("session_meta") {
        out.folder = text(member(payload, "cwd"))
            .filter(|c| !c.is_empty())
            .map(str::to_owned);
    }
    match text(member(payload, "type")) {
        Some("token_count") => {
            let info = member(payload, "info");
            let total = claude_count(
                info.and_then(|i| member(i, "total_token_usage"))
                    .and_then(|t| member(t, "total_tokens")),
            );
            out.total_tokens = (total > 0).then_some(total);
            let rl = member(payload, "rate_limits")
                .filter(|r| is_object(Some(r)))
                .or_else(|| {
                    info.and_then(|i| member(i, "rate_limits"))
                        .filter(|r| is_object(Some(r)))
                });
            if let Some(rl) = rl {
                let at = text(member(&root, "timestamp")).and_then(time_text);
                let mut set = Vec::new();
                for key in ["primary", "secondary"] {
                    let Some(o) = member(rl, key).filter(|o| is_object(Some(o))) else {
                        continue;
                    };
                    let Some(p) = number(member(o, "used_percent")) else {
                        continue;
                    };
                    let reset = match whole::<i64>(member(o, "resets_at")) {
                        Some(s) => unix_ticks(s as f64),
                        None => match (number(member(o, "resets_in_seconds")), at) {
                            (Some(s), Some(at)) => {
                                let t = at as f64 + s * TICKS_PER_SECOND as f64;
                                unix_ticks((t - UNIX_TICKS as f64) / TICKS_PER_SECOND as f64)
                            }
                            _ => None,
                        },
                    };
                    let window = whole::<i32>(member(o, "window_minutes"))
                        .filter(|w| *w > 0)
                        .map(|w| w as u32);
                    set.push(Limit {
                        id: key.to_owned(),
                        name: window_name(window),
                        percent: if p.is_nan() { 0.0 } else { p.clamp(0.0, 100.0) },
                        reset,
                        window_minutes: window,
                        group: None,
                        paused: false,
                    });
                }
                out.limits = Some((set, at));
            }
        }
        Some(kind @ ("function_call" | "local_shell_call" | "custom_tool_call")) => {
            out.ended = Some(false);
            let name = text(member(payload, "name"))
                .map(str::to_owned)
                .unwrap_or_else(|| {
                    if kind == "local_shell_call" {
                        "shell"
                    } else {
                        "tool"
                    }
                    .to_owned()
                });
            let args_doc;
            let args = match text(member(payload, "arguments")) {
                Some(a) => {
                    args_doc = json::parse(a.as_bytes(), json::Source::File).ok();
                    args_doc.as_ref()
                }
                None => member(payload, "action"),
            };
            let command = args
                .and_then(|a| member(a, "command"))
                .and_then(|c| match &c.value {
                    Value::Text(Ok(s)) => Some(s.clone()),
                    Value::List(l) => Some(
                        l.iter()
                            .filter_map(|x| text(Some(x)))
                            .collect::<Vec<_>>()
                            .join(" "),
                    ),
                    _ => None,
                });
            out.step = Some(match command.map(|c| one_line(&c)) {
                Some(c) => cut(&format!("{name}: {}", cut(&c, 40)), 60),
                None => cut(&name, 60),
            });
        }
        _ => {}
    }
    out
}

/// What one Claude line gave (9.3).
#[derive(Clone, Debug, PartialEq, Default)]
pub struct ClaudeLine {
    /// The turn is the user's again (a `"type":"user"` line).
    pub user: bool,
    pub folder: Option<String>,
    /// Assistant lines only: `Some(true)` ended, `Some(false)` at work.
    pub ended: Option<bool>,
    pub step: Option<String>,
    /// Message id (if a text), tokens, time in ticks.
    pub usage: Option<(Option<String>, i64, i64)>,
}

/// 9.3: the folder of a user line, the raw text after the first `"cwd":"` up to its closing quote within 1023 bytes.
fn raw_cwd(raw: &str) -> Option<String> {
    let start = raw.find("\"cwd\":\"")? + 6;
    let b = raw.as_bytes();
    let mut i = start + 1;
    while i < b.len() && i <= start + 1023 {
        match b[i] {
            b'\\' => i += 2,
            b'"' => {
                let n = json::parse(&b[start..=i], json::Source::File).ok()?;
                return text(Some(&n)).filter(|t| !t.is_empty()).map(str::to_owned);
            }
            _ => i += 1,
        }
    }
    None
}

/// 9.3: one Claude line (marker checks included).
pub fn claude_line(raw: &str) -> ClaudeLine {
    let mut out = ClaudeLine::default();
    if !raw.contains("\"type\":\"assistant\"") {
        if raw.contains("\"type\":\"user\"") {
            out.user = true;
            out.folder = raw_cwd(raw);
        }
        return out;
    }
    let Ok(root) = json::parse(raw.as_bytes(), json::Source::File) else {
        return out;
    };
    let Some(msg) = member(&root, "message").filter(|m| is_object(Some(m))) else {
        return out;
    };
    if text(member(&root, "type")) != Some("assistant") {
        return out;
    }
    out.folder = text(member(&root, "cwd"))
        .filter(|c| !c.is_empty())
        .map(str::to_owned);
    out.ended = Some(text(member(msg, "stop_reason")).is_some_and(|r| r != "tool_use"));
    if let Some(Node {
        value: Value::List(items),
        ..
    }) = member(msg, "content")
    {
        for it in items {
            if text(member(it, "type")) == Some("tool_use")
                && let Some(name) = text(member(it, "name")).filter(|n| !n.is_empty())
            {
                out.step = Some(claude_step(name, member(it, "input")));
            }
        }
    }
    let usage = member(msg, "usage").filter(|u| is_object(Some(u)));
    let time = text(member(&root, "timestamp")).and_then(time_text);
    if let (Some(u), Some(t)) = (usage, time) {
        let tokens = [
            "input_tokens",
            "cache_creation_input_tokens",
            "output_tokens",
        ]
        .iter()
        .fold(0i64, |s, k| s.saturating_add(claude_count(member(u, k))));
        let id = text(member(msg, "id")).map(str::to_owned);
        out.usage = Some((id, tokens, t));
    }
    out
}

/// 9.3: the step of a Claude `tool_use` item from its `name` and `input`.
pub fn claude_step(name: &str, input: Option<&Node>) -> String {
    let name = match name.strip_prefix("mcp__") {
        Some(rest) if rest.contains("__") => name.rsplit("__").next().unwrap_or(name),
        _ => name,
    };
    let field = |k: &str| {
        input
            .and_then(|i| text(member(i, k)))
            .filter(|t| !t.is_empty())
    };
    let detail = if let Some(d) = field("description") {
        Some(d.to_owned())
    } else if let Some(p) = field("file_path") {
        let p = p.trim_end_matches(['/', '\\']);
        let f = p.rsplit(['/', '\\']).next().unwrap_or("");
        Some(if f.len() == 2 && f.ends_with(':') {
            String::new()
        } else {
            f.to_owned()
        })
    } else {
        field("command")
            .or_else(|| field("pattern"))
            .map(|c| cut(&one_line(c), 40))
    };
    match detail.map(|d| one_line(&d)).filter(|d| !d.is_empty()) {
        Some(d) => cut(&one_line(&format!("{name}: {d}")), 60),
        None => cut(name, 60),
    }
}

/// 9.9 *Sign-in file*: the usable token and whether it has expired, or `None` (not signed in by this file).
pub fn claude_sign_in(bytes: &[u8], now_unix_ms: i64) -> Option<(String, bool)> {
    if bytes.is_empty() || bytes.len() > 64 * 1024 || bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
        return None;
    }
    let root = json::parse(bytes, json::Source::File).ok()?;
    let obj = member(&root, "claudeAiOauth").unwrap_or(&root);
    if !is_object(Some(obj)) {
        return None;
    }
    let token = text(member(obj, "accessToken"))?;
    if token.trim().is_empty() || !token.chars().all(|c| ('\u{20}'..='\u{7E}').contains(&c)) {
        return None;
    }
    let expired = match member(obj, "expiresAt") {
        None => false,
        Some(n) => number(Some(n))? <= (now_unix_ms + 60_000) as f64,
    };
    Some((token.to_owned(), expired))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(s: &str) -> i64 {
        time_text(s).unwrap()
    }

    #[test]
    fn time_texts() {
        assert_eq!(t("2027-01-15"), t("2027-01-15T00:00:00Z"));
        assert_eq!(t(" 2027-01-15t01:00+01 "), t("2027-01-15T00:00:00Z"));
        assert_eq!(
            t("2027-01-15 00:00:00.123456+00:00") - t("2027-01-15Z"),
            1_234_560
        );
        assert_eq!(
            t("2027-01-15T00:00:00.99999999Z"),
            t("2027-01-15T00:00:01Z")
        );
        assert_eq!(t("2027-01-15T01:00:00+0100"), t("2027-01-15T00:00:00"));
        for bad in [
            "2027-01-15T00:00:00+14:01",
            "0001-01-01T00:00:00+01:00",
            "2027-02-29",
            "27-01-15",
            "2027-01-15T1:00",
            "2027-01-15T00:00:00.Z",
        ] {
            assert_eq!(time_text(bad), None, "{bad}");
        }
    }

    #[test]
    fn ai6_ai17_ai7_anthropic() {
        let a = anthropic(br#"{"five_hour":{"utilization":42.5,"resets_at":"2026-12-27T14:00:00.123456+00:00"},"seven_day":{"utilization":17,"resets_at":"2027-01-01T00:00:00Z"},"seven_day_opus":{"utilization":3}}"#).unwrap();
        assert_eq!(a.len(), 2);
        assert_eq!(
            (a[0].name.as_str(), a[0].percent, a[0].window_minutes),
            ("Current session", 42.5, Some(300))
        );
        assert_eq!(a[0].reset, Some(t("2026-12-27T14:00:00.123456Z")));
        assert_eq!(
            (a[1].name.as_str(), a[1].percent, a[1].window_minutes),
            ("Weekly · all models", 17.0, Some(10080))
        );
        let b = anthropic(br#"{"five_hour":{"utilization":5}}"#).unwrap();
        assert_eq!(
            (b[0].percent, b[0].reset, b[0].window_minutes),
            (5.0, None, Some(300))
        );
        let c = anthropic(br#"{"limits":[{"kind":"weekly_opus","percent":120,"resets_at":"2027-01-01T00:00:00Z"},{"kind":"session","percent":10,"resets_at":"2026-12-27T14:00:00Z"},{"kind":"extra_thing","percent":5,"resets_at":"2027-01-01T00:00:00Z"},{"kind":"weekly","percent":5}],"five_hour":{"utilization":11,"resets_at":"2026-12-27T14:00:00Z"},"seven_day":{"utilization":20,"resets_at":"2027-01-02T00:00:00Z"}}"#).unwrap();
        let got: Vec<(&str, f64, Option<u32>)> = c
            .iter()
            .map(|l| (l.name.as_str(), l.percent, l.window_minutes))
            .collect();
        assert_eq!(
            got,
            [
                ("Current session", 10.0, Some(300)),
                ("Weekly · Opus", 100.0, Some(10080)),
                ("Extra Thing", 5.0, None),
                ("Weekly · all models", 20.0, Some(10080))
            ]
        );
        assert_eq!(anthropic(b"[]"), Err(Malformed));
        assert_eq!(anthropic(b"nope"), Err(Malformed));
    }

    #[test]
    fn round_3_window_names_and_twins() {
        // findings-answers Round 3: whole hours by their own length, other lengths in minutes.
        assert_eq!(window_name(Some(60)), "1-hour limit");
        assert_eq!(window_name(Some(300)), "5-hour limit");
        assert_eq!(window_name(Some(90)), "90-minute limit");
        // A named window without reset: same kind is a twin, same percent alone is not.
        let same = anthropic(br#"{"limits":[{"kind":"session","percent":7,"resets_at":"2026-12-27T14:00:00Z"}],"five_hour":{"utilization":7}}"#).unwrap();
        assert_eq!(same.len(), 1);
        let other = anthropic(br#"{"limits":[{"kind":"weekly_opus","percent":7,"resets_at":"2026-12-27T14:00:00Z"}],"five_hour":{"utilization":7}}"#).unwrap();
        assert_eq!(other.len(), 2);
    }

    #[test]
    fn title_cases() {
        for (a, b) in [
            ("5h limit", "5H Limit"),
            ("x2y", "X2y"),
            ("max-plan", "Max-Plan"),
            ("o'neil", "O'neil"),
            ("aBC", "Abc"),
            ("ABC_def", "ABC Def"),
        ] {
            assert_eq!(title_case(a), b);
        }
    }

    #[test]
    fn ai3_ai4_ai5_codex() {
        let l = codex_line(
            r#"{"timestamp":"2026-12-27T09:50:00Z","type":"event_msg","payload":{"type":"token_count","info":{"total_token_usage":{"total_tokens":5000}},"rate_limits":{"primary":{"used_percent":42.0,"window_minutes":300,"resets_in_seconds":60},"secondary":{"used_percent":31,"window_minutes":10080,"resets_at":1798761600}}}}"#,
        );
        assert_eq!(l.total_tokens, Some(5000));
        let (set, at) = l.limits.unwrap();
        assert_eq!(at, Some(t("2026-12-27T09:50:00Z")));
        assert_eq!(
            (set[0].percent, set[0].name.as_str(), set[0].reset),
            (42.0, "5-hour limit", Some(t("2026-12-27T09:51:00Z")))
        );
        assert_eq!(
            (set[1].percent, set[1].name.as_str(), set[1].reset),
            (31.0, "weekly limit", Some(t("2027-01-01T00:00:00Z")))
        );
        let c = codex_line(
            r#"{"timestamp":"x","payload":{"type":"function_call","name":"shell","arguments":"{\"command\":[\"bash\",\"-lc\",\"npm test\"]}"}}"#,
        );
        assert_eq!(c.step.as_deref(), Some("shell: bash -lc npm test"));
        assert_eq!(c.ended, Some(false));
        let names: Vec<String> = [Some(10080), Some(1440), Some(300), Some(90), None]
            .into_iter()
            .map(window_name)
            .collect();
        assert_eq!(
            names,
            [
                "weekly limit",
                "daily limit",
                "5-hour limit",
                "90-minute limit",
                "reported limit"
            ]
        );
        let far = codex_line(
            r#"{"payload":{"type":"token_count","rate_limits":{"primary":{"used_percent":150,"resets_at":999999999999}}}}"#,
        );
        let (set, at) = far.limits.unwrap();
        assert_eq!((set[0].percent, set[0].reset, at), (100.0, None, None));
        assert_eq!(
            codex_line(r#"{"type":"x","payload":{"type":"task_complete"}}"#).ended,
            Some(true)
        );
        let meta = codex_line(r#"{"type":"session_meta","payload":{"cwd":"/home/u/p"}}"#);
        assert_eq!(meta.folder.as_deref(), Some("/home/u/p"));
    }

    #[test]
    fn claude_lines() {
        let a = claude_line(
            r#"{"type":"assistant","cwd":"/p","timestamp":"2026-12-27T09:20:00Z","message":{"id":"m1","stop_reason":"tool_use","content":[{"type":"tool_use","name":"Read","input":{"file_path":"/p/a.rs"}}],"usage":{"input_tokens":100,"cache_creation_input_tokens":20,"cache_read_input_tokens":999,"output_tokens":30}}}"#,
        );
        assert_eq!(a.folder.as_deref(), Some("/p"));
        assert_eq!(a.ended, Some(false));
        assert_eq!(a.step.as_deref(), Some("Read: a.rs"));
        assert_eq!(
            a.usage,
            Some((Some("m1".into()), 150, t("2026-12-27T09:20:00Z")))
        );
        let done = claude_line(r#"{"type":"assistant","message":{"stop_reason":"end_turn"}}"#);
        assert_eq!((done.ended, done.usage), (Some(true), None));
        let u = claude_line(r#"{"type":"user","cwd":"C:\\w\\p","message":{}}"#);
        assert!(u.user);
        assert_eq!(u.folder.as_deref(), Some("C:\\w\\p"));
        let long = format!(r#"{{"type":"user","cwd":"{}"}}"#, "a".repeat(1100));
        assert_eq!(claude_line(&long).folder, None);
        assert_eq!(
            claude_line(r#"{"type":"assistant","message":5}"#),
            ClaudeLine::default()
        );
    }

    #[test]
    fn ai2_claude_steps() {
        let input = json::parse(
            br#"{"command":"npm test -- --watch=false --reporter dot --bail 1 --verbose"}"#,
            json::Source::File,
        )
        .unwrap();
        assert_eq!(
            claude_step("mcp__srv__search_docs", Some(&input)),
            "search_docs: npm test -- --watch=false --reporter do…"
        );
        let edit = json::parse(br#"{"file_path":"C:\\x\\Gifs.cs"}"#, json::Source::File).unwrap();
        assert_eq!(claude_step("Edit", Some(&edit)), "Edit: Gifs.cs");
        let root = json::parse(br#"{"file_path":"C:"}"#, json::Source::File).unwrap();
        assert_eq!(claude_step("Read", Some(&root)), "Read");
        assert_eq!(claude_step("Bash", None), "Bash");
        let d = json::parse(br#"{"description":"Run\r\nthe tests"}"#, json::Source::File).unwrap();
        assert_eq!(claude_step("Bash", Some(&d)), "Bash: Run the tests");
    }

    #[test]
    fn claude_sign_in_file() {
        let now = 1_800_000_000_000;
        assert_eq!(
            claude_sign_in(
                br#"{"claudeAiOauth":{"accessToken":"tok","expiresAt":1900000000000}}"#,
                now
            ),
            Some(("tok".into(), false))
        );
        assert_eq!(
            claude_sign_in(br#"{"accessToken":"tok","expiresAt":1800000030000}"#, now),
            Some(("tok".into(), true))
        );
        assert_eq!(
            claude_sign_in(br#"{"accessToken":"tok"}"#, now),
            Some(("tok".into(), false))
        );
        for bad in [
            &br#"{"accessToken":"a\nb"}"#[..],
            br#"{"accessToken":"  "}"#,
            br#"{"accessToken":5}"#,
            br#"[1]"#,
            br#"{"accessToken":"t","expiresAt":null}"#,
            b"",
            br#"{"accessToken":"t\u00e9"}"#,
        ] {
            assert_eq!(claude_sign_in(bad, now), None);
        }
    }
}

/// The tools of AI-009 (9.5 to 9.8), whose logs give tokens of 24 hours.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TokenTool {
    Gemini,
    Antigravity,
    Copilot,
    Pi,
}

/// One keyed event of 9.5 to 9.8: `tokens` 0 with `prompt` false is never made.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TokenEvent {
    pub key: String,
    /// Ticks.
    pub time: i64,
    pub tokens: i64,
    pub prompt: bool,
}

/// A *token count* (9.2): a whole number 1 to 2,147,483,647, else 0.
fn token_count(n: Option<&Node>) -> i64 {
    whole::<i64>(n)
        .filter(|v| (1..=i32::MAX as i64).contains(v))
        .unwrap_or(0)
}

fn path<'a>(n: &'a Node, names: &[&str]) -> Option<&'a Node> {
    let mut n = n;
    for m in names {
        n = member(n, m)?;
    }
    Some(n)
}

/// 9.5 to 9.8: the events of one line (a Gemini `.json` snapshot is one whole-file line). Marker checks included.
pub fn token_events(tool: TokenTool, raw: &str) -> Vec<TokenEvent> {
    let markers: &[&str] = match tool {
        TokenTool::Copilot => &["\"session.usage_record\"", "\"user.message\""],
        TokenTool::Antigravity => &["\"PLANNER_RESPONSE\"", "\"USER_INPUT\""],
        _ => &[],
    };
    if !markers.is_empty() && !markers.iter().any(|m| raw.contains(m)) {
        return Vec::new();
    }
    let Ok(root) = json::parse(raw.as_bytes(), json::Source::File) else {
        return Vec::new();
    };
    let time = |n: &Node, m: &str| text(member(n, m)).and_then(time_text);
    let ev = |key: String, time: i64, tokens: i64, prompt: bool| {
        (tokens > 0 || prompt).then_some(TokenEvent {
            key,
            time,
            tokens,
            prompt,
        })
    };
    let mut out = Vec::new();
    match tool {
        TokenTool::Gemini => {
            fn list(n: Option<&Node>) -> Vec<&Node> {
                match n.map(|n| &n.value) {
                    Some(Value::List(l)) => l.iter().collect(),
                    _ => Vec::new(),
                }
            }
            let mut msgs = list(path(&root, &["$set", "messages"]));
            msgs.extend(list(member(&root, "messages")));
            msgs.push(&root);
            for m in msgs {
                if text(member(m, "type")) != Some("gemini") {
                    continue;
                }
                let (Some(t), Some(id)) = (time(m, "timestamp"), text(member(m, "id"))) else {
                    continue;
                };
                out.extend(ev(
                    id.to_owned(),
                    t,
                    token_count(path(m, &["tokens", "total"])),
                    false,
                ));
            }
        }
        TokenTool::Antigravity => {
            let Some(t) = time(&root, "created_at") else {
                return out;
            };
            let Some(step) =
                member(&root, "step_index").filter(|s| matches!(s.value, Value::Number))
            else {
                return out;
            };
            if text(member(&root, "status")) != Some("DONE") {
                return out;
            }
            let key = format!(
                "{}:{}",
                step.raw,
                text(member(&root, "created_at")).unwrap_or("")
            );
            match (text(member(&root, "type")), text(member(&root, "source"))) {
                (Some("USER_INPUT"), Some("USER_EXPLICIT")) => out.extend(ev(key, t, 0, true)),
                (Some("PLANNER_RESPONSE"), Some("MODEL")) => {
                    let n = ["input_tokens", "cache_read_tokens", "output_tokens"]
                        .iter()
                        .map(|m| token_count(member(&root, m)))
                        .sum();
                    out.extend(ev(key, t, n, false));
                }
                _ => {}
            }
        }
        TokenTool::Copilot => {
            let (Some(t), Some(id)) = (time(&root, "timestamp"), text(member(&root, "id"))) else {
                return out;
            };
            match text(member(&root, "type")) {
                Some("user.message")
                    if text(path(&root, &["data", "parentAgentTaskId"]))
                        .is_none_or(str::is_empty) =>
                {
                    let k = text(path(&root, &["data", "messageId"])).unwrap_or(id);
                    out.extend(ev(format!("prompt:{k}"), t, 0, true));
                }
                Some("session.usage_record") => {
                    let u = path(&root, &["data", "usage"]);
                    let n = u.map_or(0, |u| {
                        token_count(member(u, "inputTokens"))
                            + token_count(member(u, "outputTokens"))
                    });
                    let k = u
                        .and_then(|u| text(path(u, &["accounting", "usageId"])))
                        .unwrap_or(id);
                    out.extend(ev(format!("usage:{k}"), t, n, false));
                }
                _ => {}
            }
        }
        TokenTool::Pi => {
            let (Some(t), Some(id)) = (time(&root, "timestamp"), text(member(&root, "id"))) else {
                return out;
            };
            let key = id.to_owned();
            match text(member(&root, "type")) {
                Some("compaction" | "branch_summary") => out.extend(ev(
                    key,
                    t,
                    token_count(path(&root, &["usage", "totalTokens"])),
                    false,
                )),
                Some("message") => match text(path(&root, &["message", "role"])) {
                    Some("user") => out.extend(ev(key, t, 0, true)),
                    Some("assistant") => out.extend(ev(
                        key,
                        t,
                        token_count(path(&root, &["message", "usage", "totalTokens"])),
                        false,
                    )),
                    _ => {}
                },
                _ => {}
            }
        }
    }
    out
}

//! `formats-neighbours.md` 9.1, 9.3 estimate (AI-003), 9.10 Copilot, 9.11 Cursor, 9.12 and 9.13 Antigravity.
//! Pure functions; the jobs read the files, open sealed values with `holm-crypto` and send the requests.

use super::{
    Limit, Malformed, TICKS_PER_SECOND, UNIX_TICKS, is_object, member, number, object_root, text,
    time_text, whole, window_name,
};
use holm_base::json::{self, Node, Value};
use std::path::{Path, PathBuf};

const HOUR: i64 = 3600 * TICKS_PER_SECOND;

fn limit(id: &str, name: &str, percent: f64) -> Limit {
    Limit {
        id: id.into(),
        name: name.into(),
        percent: percent.clamp(0.0, 100.0),
        reset: None,
        window_minutes: None,
        group: None,
        paused: false,
    }
}

fn finite(n: Option<&Node>) -> Option<f64> {
    number(n).filter(|v| v.is_finite())
}

// ---- 9.1 Where ----

/// The folders of 9.1 (the file patterns are the lister's).
#[derive(Clone, Debug, PartialEq)]
pub struct Folders {
    pub claude: PathBuf,
    pub codex: PathBuf,
    pub gemini: PathBuf,
    pub antigravity: PathBuf,
    pub copilot: PathBuf,
    pub pi: PathBuf,
}

/// 9.1: an environment variable that is empty counts as not set.
pub fn folders(env: &dyn Fn(&str) -> Option<String>, home: &Path) -> Folders {
    let var = |k: &str| env(k).filter(|v| !v.is_empty()).map(PathBuf::from);
    Folders {
        claude: var("CLAUDE_CONFIG_DIR").unwrap_or_else(|| home.join(".claude")),
        codex: var("CODEX_HOME").unwrap_or_else(|| home.join(".codex")),
        gemini: var("GEMINI_CLI_HOME")
            .unwrap_or_else(|| home.to_path_buf())
            .join(".gemini"),
        antigravity: home.join(".gemini"),
        copilot: var("COPILOT_HOME").unwrap_or_else(|| home.join(".copilot")),
        pi: var("PI_CODING_AGENT_SESSION_DIR").unwrap_or_else(|| {
            var("PI_CODING_AGENT_DIR")
                .unwrap_or_else(|| home.join(".pi").join("agent"))
                .join("sessions")
        }),
    }
}

/// 9.1: a Claude log of a subagent.
pub fn is_subagent_log(path: &str) -> bool {
    let p = path.to_ascii_lowercase();
    p.contains("\\subagents\\") || p.contains("/subagents/")
}

// ---- AI-003 estimate ----

/// The Claude estimate of AI-003.
#[derive(Clone, Debug, PartialEq)]
pub struct Estimate {
    /// Start of the open window (ticks); `None`: no open window (0 %, no reset).
    pub window_start: Option<i64>,
    pub tokens: i64,
    pub busiest: i64,
    /// One decimal, half to even, at most 100.
    pub percent: f64,
    pub reset: Option<i64>,
}

/// AI-003 over entries (time in ticks, tokens), one per message id.
pub fn claude_estimate(entries: &[(i64, i64)], now: i64) -> Estimate {
    let week = 7 * 24 * HOUR;
    let mut e: Vec<(i64, i64)> = entries
        .iter()
        .copied()
        .filter(|&(t, _)| t >= now - week)
        .collect();
    e.sort_by_key(|&(t, _)| t);
    let mut windows: Vec<(i64, i64)> = Vec::new(); // (start, tokens)
    for (t, n) in e {
        match windows.last_mut() {
            Some((s, sum)) if t < *s + 5 * HOUR => *sum = sum.saturating_add(n),
            _ => windows.push((t - t.rem_euclid(HOUR), n)),
        }
    }
    let busiest = windows.iter().map(|w| w.1).max().unwrap_or(0);
    let open = windows
        .iter()
        .find(|&&(s, _)| s <= now && now < s + 5 * HOUR);
    let tokens = open.map_or(0, |w| w.1);
    let percent = (tokens as f64 * 100.0 / busiest.max(2_000_000) as f64).min(100.0);
    Estimate {
        window_start: open.map(|w| w.0),
        tokens,
        busiest,
        percent: (percent * 10.0).round_ties_even() / 10.0,
        reset: open.map(|w| w.0 + 5 * HOUR),
    }
}

// ---- 9.10 Copilot ----

fn small_json_file(bytes: &[u8]) -> Option<Node> {
    if bytes.is_empty() || bytes.len() > 64 * 1024 {
        return None;
    }
    json::parse(bytes, json::Source::File).ok()
}

/// 9.10 sign-in: the token of `apps.json` or `hosts.json`, if any.
pub fn copilot_token(bytes: &[u8]) -> Option<String> {
    let root = small_json_file(bytes)?;
    let Value::Object(m) = &root.value else {
        return None;
    };
    m.iter().find_map(|(k, v)| {
        let k = k.as_deref().ok()?;
        if k != "github.com" && !k.starts_with("github.com:") {
            return None;
        }
        let t = text(member(v, "oauth_token"))?;
        ((20..=512).contains(&t.len())
            && t.bytes()
                .all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-'))
        .then(|| t.to_owned())
    })
}

/// 9.10 answer; an empty list is "No quotas reported for this plan".
pub fn copilot(body: &[u8]) -> Result<Vec<Limit>, Malformed> {
    let root = object_root(body)?;
    let reset = [
        "quota_reset_date_utc",
        "quota_reset_date",
        "limited_user_reset_date",
    ]
    .iter()
    .find_map(|k| text(member(&root, k)).and_then(time_text));
    let mut out = Vec::new();
    if let Some(snaps) = member(&root, "quota_snapshots") {
        for (id, name) in [
            ("premium_interactions", "Premium requests"),
            ("chat", "Chat"),
            ("completions", "Code completions"),
        ] {
            let Some(o) = member(snaps, id).filter(|o| is_object(Some(o))) else {
                continue;
            };
            if matches!(
                member(o, "unlimited").map(|n| &n.value),
                Some(Value::Bool(true))
            ) {
                continue;
            }
            let used = finite(member(o, "percent_remaining"))
                .map(|r| 100.0 - r)
                .or_else(|| {
                    let e = finite(member(o, "entitlement")).filter(|e| *e > 0.0)?;
                    Some((e - finite(member(o, "remaining"))?) * 100.0 / e)
                });
            if let Some(u) = used {
                out.push(limit(id, name, u));
            }
        }
    }
    if out.is_empty() {
        for (id, name) in [("chat", "Chat"), ("completions", "Code completions")] {
            let all = member(&root, "monthly_quotas").and_then(|m| finite(member(m, id)));
            let left = member(&root, "limited_user_quotas").and_then(|m| finite(member(m, id)));
            if let (Some(all), Some(left)) = (all.filter(|a| *a > 0.0), left) {
                out.push(limit(id, name, (all - left) * 100.0 / all));
            }
        }
    }
    for l in &mut out {
        l.reset = reset;
    }
    Ok(out)
}

// ---- 9.11 Cursor ----

/// What the stored value of `cursorAuth/accessToken` is (9.11 *Sealed value*).
#[derive(Clone, Debug, PartialEq)]
pub enum CursorStored {
    /// Not sealed: the value itself is the token text.
    Plain,
    /// Sealed: these bytes (`v10…`/`v11…`) go to `holm_crypto::cursor_open`.
    Sealed(Vec<u8>),
    /// "Couldn't open Cursor's stored sign-in".
    Unopenable,
}

/// 9.11: is the value sealed, and with which bytes.
pub fn cursor_stored(value: &str) -> CursorStored {
    let parts: Vec<&str> = value.trim().split(':').collect();
    if parts.len() != 3 || !parts[0].ends_with("-safe-storage") {
        return CursorStored::Plain;
    }
    match holm_base::base64::decode(parts[2]) {
        Some(b)
            if (19..=16_384).contains(&b.len())
                && (b.starts_with(b"v10") || b.starts_with(b"v11")) =>
        {
            CursorStored::Sealed(b)
        }
        _ => CursorStored::Unopenable,
    }
}

/// A Cursor token that passed the checks of 9.11.
#[derive(Clone, Debug, PartialEq)]
pub struct CursorToken {
    pub token: String,
    pub sub: Option<String>,
    /// Unix seconds.
    pub exp: Option<i64>,
}

impl CursorToken {
    /// The account id of request 2, from `sub`.
    pub fn account(&self) -> Option<String> {
        account_id(self.sub.as_deref()?.rsplit('|').next()?)
    }

    /// Expired within one minute.
    pub fn expired(&self, now_unix_ms: i64) -> bool {
        self.exp
            .is_some_and(|e| e.saturating_mul(1000) <= now_unix_ms.saturating_add(60_000))
    }
}

/// 9.11 account id (also for `authInfo.authId` of `cli-config.json`).
pub fn account_id(s: &str) -> Option<String> {
    let s = s.trim();
    ((1..=128).contains(&s.len())
        && s.bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-'))
    .then(|| s.to_owned())
}

/// 9.11: the opened (or plain) text as a token; `None` is "Not signed in to Cursor".
pub fn cursor_token(opened: &str) -> Option<CursorToken> {
    let mut t = opened.trim();
    if t.len() >= 2 && t.starts_with('"') && t.ends_with('"') {
        t = &t[1..t.len() - 1];
    }
    if !(20..=8192).contains(&t.len())
        || t.matches('.').count() != 2
        || !t
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_' | b'.'))
    {
        return None;
    }
    let payload = t
        .split('.')
        .nth(1)
        .and_then(holm_base::base64::decode_url)
        .and_then(|b| json::parse(&b, json::Source::Network).ok());
    let sub = payload
        .as_ref()
        .and_then(|p| text(member(p, "sub")))
        .map(str::to_owned);
    let exp = payload
        .as_ref()
        .and_then(|p| whole::<i64>(member(p, "exp")))
        .filter(|e| *e > 0)
        .map(|e| e.min(253_402_300_799));
    Some(CursorToken {
        token: t.to_owned(),
        sub,
        exp,
    })
}

fn cursor_time(n: Option<&Node>) -> Option<i64> {
    let n = n?;
    let ms = match &n.value {
        Value::Number => whole::<i64>(Some(n))?,
        Value::Text(Ok(s)) if !s.is_empty() && s.bytes().all(|c| c.is_ascii_digit()) => {
            s.parse().ok()?
        }
        Value::Text(Ok(s)) => return time_text(s),
        _ => return None,
    };
    (ms > 0 && ms < 253_402_300_799_999).then(|| UNIX_TICKS + ms * 10_000)
}

/// 9.11 window: end − start in minutes, whole days from a day on.
fn cursor_window(start: Option<i64>, end: Option<i64>) -> Option<u32> {
    let (s, e) = (start?, end?);
    if e <= s {
        return None;
    }
    let min = (e - s) as f64 / (60.0 * TICKS_PER_SECOND as f64);
    let w = if min >= 1440.0 {
        (min / 1440.0).round_ties_even() * 1440.0
    } else {
        min.round_ties_even()
    };
    (w >= 1.0 && w <= u32::MAX as f64).then_some(w as u32)
}

/// 9.11 answers: `summary` false for request 1 (`GetCurrentPeriodUsage`), true for 2 (`usage-summary`).
pub fn cursor(body: &[u8], summary: bool) -> Result<Vec<Limit>, Malformed> {
    let root = object_root(body)?;
    let end = cursor_time(member(&root, "billingCycleEnd"));
    let window = cursor_window(cursor_time(member(&root, "billingCycleStart")), end);
    let individual = member(&root, "individualUsage");
    let plan = if summary {
        individual.and_then(|i| member(i, "plan"))
    } else {
        member(&root, "planUsage")
    }
    .filter(|p| is_object(Some(p)));
    let mut out = Vec::new();
    if let Some(p) = plan {
        let auto = finite(member(p, "autoPercentUsed"));
        let api = finite(member(p, "apiPercentUsed"));
        let total = finite(member(p, "totalPercentUsed")).or(match (auto, api) {
            (Some(a), Some(b)) => Some(a.max(b)),
            (a, b) => a.or(b),
        });
        if let Some(t) = total {
            let mut l = limit("included", "Included usage", t);
            l.paused = matches!(
                member(p, "enabled").map(|n| &n.value),
                Some(Value::Bool(false))
            );
            out.push(l);
            if let (Some(a), Some(b)) = (auto, api) {
                for (id, name, v) in [("auto", "Auto and Composer", a), ("api", "API models", b)] {
                    let mut l = limit(id, name, v);
                    l.group = Some("By model".into());
                    out.push(l);
                }
            }
        }
    }
    if summary && out.is_empty() {
        let overall = individual.and_then(|i| member(i, "overall"));
        let lim = overall
            .and_then(|o| finite(member(o, "limit")))
            .filter(|l| *l > 0.0);
        if let (Some(lim), Some(used)) = (lim, overall.and_then(|o| finite(member(o, "used")))) {
            out.push(limit("included", "Included usage", used * 100.0 / lim));
        }
    }
    for l in &mut out {
        l.reset = end;
        l.window_minutes = window;
    }
    Ok(out)
}

// ---- 9.12 and 9.13 Antigravity ----

/// 9.12 report of the desktop app (`agy` false) or 9.13 output of `agy` (`agy` true).
pub fn antigravity(body: &[u8], agy: bool) -> Result<Vec<Limit>, Malformed> {
    let root = object_root(body)?;
    let report = if agy {
        member(&root, "command")
            .and_then(|c| member(c, "data"))
            .ok_or(Malformed)?
    } else {
        member(&root, "response")
            .filter(|r| is_object(Some(r)))
            .unwrap_or(&root)
    };
    let (f_name, f_frac, f_id, f_reset) = if agy {
        ("name", "remaining_fraction", "id", "reset_time")
    } else {
        ("displayName", "remainingFraction", "bucketId", "resetTime")
    };
    let mut seen: Vec<String> = Vec::new();
    let mut out = Vec::new();
    let Some(Value::List(groups)) = member(report, "groups").map(|g| &g.value) else {
        return Ok(out);
    };
    for g in groups {
        let Some(Value::List(buckets)) = member(g, "buckets").map(|b| &b.value) else {
            continue;
        };
        for b in buckets {
            let Some(frac) = finite(member(b, f_frac)).filter(|f| (0.0..=1.0).contains(f)) else {
                continue;
            };
            let Some(id) = text(member(b, f_id)).filter(|i| !i.is_empty()) else {
                continue;
            };
            if seen.iter().any(|s| s == id) {
                continue;
            }
            seen.push(id.to_owned());
            let group = match id {
                "gemini-weekly" | "gemini-5h" => Some("Gemini Models".to_owned()),
                "3p-weekly" | "3p-5h" => Some("Claude and GPT models".to_owned()),
                _ => text(member(g, f_name)).map(str::to_owned),
            };
            let window = match text(member(b, "window")) {
                Some("weekly") => Some(10080),
                Some("five_hour" | "five-hour" | "5h") => Some(300),
                _ if id.ends_with("-weekly") => Some(10080),
                _ if id.ends_with("-5h") => Some(300),
                _ => None,
            };
            let name = match window {
                Some(10080) => "Weekly limit".to_owned(),
                Some(300) => "5-hour limit".to_owned(),
                _ => text(member(b, f_name))
                    .map_or_else(|| capital(&window_name(window)), str::to_owned),
            };
            out.push(Limit {
                id: id.to_owned(),
                name,
                percent: 100.0 * (1.0 - frac),
                reset: text(member(b, f_reset)).and_then(time_text),
                window_minutes: window,
                group,
                paused: matches!(
                    member(b, "disabled").map(|n| &n.value),
                    Some(Value::Bool(true))
                ),
            });
        }
    }
    Ok(out)
}

fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next()
        .map(|f| f.to_uppercase().chain(c).collect())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(s: &str) -> i64 {
        time_text(s).unwrap()
    }

    #[test]
    fn ai1_estimate() {
        let day = "2026-12-27T";
        let e = [
            (t(&format!("{day}09:20:00Z")), 100 + 20 + 30),
            (t(&format!("{day}10:00:00Z")), 300),
            (t(&format!("{day}16:30:00Z")), 1000),
        ];
        let got = claude_estimate(&e, t(&format!("{day}11:00:00Z")));
        assert_eq!(got.window_start, Some(t(&format!("{day}09:00:00Z"))));
        assert_eq!((got.tokens, got.busiest), (450, 1000));
        assert_eq!(got.reset, Some(t(&format!("{day}14:00:00Z"))));
        assert_eq!(got.percent, 0.0);
        // No open window; older than 7 days left out.
        let q = claude_estimate(
            &[(t("2026-12-01T00:00:00Z"), 5)],
            t(&format!("{day}11:00:00Z")),
        );
        assert_eq!((q.window_start, q.busiest, q.percent), (None, 0, 0.0));
        // Cap and rounding.
        let big = claude_estimate(
            &[(t(&format!("{day}10:00:00Z")), 5_000_000)],
            t(&format!("{day}11:00:00Z")),
        );
        assert_eq!(big.percent, 100.0);
        let half = claude_estimate(
            &[(t(&format!("{day}10:00:00Z")), 1_001)],
            t(&format!("{day}11:00:00Z")),
        );
        assert_eq!(half.percent, 0.1);
    }

    #[test]
    fn ai8_ai9_ai10_copilot() {
        let a = copilot(br#"{"quota_reset_date_utc":"2027-01-01T00:00:00Z","quota_snapshots":{"premium_interactions":{"percent_remaining":62.5,"unlimited":false},"chat":{"unlimited":true},"completions":{"entitlement":2000,"remaining":500}}}"#).unwrap();
        let got: Vec<(&str, f64)> = a.iter().map(|l| (l.name.as_str(), l.percent)).collect();
        assert_eq!(
            got,
            [("Premium requests", 37.5), ("Code completions", 75.0)]
        );
        assert!(
            a.iter()
                .all(|l| l.reset == Some(t("2027-01-01T00:00:00Z")) && l.window_minutes.is_none())
        );
        let b = copilot(br#"{"limited_user_reset_date":"2027-01-15","monthly_quotas":{"chat":50,"completions":2000},"limited_user_quotas":{"chat":40,"completions":1990}}"#).unwrap();
        let got: Vec<(&str, f64)> = b.iter().map(|l| (l.name.as_str(), l.percent)).collect();
        assert_eq!(got, [("Chat", 20.0), ("Code completions", 0.5)]);
        assert_eq!(b[0].reset, Some(t("2027-01-15T00:00:00Z")));
        assert_eq!(copilot(b"{}").unwrap(), []);
        assert_eq!(copilot(b"[]"), Err(Malformed));
        assert_eq!(
            copilot_token(br#"{"github.com:Iv1.b507a08c87ecfe98":{"user":"u","oauth_token":"ghu_aaaaaaaaaaaaaaaaaaaaaaaa"}}"#).as_deref(),
            Some("ghu_aaaaaaaaaaaaaaaaaaaaaaaa")
        );
        assert_eq!(
            copilot_token(br#"{"gitlab.com":{"oauth_token":"ghu_aaaaaaaaaaaaaaaaaaaaaaaa"}}"#),
            None
        );
        assert_eq!(
            copilot_token(br#"{"github.com":{"oauth_token":"short"}}"#),
            None
        );
        assert_eq!(
            copilot_token(br#"{"github.com":{"oauth_token":"ghu_aaaaaaaaaaaaaaaaaaaa aaaa"}}"#),
            None
        );
        assert_eq!(copilot_token(b""), None);
    }

    #[test]
    fn ai11_ai12_cursor_answers() {
        let a = cursor(br#"{"billingCycleStart":"1766793600000","billingCycleEnd":"1769472000000","planUsage":{"totalPercentUsed":37.25,"autoPercentUsed":20,"apiPercentUsed":55,"enabled":false}}"#, false).unwrap();
        let got: Vec<(&str, f64, bool, Option<&str>)> = a
            .iter()
            .map(|l| (l.name.as_str(), l.percent, l.paused, l.group.as_deref()))
            .collect();
        assert_eq!(
            got,
            [
                ("Included usage", 37.25, true, None),
                ("Auto and Composer", 20.0, false, Some("By model")),
                ("API models", 55.0, false, Some("By model"))
            ]
        );
        assert!(a.iter().all(|l| l.window_minutes == Some(44640)
            && l.reset == Some(UNIX_TICKS + 1_769_472_000_000 * 10_000)));
        let b = cursor(br#"{"billingCycleStart":"2026-12-01T00:00:00Z","billingCycleEnd":"2027-01-01T00:00:00Z","individualUsage":{"overall":{"used":150,"limit":500}}}"#, true).unwrap();
        assert_eq!(
            (
                b.len(),
                b[0].name.as_str(),
                b[0].percent,
                b[0].window_minutes
            ),
            (1, "Included usage", 30.0, Some(44640))
        );
        // Request 1 never reads the summary's `overall`; an end before the start has no window.
        assert_eq!(
            cursor(
                br#"{"individualUsage":{"overall":{"used":1,"limit":2}}}"#,
                false
            )
            .unwrap(),
            []
        );
        let c = cursor(
            br#"{"billingCycleStart":2,"billingCycleEnd":1,"planUsage":{"apiPercentUsed":150}}"#,
            false,
        )
        .unwrap();
        assert_eq!(
            (c.len(), c[0].percent, c[0].window_minutes),
            (1, 100.0, None)
        );
    }

    #[test]
    fn ai13_cursor_token() {
        let tok = cursor_token("\"eyJhbGciOiJub25lIn0.eyJzdWIiOiJhdXRoMHx1c2VyXzAxQUJDIiwiZXhwIjoxNzk4NzYxNjAwfQ.c2ln\"").unwrap();
        assert_eq!(tok.sub.as_deref(), Some("auth0|user_01ABC"));
        assert_eq!(tok.account().as_deref(), Some("user_01ABC"));
        assert_eq!(tok.exp, Some(1_798_761_600));
        assert!(!tok.expired(1_798_761_600_000 - 61_000));
        assert!(tok.expired(1_798_761_600_000 - 60_000));
        // AI14's opened text: no JSON payload, no refusal, no expiry.
        let plain = cursor_token("aaaaaaaaaa.bbbbbbbbbb.cccccccccc").unwrap();
        assert_eq!((plain.sub, plain.exp), (None, None));
        assert_eq!(cursor_token("a.b.c"), None);
        assert_eq!(cursor_token("aaaaaaaaaa.bbbbbbbbbb.cccc.cccccc"), None);
        assert_eq!(cursor_token("aaaaaaaaaa.bbbbbbbbbb.ccccc ccccc"), None);
        assert_eq!(account_id(" x|y "), None);
    }

    #[test]
    fn ai14_cursor_stored_shape() {
        let CursorStored::Sealed(b) = cursor_stored(
            "cursor-safe-storage:v1:djEwZwZsRBKU9vYxvdKI48S74MNgmQEiv/7GL8cWL+J1zWI0O+IdP9cXzyw4pu0cl2Vr",
        ) else {
            panic!("sealed")
        };
        assert!(b.starts_with(b"v10"));
        assert_eq!(cursor_stored("eyJ.a.b"), CursorStored::Plain);
        assert_eq!(
            cursor_stored("x-safe-storage:v1:dGVzdA=="),
            CursorStored::Unopenable
        );
    }

    #[test]
    fn ai15_ai16_antigravity() {
        let a = antigravity(br#"{"response":{"groups":[{"displayName":"G","buckets":[{"bucketId":"gemini-weekly","remainingFraction":0.92,"resetTime":"2027-01-01T00:00:00Z"},{"bucketId":"gemini-5h","remainingFraction":0.77},{"bucketId":"3p-weekly","remainingFraction":0.5,"disabled":true},{"bucketId":"3p-5h","remainingFraction":0},{"bucketId":"3p-5h","remainingFraction":0.1},{"bucketId":"x","remainingFraction":1.5}]}]}}"#, false).unwrap();
        let got: Vec<(&str, &str, f64, bool)> = a
            .iter()
            .map(|l| {
                (
                    l.group.as_deref().unwrap(),
                    l.name.as_str(),
                    l.percent,
                    l.paused,
                )
            })
            .collect();
        assert_eq!(
            got,
            [
                ("Gemini Models", "Weekly limit", 100.0 * (1.0 - 0.92), false),
                ("Gemini Models", "5-hour limit", 100.0 * (1.0 - 0.77), false),
                ("Claude and GPT models", "Weekly limit", 50.0, true),
                ("Claude and GPT models", "5-hour limit", 100.0, false)
            ]
        );
        assert_eq!(format!("{}", a[0].percent), "7.9999999999999964");
        assert_eq!(a[0].reset, Some(t("2027-01-01T00:00:00Z")));
        let b = antigravity(br#"{"command":{"data":{"groups":[{"name":"Gem","buckets":[{"id":"g1","name":"Daily","window":"weekly","remaining_fraction":0.25,"reset_time":"2027-01-01T00:00:00Z"}]}]}}}"#, true).unwrap();
        assert_eq!(
            (
                b[0].group.as_deref(),
                b[0].name.as_str(),
                b[0].percent,
                b[0].window_minutes
            ),
            (Some("Gem"), "Weekly limit", 75.0, Some(10080))
        );
        let c = antigravity(
            br#"{"groups":[{"buckets":[{"bucketId":"q","remainingFraction":1}]}]}"#,
            false,
        )
        .unwrap();
        assert_eq!(
            (c[0].group.clone(), c[0].name.as_str()),
            (None, "Reported limit")
        );
    }

    #[test]
    fn where_9_1() {
        let home = Path::new("/h");
        let env = |k: &str| match k {
            "CODEX_HOME" => Some(String::new()),
            "PI_CODING_AGENT_DIR" => Some("/p".into()),
            "COPILOT_HOME" => Some("/c".into()),
            _ => None,
        };
        let f = folders(&env, home);
        assert_eq!(f.claude, home.join(".claude"));
        assert_eq!(f.codex, home.join(".codex"));
        assert_eq!(f.gemini, home.join(".gemini"));
        assert_eq!(f.copilot, PathBuf::from("/c"));
        assert_eq!(f.pi, PathBuf::from("/p").join("sessions"));
        assert!(is_subagent_log("C:\\x\\SubAgents\\a.jsonl"));
        assert!(!is_subagent_log("/x/subagentsx/a.jsonl"));
    }
}

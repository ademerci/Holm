use std::fs;
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use jiff::{SignedDuration, Timestamp};
use serde_json::Value;

use crate::bounded_io::BoundedIo;
use crate::ensure_rustls_provider;
use crate::security::{SafeDnsResolver, SecurityGuards};
use crate::system::ai_usage::AiUsageLimit;

#[derive(Debug, Clone, PartialEq, Eq)]
struct Credential {
    token: String,
    expires_at: Option<Timestamp>,
}

impl Credential {
    fn expired(&self, now_utc: Timestamp) -> bool {
        self.expires_at
            .is_some_and(|at| at <= now_utc + SignedDuration::from_mins(1))
    }
}

/// Fetches Claude Code's OAuth usage limits with 5-minute rate-limiting floor,
/// expired-token suppression, 401 single-retry, and 429 exponential backoff.
pub struct ClaudeLimits {
    pub const_endpoint: String,
    dir: PathBuf,
    last_attempt: Option<Timestamp>,
    wait_until: Option<Timestamp>,
    rate_limited: u32,
    client: reqwest::Client,
    pub limits: Vec<AiUsageLimit>,
    pub fetched_at: Option<Timestamp>,
    pub problem: Option<String>,
}

impl ClaudeLimits {
    pub const ENDPOINT: &'static str = "https://api.anthropic.com/api/oauth/usage";
    pub const FLOOR: SignedDuration = SignedDuration::from_mins(5);
    pub const MAX_BACKOFF: SignedDuration = SignedDuration::from_mins(15);
    const CREDENTIAL_NAMES: &[&'static str] = &[".credentials.json", "credentials.json"];
    const MAX_RESPONSE_BYTES: usize = 256 * 1024;
    const MAX_CREDENTIAL_BYTES: u64 = 64 * 1024;

    pub fn new(claude_dir: impl AsRef<Path>) -> Self {
        Self {
            const_endpoint: Self::ENDPOINT.to_string(),
            dir: claude_dir.as_ref().to_path_buf(),
            last_attempt: None,
            wait_until: None,
            rate_limited: 0,
            client: Self::build_client(false),
            limits: Vec::new(),
            fetched_at: None,
            problem: None,
        }
    }

    /// For tests: another endpoint. A loopback address is accepted only for one given here.
    pub fn with_endpoint(mut self, endpoint: impl Into<String>) -> Self {
        self.const_endpoint = endpoint.into();
        self.client =
            Self::build_client(SecurityGuards::is_loopback_literal_url(&self.const_endpoint));
        self
    }

    pub fn is_stale(&self, now_utc: Timestamp) -> bool {
        match self.fetched_at {
            None => true,
            Some(at) => at.duration_until(now_utc) > Self::FLOOR + Self::FLOOR,
        }
    }

    fn build_client(allow_loopback: bool) -> reqwest::Client {
        ensure_rustls_provider();
        reqwest::Client::builder()
            .timeout(Duration::from_secs(15))
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(Duration::from_secs(15))
            .pool_idle_timeout(Duration::from_secs(120))
            .dns_resolver(Arc::new(SafeDnsResolver::with_loopback_allowed(allow_loopback)))
            .user_agent(format!("Holm/{}", crate::CRATE_VERSION))
            .build()
            .expect("reqwest claude limits client")
    }

    pub async fn refresh_async(&mut self, now_utc: Timestamp) {
        if let Some(last) = self.last_attempt
            && last.duration_until(now_utc) < Self::FLOOR
        {
            return;
        }
        if self.wait_until.is_some_and(|w| now_utc < w) {
            return;
        }
        self.last_attempt = Some(now_utc);

        let Some(cred) = self.read_credential() else {
            self.problem = Some("Not signed in to Claude Code".to_string());
            return;
        };
        if cred.expired(now_utc) {
            self.problem = Some("Sign-in expired · run claude once to renew it".to_string());
            return;
        }

        let (mut status, mut body, mut retry_after) = self.get_async(&cred.token).await;
        if status == Some(401)
            && let Some(again) = self.read_credential()
            && again.token != cred.token
            && !again.expired(now_utc)
        {
            (status, body, retry_after) = self.get_async(&again.token).await;
        }

        match status {
            Some(200) => {
                if let Some(raw) = body
                    && let Ok(doc) = serde_json::from_str::<Value>(&raw)
                {
                    self.limits = Self::parse(&doc);
                    self.fetched_at = Some(now_utc);
                    self.problem = None;
                    self.rate_limited = 0;
                }
            }
            Some(401) => {
                self.problem = Some("Sign-in no longer valid · run claude once".to_string());
            }
            Some(429) => {
                let exp_secs = (60.0 * 2f64.powi(self.rate_limited as i32))
                    .min(Self::MAX_BACKOFF.as_secs() as f64) as i64;
                self.rate_limited = self.rate_limited.saturating_add(1);
                let mut backoff = SignedDuration::from_secs(exp_secs);
                if let Some(ra) = retry_after
                    && ra > backoff
                {
                    backoff = ra;
                }
                self.wait_until = Some(now_utc + backoff);
                self.problem = Some("Asked too often · trying again later".to_string());
            }
            Some(code) => {
                self.problem = Some(format!("Claude answered {code}"));
            }
            None => {
                self.problem = Some("Offline".to_string());
            }
        }
    }

    async fn get_async(&self, token: &str) -> (Option<u16>, Option<String>, Option<SignedDuration>) {
        let resp = self
            .client
            .get(&self.const_endpoint)
            .bearer_auth(token)
            .header("anthropic-beta", "oauth-2025-04-20")
            .send()
            .await;
        let Ok(resp) = resp else {
            return (None, None, None);
        };
        let status = resp.status().as_u16();
        let retry_after = resp
            .headers()
            .get("retry-after")
            .and_then(|v| v.to_str().ok())
            .and_then(|s| s.trim().parse::<i64>().ok())
            .map(SignedDuration::from_secs);
        let body = if resp.status().is_success() {
            BoundedIo::read_response_string_async(resp, Self::MAX_RESPONSE_BYTES)
                .await
                .ok()
        } else {
            None
        };
        (Some(status), body, retry_after)
    }

    fn read_credential(&self) -> Option<Credential> {
        for name in Self::CREDENTIAL_NAMES {
            let path = self.dir.join(name);
            if SecurityGuards::is_link(&path) {
                continue;
            }
            let Ok(meta) = fs::metadata(&path) else {
                continue;
            };
            if meta.is_dir() || meta.len() == 0 || meta.len() > Self::MAX_CREDENTIAL_BYTES {
                continue;
            }
            let mut raw = Vec::new();
            let Ok(file) = fs::File::open(&path) else {
                continue;
            };
            // One byte over the cap is enough to see that the file grew meanwhile.
            if file.take(Self::MAX_CREDENTIAL_BYTES + 1).read_to_end(&mut raw).is_err()
                || raw.is_empty()
                || raw.len() as u64 > Self::MAX_CREDENTIAL_BYTES
            {
                continue;
            }
            let Ok(doc) = serde_json::from_slice::<Value>(&raw) else {
                continue;
            };
            let oauth = doc.get("claudeAiOauth").unwrap_or(&doc);
            let Some(token) = oauth.get("accessToken").and_then(|v| v.as_str()) else {
                continue;
            };
            if token.trim().is_empty() {
                continue;
            }
            let expires_at = oauth
                .get("expiresAt")
                .and_then(|v| v.as_f64())
                .filter(|ms| ms.is_finite())
                .and_then(|ms| Timestamp::from_millisecond(ms.round() as i64).ok());
            return Some(Credential {
                token: token.to_string(),
                expires_at,
            });
        }
        None
    }

    /// Parses OAuth usage JSON into limits ordered with `session`/`five_hour` first,
    /// avoiding duplicate twins.
    pub fn parse(root: &Value) -> Vec<AiUsageLimit> {
        let mut found: Vec<(String, AiUsageLimit)> = Vec::new();
        if let Some(list) = root.get("limits").and_then(|v| v.as_array()) {
            for item in list {
                let Some(kind) = item.get("kind").and_then(|v| v.as_str()) else {
                    continue;
                };
                let Some(percent) = item.get("percent").and_then(|v| v.as_f64()) else {
                    continue;
                };
                if !percent.is_finite() {
                    continue;
                }
                let Some(reset) = parse_reset(item) else {
                    continue;
                };
                let limit =
                    AiUsageLimit::new(percent.clamp(0.0, 100.0), minutes_for(kind), Some(reset))
                        .with_label(label_for(kind));
                found.push((kind.to_string(), limit));
            }
        }

        let extras: &[(&str, &str, &[&str])] = &[
            ("five_hour", "session", &["session", "five_hour"]),
            (
                "seven_day",
                "seven_day",
                &["seven_day", "weekly_all", "weekly"],
            ),
        ];
        for &(field, id, aliases) in extras {
            let Some(w) = root.get(field).filter(|v| v.is_object()) else {
                continue;
            };
            let Some(used_raw) = w.get("utilization").and_then(|v| v.as_f64()) else {
                continue;
            };
            if !used_raw.is_finite() {
                continue;
            }
            let reset = parse_reset(w);
            let label = label_for(id);
            let used = used_raw.clamp(0.0, 100.0);
            let twin = found.iter().any(|(existing_id, existing_lim)| {
                aliases.contains(&existing_id.as_str())
                    || existing_lim.label.as_deref() == Some(label.as_str())
                    || (reset.is_some()
                        && existing_lim.resets_at.is_some_and(|r| {
                            (r.duration_until(reset.unwrap()).as_secs_f64()).abs() < 1.0
                                && (existing_lim.used_percent - used).abs() < 0.5
                        }))
            });
            if !twin {
                found.push((
                    id.to_string(),
                    AiUsageLimit::new(used, minutes_for(id), reset).with_label(label),
                ));
            }
        }

        found.sort_by_key(|(id, _)| {
            if id == "session" || id == "five_hour" {
                0u8
            } else {
                1u8
            }
        });
        found.into_iter().map(|(_, lim)| lim).collect()
    }
}

fn label_for(kind: &str) -> String {
    match kind {
        "session" | "five_hour" => "Current session".to_string(),
        "seven_day" | "weekly_all" | "weekly" => "Weekly · all models".to_string(),
        "seven_day_opus" | "weekly_opus" => "Weekly · Opus".to_string(),
        "weekly_scoped" => "Weekly · model-scoped".to_string(),
        other => title_case(&other.replace('_', " ")),
    }
}

fn title_case(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut new_word = true;
    for ch in text.chars() {
        if ch.is_whitespace() {
            new_word = true;
            out.push(ch);
        } else if new_word {
            for up in ch.to_uppercase() {
                out.push(up);
            }
            new_word = false;
        } else {
            for lo in ch.to_lowercase() {
                out.push(lo);
            }
        }
    }
    out
}

fn minutes_for(kind: &str) -> Option<i32> {
    if kind == "session" || kind == "five_hour" {
        Some(300)
    } else if kind.starts_with("weekly") || kind.starts_with("seven_day") {
        Some(10080)
    } else {
        None
    }
}

fn parse_reset(e: &Value) -> Option<Timestamp> {
    e.get("resets_at")?
        .as_str()?
        .parse::<Timestamp>()
        .ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    #[test]
    fn parses_limits_dedups_twins_and_orders_session_first() {
        let json: Value = serde_json::from_str(
            r#"{
                "limits": [
                    { "kind": "weekly_opus", "percent": 18.5, "resets_at": "2026-11-20T00:00:00Z" },
                    { "kind": "five_hour", "percent": 42.0, "resets_at": "2026-11-15T15:00:00Z" }
                ],
                "five_hour": { "utilization": 42.0, "resets_at": "2026-11-15T15:00:00Z" },
                "seven_day": { "utilization": 64.2, "resets_at": "2026-11-21T00:00:00Z" }
            }"#,
        )
        .unwrap();
        let limits = ClaudeLimits::parse(&json);
        assert_eq!(limits.len(), 3);
        assert_eq!(limits[0].label.as_deref(), Some("Current session"));
        assert_eq!(limits[0].used_percent, 42.0);
        assert_eq!(limits[0].window_minutes, Some(300));
        assert_eq!(limits[1].label.as_deref(), Some("Weekly · Opus"));
        assert_eq!(limits[2].label.as_deref(), Some("Weekly · all models"));
        assert_eq!(limits[2].window_minutes, Some(10080));
    }

    #[tokio::test]
    async fn expired_token_401_retry_and_429_backoff() {
        let dir = std::env::temp_dir().join(format!(
            "holm-claude-lim-{}-{}",
            std::process::id(),
            rand::random::<u64>()
        ));
        fs::create_dir_all(&dir).unwrap();
        let now: Timestamp = "2026-11-15T12:00:00Z".parse().unwrap();

        // Expired token must not hit endpoint
        let expired_ms = (now + SignedDuration::from_secs(30)).as_millisecond();
        fs::write(
            dir.join(".credentials.json"),
            format!(r#"{{"claudeAiOauth":{{"accessToken":"tok-old","expiresAt":{expired_ms}}}}}"#),
        )
        .unwrap();

        let mut cl = ClaudeLimits::new(&dir).with_endpoint("http://127.0.0.1:9/unused");
        cl.refresh_async(now).await;
        assert_eq!(
            cl.problem.as_deref(),
            Some("Sign-in expired · run claude once to renew it")
        );
        assert!(cl.is_stale(now));

        // Start loopback mock server: first 429, then 200 after backoff
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let dir_clone = dir.clone();
        let valid_ms = (now + SignedDuration::from_hours(1)).as_millisecond();
        fs::write(
            dir.join(".credentials.json"),
            format!(r#"{{"claudeAiOauth":{{"accessToken":"tok-1","expiresAt":{valid_ms}}}}}"#),
        )
        .unwrap();

        let server = tokio::spawn(async move {
            // Req 1: 429 with Retry-After: 90
            let (mut s1, _) = listener.accept().await.unwrap();
            let mut buf = [0u8; 2048];
            let _ = s1.read(&mut buf).await;
            s1.write_all(
                b"HTTP/1.1 429 Too Many Requests\r\nRetry-After: 90\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
            )
            .await
            .unwrap();
            let _ = s1.shutdown().await;
            drop(s1);

            // Req 2: 401 -> client reloads credential -> Req 3: 200
            let (mut s2, _) = listener.accept().await.unwrap();
            let _ = s2.read(&mut buf).await;
            fs::write(
                dir_clone.join(".credentials.json"),
                format!(r#"{{"claudeAiOauth":{{"accessToken":"tok-2","expiresAt":{valid_ms}}}}}"#),
            )
            .unwrap();
            s2.write_all(b"HTTP/1.1 401 Unauthorized\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                .await
                .unwrap();
            let _ = s2.shutdown().await;
            drop(s2);

            let (mut s3, _) = listener.accept().await.unwrap();
            let n = s3.read(&mut buf).await.unwrap();
            let req_text = String::from_utf8_lossy(&buf[..n]);
            assert!(req_text.contains("Bearer tok-2"));
            let body = r#"{"five_hour":{"utilization":25.0,"resets_at":"2026-11-15T15:00:00Z"}}"#;
            s3.write_all(
                format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                )
                .as_bytes(),
            )
            .await
            .unwrap();
            let _ = s3.shutdown().await;
        });

        let mut cl2 = ClaudeLimits::new(&dir)
            .with_endpoint(format!("http://127.0.0.1:{port}/api/oauth/usage"));
        cl2.refresh_async(now).await;
        assert_eq!(
            cl2.problem.as_deref(),
            Some("Asked too often · trying again later")
        );

        // Floor blocks immediate retry; backoff blocks at +6m (since 5m floor passed, wait_until is +90s? wait: 429 was 60*2^0 = 60s, Retry-After 90s -> +90s)
        // After +6m, both floor (5m) and backoff (90s) have elapsed -> triggers Req 2 (401) -> Req 3 (200)
        let t2 = now + SignedDuration::from_mins(6);
        cl2.refresh_async(t2).await;
        assert_eq!(cl2.problem, None);
        assert_eq!(cl2.limits.len(), 1);
        assert_eq!(cl2.limits[0].used_percent, 25.0);
        assert!(!cl2.is_stale(t2));

        server.await.unwrap();
        let _ = fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn unchanged_401_429_exponential_backoff_500_and_offline() {
        let dir = std::env::temp_dir().join(format!(
            "holm-claude-err-{}-{}",
            std::process::id(),
            rand::random::<u64>()
        ));
        fs::create_dir_all(&dir).unwrap();
        let now: Timestamp = "2026-11-15T12:00:00Z".parse().unwrap();
        let valid_ms = (now + SignedDuration::from_hours(2)).as_millisecond();
        fs::write(
            dir.join(".credentials.json"),
            format!(r#"{{"claudeAiOauth":{{"accessToken":"tok-same","expiresAt":{valid_ms}}}}}"#),
        )
        .unwrap();

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = tokio::spawn(async move {
            let mut buf = [0u8; 2048];
            // 1. 401 with unchanged credential
            let (mut s1, _) = listener.accept().await.unwrap();
            let _ = s1.read(&mut buf).await;
            s1.write_all(b"HTTP/1.1 401 Unauthorized\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                .await
                .unwrap();
            let _ = s1.shutdown().await;
            drop(s1);

            // 2. 429 without Retry-After -> 60s
            let (mut s2, _) = listener.accept().await.unwrap();
            let _ = s2.read(&mut buf).await;
            s2.write_all(b"HTTP/1.1 429 Too Many Requests\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                .await
                .unwrap();
            let _ = s2.shutdown().await;
            drop(s2);

            // 3. 429 without Retry-After -> 120s
            let (mut s3, _) = listener.accept().await.unwrap();
            let _ = s3.read(&mut buf).await;
            s3.write_all(b"HTTP/1.1 429 Too Many Requests\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                .await
                .unwrap();
            let _ = s3.shutdown().await;
            drop(s3);

            // 4. 500 Internal Server Error
            let (mut s4, _) = listener.accept().await.unwrap();
            let _ = s4.read(&mut buf).await;
            s4.write_all(b"HTTP/1.1 500 Internal Server Error\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                .await
                .unwrap();
            let _ = s4.shutdown().await;
        });

        let endpoint = format!("http://127.0.0.1:{port}/api/oauth/usage");
        let mut cl = ClaudeLimits::new(&dir).with_endpoint(&endpoint);

        // 401 when credential did not change -> Sign-in no longer valid (no second HTTP call)
        cl.refresh_async(now).await;
        assert_eq!(
            cl.problem.as_deref(),
            Some("Sign-in no longer valid · run claude once")
        );

        // 429 #1 without Retry-After -> 60s backoff
        let t1 = now + SignedDuration::from_mins(5);
        cl.refresh_async(t1).await;
        assert_eq!(
            cl.problem.as_deref(),
            Some("Asked too often · trying again later")
        );
        assert_eq!(cl.rate_limited, 1);
        assert_eq!(cl.wait_until, Some(t1 + SignedDuration::from_secs(60)));

        // 429 #2 without Retry-After -> 120s backoff (doubled)
        let t2 = t1 + SignedDuration::from_mins(5);
        cl.refresh_async(t2).await;
        assert_eq!(cl.rate_limited, 2);
        assert_eq!(cl.wait_until, Some(t2 + SignedDuration::from_secs(120)));

        // 500 -> "Claude answered 500"
        let t3 = t2 + SignedDuration::from_mins(5);
        cl.refresh_async(t3).await;
        assert_eq!(cl.problem.as_deref(), Some("Claude answered 500"));

        server.await.unwrap();

        // Offline (closed port) -> "Offline"
        let mut cl_offline = ClaudeLimits::new(&dir).with_endpoint(&endpoint);
        cl_offline.refresh_async(now).await;
        assert_eq!(cl_offline.problem.as_deref(), Some("Offline"));

        let _ = fs::remove_dir_all(&dir);
    }
}

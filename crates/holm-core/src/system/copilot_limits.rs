//! GitHub Copilot's monthly quotas (premium requests, and chat and completions on the free plan),
//! as the editors show them (`Holm.Core/CopilotLimits.cs`). The GitHub sign-in comes from the file
//! the Copilot editor plugins keep; it is only read, and only sent to api.github.com. At most one
//! request every five minutes.

use std::path::{Path, PathBuf};

use jiff::Timestamp;
use serde_json::Value;

use crate::system::ai_usage::AiUsageLimit;
use crate::system::electron_safe_storage::read_small_json;
use crate::system::limits_request::{self, Pace, iso_time, num};

const ENDPOINT: &str = "https://api.github.com/copilot_internal/user";

pub struct CopilotLimits {
    dir: PathBuf,
    client: reqwest::Client,
    pace: Pace,
    pub limits: Vec<AiUsageLimit>,
    pub fetched_at: Option<Timestamp>,
    pub problem: Option<String>,
}

impl CopilotLimits {
    /// `dir` is the `github-copilot` folder the editor plugins write.
    pub fn new(dir: PathBuf) -> Self {
        Self {
            dir,
            client: limits_request::client(),
            pace: Pace::default(),
            limits: Vec::new(),
            fetched_at: None,
            problem: None,
        }
    }

    pub fn default_directory(home: &Path, local_app_data: &Path) -> PathBuf {
        limits_request::config_root(home, local_app_data).join("github-copilot")
    }

    pub fn is_stale(&self, now_utc: Timestamp) -> bool {
        limits_request::is_stale(self.fetched_at, &self.limits, now_utc)
    }

    pub async fn refresh_async(&mut self, now_utc: Timestamp) {
        if !self.pace.start(now_utc) {
            return;
        }
        let Some(token) = self.read_token() else {
            self.problem = None; // no editor plugin signed in: nothing to show
            return;
        };
        let reply = limits_request::send(
            self.client
                .get(ENDPOINT)
                .header("Accept", "application/json")
                .header("Authorization", format!("token {token}"))
                .header("X-GitHub-Api-Version", "2025-04-01"),
        )
        .await;

        let limits = match (reply.status, reply.body.as_deref()) {
            (Some(200), Some(body)) => parse(body),
            _ => Vec::new(),
        };
        if !limits.is_empty() {
            self.limits = limits;
            self.fetched_at = Some(now_utc);
            self.problem = None;
            self.pace.succeeded();
            return;
        }
        self.problem = Some(match reply.status {
            Some(200) => "No quotas reported for this plan".to_string(),
            Some(401 | 404) => "Sign-in no longer valid · sign in to Copilot in your editor".to_string(),
            Some(403 | 429) => {
                self.pace.slow_down(now_utc, reply.retry_after);
                "Asked too often · trying again later".to_string()
            }
            Some(code) => format!("GitHub answered {code}"),
            None => "Offline".to_string(),
        });
    }

    fn read_token(&self) -> Option<String> {
        ["apps.json", "hosts.json"]
            .iter()
            .find_map(|name| token_from(&read_small_json(&self.dir.join(name), 64 * 1024)?))
    }
}

/// The github.com entry's `oauth_token`: keys are "github.com" or "github.com:<app id>".
fn token_from(root: &Value) -> Option<String> {
    root.as_object()?
        .iter()
        .filter(|(host, _)| *host == "github.com" || host.starts_with("github.com:"))
        .filter_map(|(_, entry)| entry.get("oauth_token")?.as_str())
        .find(|token| {
            (20..=512).contains(&token.len())
                && token
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b))
        })
        .map(str::to_string)
}

/// `quota_snapshots` (paid plans, each with `percent_remaining` or `entitlement`/`remaining`, and
/// `unlimited`) or, on the free plan, `monthly_quotas` with what is left in `limited_user_quotas`.
/// Unlimited quotas are left out.
fn parse(body: &str) -> Vec<AiUsageLimit> {
    const CHAT: (&str, &str) = ("chat", "Chat");
    const COMPLETIONS: (&str, &str) = ("completions", "Code completions");
    let Ok(root) = serde_json::from_str::<Value>(body) else {
        return Vec::new();
    };
    let reset = [
        "quota_reset_date_utc",
        "quota_reset_date",
        "limited_user_reset_date",
    ]
    .iter()
    .find_map(|key| iso_time(root.get(key)?));
    let limit =
        |used: f64, label: &str| AiUsageLimit::new(used.clamp(0.0, 100.0), None, reset).with_label(label);
    let used_of = |all: Option<f64>, rest: Option<f64>| {
        let all = all.filter(|a| *a > 0.0)?;
        Some((all - rest?) * 100.0 / all)
    };

    let limits: Vec<_> = [("premium_interactions", "Premium requests"), CHAT, COMPLETIONS]
        .iter()
        .filter_map(|(key, label)| {
            let quota = root.get("quota_snapshots")?.get(key).filter(|q| q.is_object())?;
            if quota.get("unlimited") == Some(&Value::Bool(true)) {
                return None;
            }
            let used = num(quota, "percent_remaining")
                .map(|left| 100.0 - left)
                .or_else(|| used_of(num(quota, "entitlement"), num(quota, "remaining")))?;
            Some(limit(used, label))
        })
        .collect();
    if !limits.is_empty() {
        return limits;
    }
    [CHAT, COMPLETIONS]
        .iter()
        .filter_map(|(key, label)| {
            let all = num(root.get("monthly_quotas")?, key);
            let rest = num(root.get("limited_user_quotas")?, key);
            Some(limit(used_of(all, rest)?, label))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn seen(limits: &[AiUsageLimit]) -> Vec<(&str, f64)> {
        limits
            .iter()
            .map(|l| (l.label.as_deref().unwrap(), l.used_percent))
            .collect()
    }

    #[test]
    fn reads_limited_quotas_and_skips_unlimited_ones() {
        let limits = parse(
            r#"{"copilot_plan":"individual","quota_reset_date":"2027-01-01",
                "quota_snapshots":{
                  "premium_interactions":{"entitlement":300,"remaining":120,"percent_remaining":40.0,"unlimited":false},
                  "chat":{"entitlement":0,"remaining":0,"percent_remaining":100.0,"unlimited":true},
                  "completions":{"entitlement":0,"remaining":0,"percent_remaining":100.0,"unlimited":true}}}"#,
        );
        assert_eq!(seen(&limits), [("Premium requests", 60.0)]);
        assert_eq!(limits[0].resets_at, "2027-01-01T00:00:00Z".parse().ok());

        let computed = parse(
            r#"{"quota_snapshots":{"premium_interactions":{"entitlement":1500,"remaining":1200}}}"#,
        );
        assert_eq!(seen(&computed), [("Premium requests", 20.0)]);
    }

    #[test]
    fn free_plan_compares_monthly_with_what_is_left() {
        let limits = parse(
            r#"{"copilot_plan":"free","limited_user_reset_date":"2027-01-05",
                "monthly_quotas":{"chat":50,"completions":2000},"limited_user_quotas":{"chat":40,"completions":500}}"#,
        );
        assert_eq!(seen(&limits), [("Chat", 20.0), ("Code completions", 75.0)]);
        assert!(parse("[]").is_empty());
        assert!(parse("nope").is_empty());
    }

    #[test]
    fn token_comes_from_the_github_com_entry() {
        let apps = json!({"github.com:Iv1.b507a08c87ecfe98":{"oauth_token":"gho_abcdefghijklmnopqrstuvwxyz0123456789"}});
        assert_eq!(
            token_from(&apps).unwrap(),
            "gho_abcdefghijklmnopqrstuvwxyz0123456789"
        );
        let hosts = json!({"github.com":{"oauth_token":"ghu_abcdefghijklmnopqrstuvwxyz"}});
        assert_eq!(token_from(&hosts).unwrap(), "ghu_abcdefghijklmnopqrstuvwxyz");
        let other = json!({"github.example.com":{"oauth_token":"gho_abcdefghijklmnopqrstuvwxyz"},
                           "github.com":{"oauth_token":"bad token\r\nX: yyyyyyyyyyyyyyy"}});
        assert_eq!(token_from(&other), None);
    }
}

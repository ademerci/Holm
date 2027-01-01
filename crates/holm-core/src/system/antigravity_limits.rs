use std::collections::HashSet;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use jiff::{SignedDuration, Timestamp};
use serde_json::Value;

use crate::system::ai_usage::AiUsageLimit;
use crate::system::antigravity_desktop_quota::AntigravityDesktopQuota;

/// Reads the signed-in Antigravity desktop app or CLI quota report.
pub struct AntigravityLimits {
    home: PathBuf,
    local_app_data: PathBuf,
    next_attempt: Option<Timestamp>,
    pub limits: Vec<AiUsageLimit>,
    pub fetched_at: Option<Timestamp>,
}

impl AntigravityLimits {
    pub const REFRESH_INTERVAL: SignedDuration = SignedDuration::from_mins(5);
    pub const MAX_OUTPUT: usize = 128 * 1024;

    pub fn new(home: impl AsRef<Path>, local_app_data: impl AsRef<Path>) -> Self {
        Self {
            home: home.as_ref().to_path_buf(),
            local_app_data: local_app_data.as_ref().to_path_buf(),
            next_attempt: None,
            limits: Vec::new(),
            fetched_at: None,
        }
    }

    pub fn is_stale(&self, now_utc: Timestamp) -> bool {
        self.fetched_at.is_some_and(|at| {
            at.duration_until(now_utc) > Self::REFRESH_INTERVAL
                || self
                    .limits
                    .iter()
                    .any(|limit| limit.resets_at.is_some_and(|r| r <= now_utc))
        })
    }

    pub async fn refresh_async(&mut self, now_utc: Timestamp) {
        if self.next_attempt.is_some_and(|next| now_utc < next) {
            return;
        }
        self.next_attempt = Some(now_utc + SignedDuration::from_mins(1));

        let mut limits = AntigravityDesktopQuota::read_async(&self.home).await;
        if limits.is_empty() {
            limits = self.read_cli_async().await;
        }
        if limits.is_empty() {
            return;
        }
        self.limits = limits;
        self.fetched_at = Some(now_utc);
        self.next_attempt = Some(now_utc + Self::REFRESH_INTERVAL);
    }

    async fn read_cli_async(&self) -> Vec<AiUsageLimit> {
        let Some(executable) = self.find_cli() else {
            return Vec::new();
        };

        let mut cmd = Command::new(&executable);
        cmd.args(["-p", "/usage", "--output-format", "json"])
            .current_dir(&self.home)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }

        let Ok(mut child) = cmd.spawn() else {
            return Vec::new();
        };
        let Some(mut stdout) = child.stdout.take() else {
            let _ = child.kill();
            let _ = child.wait();
            return Vec::new();
        };
        let child_slot = Arc::new(Mutex::new(Some(child)));
        let reader_slot = Arc::clone(&child_slot);

        let handle = tokio::task::spawn_blocking(move || -> Option<String> {
            let mut buf = Vec::new();
            let mut chunk = [0u8; 8192];
            loop {
                let n = stdout.read(&mut chunk).ok()?;
                if n == 0 {
                    break;
                }
                if buf.len() + n >= Self::MAX_OUTPUT {
                    return None;
                }
                buf.extend_from_slice(&chunk[..n]);
            }
            let status = reader_slot
                .lock()
                .ok()
                .and_then(|mut g| g.take())
                .and_then(|mut c| c.wait().ok())?;
            if status.success() {
                String::from_utf8(buf).ok()
            } else {
                None
            }
        });

        match tokio::time::timeout(Duration::from_secs(12), handle).await {
            Ok(Ok(Some(text))) => Self::parse(&text),
            _ => {
                if let Ok(mut g) = child_slot.lock()
                    && let Some(mut c) = g.take()
                {
                    let _ = c.kill();
                    let _ = c.wait();
                }
                Vec::new()
            }
        }
    }

    fn find_cli(&self) -> Option<PathBuf> {
        let name = if cfg!(windows) { "agy.exe" } else { "agy" };
        let default_dir = if cfg!(windows) {
            self.local_app_data.join("agy").join("bin")
        } else {
            self.home.join(".local").join("bin")
        };
        let path_var = std::env::var_os("PATH").unwrap_or_default();
        std::iter::once(default_dir)
            .chain(std::env::split_paths(&path_var))
            .filter(|dir| dir.is_absolute())
            .map(|dir| dir.join(name))
            .find(|cand| cand.is_file())
    }

    pub fn parse(json: &str) -> Vec<AiUsageLimit> {
        let Ok(doc) = serde_json::from_str::<Value>(json) else {
            return Vec::new();
        };
        let Some(data) = doc.get("command").and_then(|c| c.get("data")) else {
            return Vec::new();
        };
        parse_groups(data, false)
    }

    pub fn parse_desktop(json: &[u8]) -> Vec<AiUsageLimit> {
        let Ok(doc) = serde_json::from_slice::<Value>(json) else {
            return Vec::new();
        };
        let report = match doc.get("response").filter(|v| v.is_object()) {
            Some(resp) => resp,
            None => &doc,
        };
        parse_groups(report, true)
    }
}

fn parse_groups(report: &Value, desktop: bool) -> Vec<AiUsageLimit> {
    let Some(groups) = report.get("groups").and_then(|v| v.as_array()) else {
        return Vec::new();
    };
    let mut limits = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    let name_key = if desktop { "displayName" } else { "name" };

    for group in groups {
        let Some(buckets) = group.get("buckets").and_then(|v| v.as_array()) else {
            continue;
        };
        for bucket in buckets {
            let frac_key = if desktop {
                "remainingFraction"
            } else {
                "remaining_fraction"
            };
            let Some(remaining) = bucket.get(frac_key).and_then(|v| v.as_f64()) else {
                continue;
            };
            if !remaining.is_finite() || !(0.0..=1.0).contains(&remaining) {
                continue;
            }
            let id_key = if desktop { "bucketId" } else { "id" };
            let Some(id) = bucket.get(id_key).and_then(|v| v.as_str()) else {
                continue;
            };
            if id.is_empty() || !seen.insert(id.to_string()) {
                continue;
            }
            let group_name = match id {
                "gemini-weekly" | "gemini-5h" => Some("Gemini Models".to_string()),
                "3p-weekly" | "3p-5h" => Some("Claude and GPT models".to_string()),
                _ => json_text(group, name_key).map(ToString::to_string),
            };
            let minutes = match json_text(bucket, "window") {
                Some("weekly") => Some(10080),
                Some("five_hour" | "five-hour" | "5h") => Some(300),
                _ if id.ends_with("-weekly") => Some(10080),
                _ if id.ends_with("-5h") => Some(300),
                _ => None,
            };
            let window = match minutes {
                Some(10080) => Some("Weekly limit".to_string()),
                Some(300) => Some("5-hour limit".to_string()),
                _ => json_text(bucket, name_key).map(ToString::to_string),
            };
            let reset_key = if desktop { "resetTime" } else { "reset_time" };
            let reset = json_text(bucket, reset_key).and_then(|s| s.parse::<Timestamp>().ok());
            let is_disabled = bucket
                .get("disabled")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);

            let mut lim = AiUsageLimit::new(100.0 * (1.0 - remaining), minutes, reset)
                .with_disabled(is_disabled);
            if let Some(g) = group_name {
                lim = lim.with_group(g);
            }
            if let Some(w) = window {
                lim = lim.with_label(w);
            }
            limits.push(lim);
        }
    }
    limits
}

fn json_text<'a>(val: &'a Value, key: &str) -> Option<&'a str> {
    val.as_object()?.get(key)?.as_str()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn antigravity_quota_keeps_both_model_groups_and_each_reset() {
        let report = r#"{
            "command": {
                "data": {
                    "groups": [
                        {
                            "name": "Gemini Models",
                            "buckets": [
                                {"id": "gemini-weekly", "remaining_fraction": 0.92, "reset_time": "2026-12-09T18:00:00Z"},
                                {"id": "gemini-5h", "remaining_fraction": 0.77, "reset_time": "2026-12-03T22:30:00Z"},
                                {"id": "unknown", "remaining_fraction": null}
                            ]
                        },
                        {
                            "name": "Claude and GPT models",
                            "buckets": [
                                {"id": "3p-weekly", "remaining_fraction": 0.5, "reset_time": "2026-12-09T22:00:00Z"},
                                {"id": "3p-5h", "remaining_fraction": 0, "reset_time": "2026-12-03T22:48:00Z", "disabled": true}
                            ]
                        }
                    ]
                }
            }
        }"#;

        let limits = AntigravityLimits::parse(report);
        let groups: Vec<_> = limits.iter().map(|l| l.group.as_deref().unwrap()).collect();
        assert_eq!(
            groups,
            vec![
                "Gemini Models",
                "Gemini Models",
                "Claude and GPT models",
                "Claude and GPT models"
            ]
        );
        let windows: Vec<_> = limits.iter().map(|l| l.window_minutes).collect();
        assert_eq!(windows, vec![Some(10080), Some(300), Some(10080), Some(300)]);
        let pcts: Vec<_> = limits.iter().map(|l| l.used_percent.round() as i64).collect();
        assert_eq!(pcts, vec![8, 23, 50, 100]);
        assert_eq!(
            limits.last().unwrap().resets_at,
            Some("2026-12-03T22:48:00Z".parse().unwrap())
        );
        assert!(limits.last().unwrap().is_disabled);
        assert!(AntigravityLimits::parse("{bad").is_empty());
    }

    #[test]
    fn antigravity_desktop_report_yields_all_four_quota_bars() {
        let body = br#"{
            "response": {
                "groups": [
                    {
                        "displayName": "Gemini Models",
                        "buckets": [
                            {"bucketId": "gemini-weekly", "window": "weekly", "remainingFraction": 0.92, "resetTime": "2026-12-09T18:00:00Z"},
                            {"bucketId": "gemini-5h", "window": "5h", "remainingFraction": 0.77, "resetTime": "2026-12-03T22:30:00Z"}
                        ]
                    },
                    {
                        "displayName": "Claude and GPT models",
                        "buckets": [
                            {"bucketId": "3p-weekly", "window": "weekly", "remainingFraction": 0.5, "resetTime": "2026-12-09T22:00:00Z"},
                            {"bucketId": "3p-5h", "window": "5h", "remainingFraction": 0, "resetTime": "2026-12-03T22:48:00Z"},
                            {"bucketId": "unreported", "window": "5h", "resetTime": "2026-12-03T22:48:00Z"}
                        ]
                    }
                ]
            }
        }"#;

        let limits = AntigravityLimits::parse_desktop(body);
        let groups: Vec<_> = limits.iter().map(|l| l.group.as_deref().unwrap()).collect();
        assert_eq!(
            groups,
            vec![
                "Gemini Models",
                "Gemini Models",
                "Claude and GPT models",
                "Claude and GPT models"
            ]
        );
        let names: Vec<_> = limits.iter().map(|l| l.name()).collect();
        assert_eq!(
            names,
            vec![
                "Weekly limit",
                "5-hour limit",
                "Weekly limit",
                "5-hour limit"
            ]
        );
        let pcts: Vec<_> = limits.iter().map(|l| l.used_percent.round() as i64).collect();
        assert_eq!(pcts, vec![8, 23, 50, 100]);
        let distinct_resets: HashSet<_> = limits.iter().map(|l| l.resets_at).collect();
        assert_eq!(distinct_resets.len(), 4);
    }
}

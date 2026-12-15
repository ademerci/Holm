//! Cursor's included usage, the numbers its dashboard shows (`Holm.Core/CursorLimits.cs`). Cursor
//! keeps its sign-in in the editor's own SQLite store. These endpoints are the ones the dashboard
//! calls; Cursor doesn't document them, so every field is read defensively.
//!
//! - the sign-in is only read, never written, logged or sent anywhere but Cursor;
//! - an expired sign-in (the JWT's `exp`) is never sent; the last reading stays, marked old;
//! - at most one request every five minutes;
//! - the current period first (it knows the weekly windows of newer plans), the monthly summary as
//!   a fallback.

use std::path::{Path, PathBuf};

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use jiff::{SignedDuration, Timestamp};
use serde_json::Value;

use crate::system::ai_usage::AiUsageLimit;
use crate::system::electron_safe_storage::{
    DpapiUnprotect, SafeStorage, open_safe_storage, read_small_json,
};
use crate::system::limits_request::{self, Pace, Reply, iso_time, num};
use crate::system::sqlite_value::read_sqlite_value;

const PERIOD_ENDPOINT: &str =
    "https://api2.cursor.sh/aiserver.v1.DashboardService/GetCurrentPeriodUsage";
const SUMMARY_ENDPOINT: &str = "https://cursor.com/api/usage-summary";
const TOKEN_KEY: &str = "cursorAuth/accessToken";

pub struct CursorLimits {
    state_db: PathBuf,
    cli_config: PathBuf,
    dpapi_unprotect: Option<Box<DpapiUnprotect>>,
    client: reqwest::Client,
    pace: Pace,
    pub limits: Vec<AiUsageLimit>,
    pub fetched_at: Option<Timestamp>,
    pub problem: Option<String>,
}

impl CursorLimits {
    /// `cli_config` is the Cursor CLI's `~/.cursor/cli-config.json`, which names the account.
    /// `dpapi_unprotect` opens, on Windows, the sign-in newer Cursor versions keep encrypted.
    pub fn new(
        state_db: PathBuf,
        cli_config: PathBuf,
        dpapi_unprotect: Option<Box<DpapiUnprotect>>,
    ) -> Self {
        Self {
            state_db,
            cli_config,
            dpapi_unprotect,
            client: limits_request::client(),
            pace: Pace::default(),
            limits: Vec::new(),
            fetched_at: None,
            problem: None,
        }
    }

    /// Where Cursor keeps its state on this system.
    pub fn default_state_db(home: &Path, app_data: &Path) -> PathBuf {
        limits_request::config_root(home, app_data)
            .join("Cursor")
            .join("User")
            .join("globalStorage")
            .join("state.vscdb")
    }

    /// Cursor's state exists on this PC at all: no file, no Cursor section.
    pub fn is_installed(&self) -> bool {
        self.state_db.is_file()
    }

    pub fn is_stale(&self, now_utc: Timestamp) -> bool {
        limits_request::is_stale(self.fetched_at, &self.limits, now_utc)
    }

    pub async fn refresh_async(&mut self, now_utc: Timestamp) {
        if !self.pace.start(now_utc) {
            return;
        }
        if !self.is_installed() {
            self.problem = None;
            return;
        }
        let token = match self.read_token() {
            Ok(token) => token,
            Err(why) => {
                self.problem = Some(why.to_string());
                return;
            }
        };
        let (subject, expires_at) = claims(&token);
        if expires_at.is_some_and(|exp| exp <= now_utc + SignedDuration::from_mins(1)) {
            self.problem = Some("Sign-in expired · open Cursor once to renew it".to_string());
            return;
        }

        let mut reply = limits_request::send(
            self.client
                .post(PERIOD_ENDPOINT)
                .bearer_auth(&token)
                .header("Connect-Protocol-Version", "1")
                .header("Content-Type", "application/json")
                .body("{}"),
        )
        .await;
        let mut limits = parsed(&reply, parse_period);
        if limits.is_empty()
            && reply.status != Some(429)
            && let Some(account) = self.account_id(subject.as_deref())
        {
            // The dashboard's session cookie is "<user id>::<token>", the colons URL-encoded. Both
            // parts were checked to hold only letters, digits, '-', '_' and '.'.
            let cookie = format!("WorkosCursorSessionToken={account}%3A%3A{token}");
            let summary = limits_request::send(
                self.client
                    .get(SUMMARY_ENDPOINT)
                    .header("Accept", "application/json")
                    .header("Cookie", cookie),
            )
            .await;
            limits = parsed(&summary, parse_summary);
            if limits.is_empty() && reply.status == Some(200) {
                reply = summary;
            }
        }

        if !limits.is_empty() {
            self.limits = limits;
            self.fetched_at = Some(now_utc);
            self.problem = None;
            self.pace.succeeded();
            return;
        }
        self.problem = Some(match reply.status {
            Some(401 | 403) => "Sign-in no longer valid · open Cursor once".to_string(),
            Some(429) => {
                self.pace.slow_down(now_utc, reply.retry_after);
                "Asked too often · trying again later".to_string()
            }
            Some(200) => "No usage reported for this plan".to_string(),
            Some(code) => format!("Cursor answered {code}"),
            None => "Offline".to_string(),
        });
    }

    fn read_token(&self) -> Result<String, &'static str> {
        const SIGNED_OUT: &str = "Not signed in to Cursor";
        let stored = read_sqlite_value(&self.state_db, "ItemTable", "key", "value", TOKEN_KEY)
            .filter(|s| s.len() > 20)
            .ok_or(SIGNED_OUT)?;
        // Newer versions keep it sealed with Electron's safeStorage, next to Cursor's "Local State"
        // (…/Cursor, three folders up from User/globalStorage/state.vscdb).
        let user_data = self.state_db.ancestors().nth(3).unwrap_or(Path::new(""));
        match open_safe_storage(&stored, user_data, self.dpapi_unprotect.as_deref()) {
            SafeStorage::Opened(raw) | SafeStorage::NotSealed(raw) => clean(&raw).ok_or(SIGNED_OUT),
            SafeStorage::KeyringUnsupported => {
                Err("Cursor keeps its sign-in in the system keyring · not readable yet")
            }
            SafeStorage::Failed => Err("Couldn't open Cursor's stored sign-in"),
        }
    }

    fn account_id(&self, subject: Option<&str>) -> Option<String> {
        subject.and_then(account_id_from).or_else(|| {
            let config = read_small_json(&self.cli_config, 256 * 1024)?;
            account_id_from(config.get("authInfo")?.get("authId")?.as_str()?)
        })
    }
}

fn parsed(reply: &Reply, parse: fn(&str) -> Vec<AiUsageLimit>) -> Vec<AiUsageLimit> {
    match (&reply.status, &reply.body) {
        (Some(200), Some(body)) => parse(body),
        _ => Vec::new(),
    }
}

/// The stored value is the bare JWT, sometimes JSON-quoted. Anything else is refused, never sent.
fn clean(raw: &str) -> Option<String> {
    let raw = raw.trim();
    let token = raw
        .strip_prefix('"')
        .and_then(|t| t.strip_suffix('"'))
        .unwrap_or(raw);
    let well_formed = (20..=8192).contains(&token.len())
        && token.bytes().filter(|b| *b == b'.').count() == 2
        && token
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b));
    well_formed.then(|| token.to_string())
}

/// The JWT's subject and expiry, read without checking its signature (only to avoid sending a
/// dead one).
fn claims(token: &str) -> (Option<String>, Option<Timestamp>) {
    let payload = token
        .split('.')
        .nth(1)
        .and_then(|part| URL_SAFE_NO_PAD.decode(part.trim_end_matches('=')).ok())
        .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok());
    let Some(payload) = payload else {
        return (None, None);
    };
    let subject = payload
        .get("sub")
        .and_then(Value::as_str)
        .map(str::to_string);
    let expires_at = payload
        .get("exp")
        .and_then(Value::as_i64)
        .filter(|s| *s > 0)
        .map(|s| Timestamp::from_second(s).unwrap_or(Timestamp::MAX));
    (subject, expires_at)
}

/// The account part of a subject like `auth0|user_01…`: what the dashboard cookie starts with.
fn account_id_from(subject: &str) -> Option<String> {
    let id = subject.rsplit('|').next()?.trim();
    let well_formed = (1..=128).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b));
    well_formed.then(|| id.to_string())
}

/// `GetCurrentPeriodUsage`: `planUsage` with the percentages, the period as epoch-ms strings or ISO.
fn parse_period(body: &str) -> Vec<AiUsageLimit> {
    let Ok(root) = serde_json::from_str::<Value>(body) else {
        return Vec::new();
    };
    let (start, end) = period(&root);
    percentages(root.get("planUsage"), start, end)
}

/// `usage-summary`: `individualUsage.plan` with percentages, or `overall` used/limit (team plans).
fn parse_summary(body: &str) -> Vec<AiUsageLimit> {
    let Ok(root) = serde_json::from_str::<Value>(body) else {
        return Vec::new();
    };
    let (start, end) = period(&root);
    let individual = root.get("individualUsage");
    let limits = percentages(individual.and_then(|i| i.get("plan")), start, end);
    if !limits.is_empty() {
        return limits;
    }
    let overall = individual.and_then(|i| i.get("overall"));
    let limit = overall.and_then(|o| num(o, "limit")).filter(|l| *l > 0.0);
    match (limit, overall.and_then(|o| num(o, "used"))) {
        (Some(limit), Some(used)) => vec![
            AiUsageLimit::new(
                (used * 100.0 / limit).clamp(0.0, 100.0),
                minutes(start, end),
                end,
            )
            .with_label("Included usage"),
        ],
        _ => Vec::new(),
    }
}

fn period(root: &Value) -> (Option<Timestamp>, Option<Timestamp>) {
    let at = |key: &str| root.get(key).and_then(when);
    (at("billingCycleStart"), at("billingCycleEnd"))
}

fn percentages(
    plan: Option<&Value>,
    start: Option<Timestamp>,
    end: Option<Timestamp>,
) -> Vec<AiUsageLimit> {
    let Some(plan) = plan.filter(|p| p.is_object()) else {
        return Vec::new();
    };
    let (auto, api) = (num(plan, "autoPercentUsed"), num(plan, "apiPercentUsed"));
    let total = num(plan, "totalPercentUsed").or(match (auto, api) {
        (None, None) => None,
        _ => Some(auto.unwrap_or(0.0).max(api.unwrap_or(0.0))),
    });
    let Some(total) = total else {
        return Vec::new();
    };
    let limit = |used: f64, label: &str| {
        AiUsageLimit::new(used.clamp(0.0, 100.0), minutes(start, end), end).with_label(label)
    };
    let paused = plan.get("enabled") == Some(&Value::Bool(false));
    let mut limits = vec![limit(total, "Included usage").with_disabled(paused)];
    // The split only says something when both parts are reported.
    if let (Some(auto), Some(api)) = (auto, api) {
        limits.push(limit(auto, "Auto and Composer").with_group("By model"));
        limits.push(limit(api, "API models").with_group("By model"));
    }
    limits
}

/// The period's length, rounded to a day once it is a day or more (a billing month isn't exactly
/// 30 days).
fn minutes(start: Option<Timestamp>, end: Option<Timestamp>) -> Option<i32> {
    let mut minutes = start?.duration_until(end?).as_secs_f64() / 60.0;
    if minutes >= 1440.0 {
        minutes = (minutes / 1440.0).round() * 1440.0;
    }
    (minutes > 0.0 && minutes < f64::from(i32::MAX)).then(|| minutes.round() as i32)
}

/// A time as epoch milliseconds (number or string) or an ISO string.
fn when(value: &Value) -> Option<Timestamp> {
    let ms = value.as_i64().or_else(|| {
        let text = value.as_str()?;
        if text.is_empty() || !text.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        text.parse().ok()
    });
    match ms {
        Some(ms) if ms > 0 => Timestamp::from_millisecond(ms).ok(),
        Some(_) => None,
        None => iso_time(value),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::system::sqlite_value;
    use serde_json::json;

    fn jwt(payload: &str) -> String {
        let part = |s: &str| URL_SAFE_NO_PAD.encode(s);
        format!(
            "{}.{}.c2lnbmF0dXJlc2lnbmF0dXJl",
            part(r#"{"alg":"HS256","typ":"JWT"}"#),
            part(payload)
        )
    }

    #[test]
    fn current_period_gives_total_then_the_split_with_a_weekly_window() {
        let limits = parse_period(
            r#"{"billingCycleStart":"1792405460651","billingCycleEnd":"1793010260651",
                "planUsage":{"totalPercentUsed":7.085590465872156,"autoPercentUsed":5.5,"apiPercentUsed":1.5},"enabled":true}"#,
        );
        let seen: Vec<_> = limits
            .iter()
            .map(|l| (l.label.as_deref().unwrap(), l.group.as_deref()))
            .collect();
        assert_eq!(
            seen,
            [
                ("Included usage", None),
                ("Auto and Composer", Some("By model")),
                ("API models", Some("By model"))
            ]
        );
        assert!((limits[0].used_percent - 7.09).abs() < 0.01);
        assert_eq!((limits[1].used_percent, limits[2].used_percent), (5.5, 1.5));
        assert_eq!(limits[0].window_minutes, Some(10080));
        assert_eq!(
            limits[0].resets_at,
            Timestamp::from_millisecond(1_793_010_260_651).ok()
        );
    }

    #[test]
    fn current_period_accepts_iso_times_and_only_a_total() {
        let limits = parse_period(
            r#"{"billingCycleStart":"2026-10-18T06:32:13.504Z","billingCycleEnd":"2026-11-18T06:32:13.504Z","planUsage":{"totalPercentUsed":120}}"#,
        );
        assert_eq!(limits.len(), 1);
        assert_eq!(limits[0].used_percent, 100.0);
        assert_eq!(limits[0].window_minutes, Some(31 * 1440));
        assert_eq!(limits[0].resets_at, "2026-11-18T06:32:13.504Z".parse().ok());
    }

    #[test]
    fn replies_without_percentages_give_nothing_and_a_disabled_plan_is_paused() {
        for body in [
            "{}",
            r#"{"planUsage":{}}"#,
            r#"{"planUsage":{"totalPercentUsed":"7"}}"#,
            r#"{"planUsage":[1]}"#,
            "not json",
        ] {
            assert!(parse_period(body).is_empty(), "{body}");
        }
        let paused = parse_period(r#"{"planUsage":{"totalPercentUsed":3,"enabled":false}}"#);
        assert!(paused[0].is_disabled);
    }

    #[test]
    fn summary_reads_the_individual_plan_or_a_teams_overall_use() {
        let limits = parse_summary(
            r#"{"billingCycleStart":"2026-04-02T14:11:55.000Z","billingCycleEnd":"2026-05-02T14:11:55.000Z","membershipType":"pro",
                "individualUsage":{"plan":{"enabled":true,"used":0,"limit":0,"autoPercentUsed":20,"apiPercentUsed":60,"totalPercentUsed":35},
                                   "onDemand":{"enabled":false,"used":0,"limit":null}}}"#,
        );
        let used: Vec<_> = limits.iter().map(|l| l.used_percent).collect();
        assert_eq!(used, [35.0, 20.0, 60.0]);
        assert_eq!(limits[0].window_minutes, Some(30 * 1440));

        let team = parse_summary(
            r#"{"billingCycleEnd":"2026-05-02T14:11:55.000Z","individualUsage":{"overall":{"used":2500,"limit":10000}}}"#,
        );
        assert_eq!(
            (team.len(), team[0].used_percent, team[0].window_minutes),
            (1, 25.0, None)
        );
    }

    #[test]
    fn token_must_look_like_a_jwt() {
        let token = jwt(r#"{"sub":"auth0|user_01ABC","exp":1900000000}"#);
        assert_eq!(clean(&token).as_ref(), Some(&token));
        assert_eq!(clean(&format!("\"{token}\"\n")).as_ref(), Some(&token));
        assert_eq!(clean("not-a-token-but-long-enough"), None);
        assert_eq!(clean(&format!("{token}\r\nCookie: x")), None);
        assert_eq!(clean("a.b.c"), None);
        assert_eq!(clean("\""), None);
    }

    #[test]
    fn claims_give_subject_and_expiry_and_the_account() {
        let (subject, expires) =
            claims(&jwt(r#"{"sub":"google-oauth2|user_01XYZ","exp":1900000000}"#));
        assert_eq!(subject.as_deref(), Some("google-oauth2|user_01XYZ"));
        assert_eq!(expires, Timestamp::from_second(1_900_000_000).ok());
        assert_eq!(claims("x.%%%.y"), (None, None));

        assert_eq!(account_id_from("auth0|user_01ABC").as_deref(), Some("user_01ABC"));
        assert_eq!(account_id_from("user_01ABC").as_deref(), Some("user_01ABC"));
        assert_eq!(account_id_from("auth0|bad id;"), None);
        assert_eq!(account_id_from(""), None);
    }

    #[test]
    fn times_are_epoch_milliseconds_or_iso() {
        let ms = Timestamp::from_millisecond(1_793_010_260_651).ok();
        assert_eq!(when(&json!("1793010260651")), ms);
        assert_eq!(when(&json!(1_793_010_260_651_i64)), ms);
        assert_eq!(
            when(&json!("2026-05-02T14:11:55Z")),
            "2026-05-02T14:11:55Z".parse().ok()
        );
        assert_eq!(when(&json!("soon")), None);
        assert_eq!(when(&json!("")), None);
        assert_eq!(when(&json!(-5)), None);
    }

    #[test]
    fn default_state_db_is_in_cursors_global_storage() {
        let path = CursorLimits::default_state_db(Path::new("/home/me"), Path::new("C:/AppData"));
        assert!(path.ends_with(Path::new("Cursor/User/globalStorage/state.vscdb")));
    }

    #[tokio::test]
    async fn no_cursor_means_nothing_and_an_expired_sign_in_is_never_sent() {
        let dir = std::env::temp_dir().join(format!("holm-cursor-{:x}", rand::random::<u64>()));
        let db = dir.join("state.vscdb");
        let now = Timestamp::now();
        let mut limits = CursorLimits::new(db.clone(), PathBuf::new(), None);
        limits.refresh_async(now).await;
        assert!(!limits.is_installed());
        assert_eq!(limits.problem, None);

        std::fs::create_dir_all(&dir).unwrap();
        let token = jwt(r#"{"sub":"auth0|user_01ABC","exp":1000000000}"#);
        let made = sqlite_value::tests::create(
            &db,
            &format!(
                "CREATE TABLE ItemTable (key TEXT, value BLOB); INSERT INTO ItemTable VALUES ('{TOKEN_KEY}', '{token}');"
            ),
        );
        if made {
            let mut limits = CursorLimits::new(db, PathBuf::new(), None);
            limits.refresh_async(now).await;
            assert!(limits.problem.unwrap().starts_with("Sign-in expired"));
            assert!(limits.limits.is_empty());
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}

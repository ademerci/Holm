//! What `CursorLimits` and `CopilotLimits` share: one careful HTTP request, the five-minute floor
//! with its backoff, and defensive JSON reading.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use jiff::civil::DateTime;
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};
use serde_json::Value;

use crate::bounded_io::BoundedIo;
use crate::ensure_rustls_provider;
use crate::security::SafeDnsResolver;
use crate::system::ai_usage::AiUsageLimit;

const MAX_RESPONSE_BYTES: usize = 256 * 1024;

/// What came back; `status` is `None` when the service could not be reached.
#[derive(Debug, Default)]
pub(crate) struct Reply {
    pub status: Option<u16>,
    pub body: Option<String>,
    pub retry_after: Option<SignedDuration>,
}

pub(crate) fn client() -> reqwest::Client {
    ensure_rustls_provider();
    reqwest::Client::builder()
        .timeout(Duration::from_secs(15))
        .redirect(reqwest::redirect::Policy::none())
        .dns_resolver(Arc::new(SafeDnsResolver::with_loopback_allowed(false)))
        .user_agent(format!("Holm/{}", crate::CRATE_VERSION))
        .build()
        .expect("reqwest limits client")
}

pub(crate) async fn send(request: reqwest::RequestBuilder) -> Reply {
    let Ok(response) = request.send().await else {
        return Reply::default();
    };
    let status = response.status();
    let retry_after = response
        .headers()
        .get(reqwest::header::RETRY_AFTER)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| retry_after(v, Timestamp::now()));
    let body = if status.is_success() {
        BoundedIo::read_response_string_async(response, MAX_RESPONSE_BYTES)
            .await
            .ok()
    } else {
        None
    };
    Reply {
        status: Some(status.as_u16()),
        body,
        retry_after,
    }
}

/// `Retry-After` as seconds or an HTTP date.
fn retry_after(value: &str, now: Timestamp) -> Option<SignedDuration> {
    let value = value.trim();
    if let Ok(seconds) = value.parse::<u32>() {
        return Some(SignedDuration::from_secs(seconds.into()));
    }
    let at = jiff::fmt::rfc2822::parse(value).ok()?.timestamp();
    Some(now.duration_until(at))
}

/// At most one try every five minutes; being asked to slow down waits 60 s × 2ⁿ up to 15 minutes,
/// or as long as the service says.
#[derive(Debug, Default)]
pub(crate) struct Pace {
    last_attempt: Option<Timestamp>,
    wait_until: Option<Timestamp>,
    rate_limited: u32,
}

impl Pace {
    pub const FLOOR: SignedDuration = SignedDuration::from_mins(5);
    const MAX_BACKOFF: SignedDuration = SignedDuration::from_mins(15);

    pub fn start(&mut self, now: Timestamp) -> bool {
        if self
            .last_attempt
            .is_some_and(|at| at.duration_until(now) < Self::FLOOR)
            || self.wait_until.is_some_and(|until| now < until)
        {
            return false;
        }
        self.last_attempt = Some(now);
        true
    }

    pub fn succeeded(&mut self) {
        self.rate_limited = 0;
    }

    pub fn slow_down(&mut self, now: Timestamp, retry_after: Option<SignedDuration>) {
        let backoff =
            SignedDuration::from_secs(60 << self.rate_limited.min(4)).min(Self::MAX_BACKOFF);
        self.rate_limited = self.rate_limited.saturating_add(1);
        let wait = retry_after.map_or(backoff, |r| r.max(backoff));
        self.wait_until = now.checked_add(wait).ok();
    }
}

pub(crate) fn is_stale(
    fetched_at: Option<Timestamp>,
    limits: &[AiUsageLimit],
    now: Timestamp,
) -> bool {
    fetched_at.is_some_and(|at| {
        at.duration_until(now) > Pace::FLOOR + Pace::FLOOR
            || limits.iter().any(|l| l.resets_at.is_some_and(|r| r <= now))
    })
}

/// `on_windows` there, else `$XDG_CONFIG_HOME` or `~/.config`.
pub(crate) fn config_root(home: &Path, on_windows: &Path) -> PathBuf {
    if cfg!(windows) {
        return on_windows.to_path_buf();
    }
    std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| home.join(".config"))
}

pub(crate) fn num(value: &Value, key: &str) -> Option<f64> {
    value.get(key)?.as_f64().filter(|n| n.is_finite())
}

/// An ISO time or date; UTC when it names no offset.
pub(crate) fn iso_time(value: &Value) -> Option<Timestamp> {
    let text = value.as_str()?.trim();
    text.parse::<Timestamp>().ok().or_else(|| {
        let local: DateTime = text.parse().ok()?;
        Some(local.to_zoned(TimeZone::UTC).ok()?.timestamp())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pace_keeps_the_floor_and_backs_off() {
        let now: Timestamp = "2026-12-15T12:00:00Z".parse().unwrap();
        let mins = SignedDuration::from_mins;
        let mut pace = Pace::default();
        assert!(pace.start(now));
        assert!(!pace.start(now + mins(4)));
        assert!(pace.start(now + mins(5)));
        pace.slow_down(now, Some(mins(40)));
        assert!(!pace.start(now + mins(39)));
        assert!(pace.start(now + mins(40)));
        for _ in 0..40 {
            pace.slow_down(now, None);
        }
        assert_eq!(pace.wait_until, Some(now + mins(15)));
    }

    #[test]
    fn retry_after_is_seconds_or_a_date() {
        let now: Timestamp = "2026-12-15T12:00:00Z".parse().unwrap();
        let hour = Some(SignedDuration::from_hours(1));
        assert_eq!(retry_after("3600", now), hour);
        assert_eq!(retry_after("Tue, 15 Dec 2026 13:00:00 GMT", now), hour);
        assert_eq!(retry_after("soon", now), None);
    }

    #[test]
    fn iso_time_takes_dates_and_times() {
        let date = Value::from("2027-01-01");
        assert_eq!(iso_time(&date), "2027-01-01T00:00:00Z".parse().ok());
        assert_eq!(iso_time(&Value::from("2026-05-02T14:11:55Z")), "2026-05-02T14:11:55Z".parse().ok());
        assert_eq!(iso_time(&Value::from("soon")), None);
        assert_eq!(iso_time(&Value::from(5)), None);
    }
}

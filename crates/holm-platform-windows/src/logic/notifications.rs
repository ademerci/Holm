//! Notification access hints, stamp change detection, and snapshot row folding
//! (`WindowsNotificationsPlatform.cs`, `NotificationBadges.cs`).

use std::collections::HashMap;

pub use holm_core::notify::notification_badges::{BadgeCounter, NotificationBadges};
use holm_platform::{NotificationAccess, NotificationSnapshot, SystemNotification};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BadgeRow {
    pub primary_id: String,
    pub payload: String,
    pub id: String,
    pub arrival_time: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToastRow {
    pub rowid: String,
    pub id: String,
    pub arrival_time: String,
    pub payload: Vec<u8>,
}

/// Exact access hints matching `WindowsNotificationsPlatform.AccessHint`.
pub const fn access_hint(access: NotificationAccess) -> Option<&'static str> {
    match access {
        NotificationAccess::Denied => Some("Allow notification access…"),
        NotificationAccess::Unavailable => {
            Some("Windows doesn't share notification text here – app badge counts only")
        }
        NotificationAccess::Off | NotificationAccess::Allowed => None,
    }
}

/// Mirrors `WindowsNotificationsPlatform.CheckStamp`: fires `Changed` when `curr` is `None` or
/// differs from `prev`.
pub fn stamp_changed(prev: Option<&str>, curr: Option<&str>) -> bool {
    match (prev, curr) {
        (Some(p), Some(c)) => p != c,
        _ => true,
    }
}

/// Mirrors `WindowsNotificationsPlatform.ReadAsync`: only query WinRT toasts if the database toast
/// fingerprint is missing or moved since the last read.
pub fn should_query_toasts(toast_print: Option<&str>, prev_toast_print: Option<&str>) -> bool {
    match (toast_print, prev_toast_print) {
        (Some(curr), Some(prev)) => curr != prev,
        _ => true,
    }
}

/// Folds ordered SQLite `Type = 'badge'` rows into `(badges, revisions)`, overwriting earlier rows
/// for the same `PrimaryId` case-insensitively while preserving canonical key case.
pub fn fold_badge_rows(rows: &[BadgeRow]) -> (HashMap<String, String>, HashMap<String, String>) {
    let mut badges: HashMap<String, String> = HashMap::new();
    let mut revisions: HashMap<String, String> = HashMap::new();
    let mut canonical: HashMap<String, String> = HashMap::new();

    for row in rows {
        let Some(value) = NotificationBadges::parse_badge_value(&row.payload) else {
            continue;
        };
        let lower = row.primary_id.to_ascii_lowercase();
        if let Some(prev_key) = canonical.insert(lower, row.primary_id.clone())
            && prev_key != row.primary_id
        {
            badges.remove(&prev_key);
            revisions.remove(&prev_key);
        }
        badges.insert(row.primary_id.clone(), value);
        revisions.insert(
            row.primary_id.clone(),
            format!("{}:{}", row.id, row.arrival_time),
        );
    }

    (badges, revisions)
}

pub fn build_toast_fingerprint(rows: &[ToastRow]) -> String {
    let refs: Vec<(String, String, String, &[u8])> = rows
        .iter()
        .map(|r| {
            (
                r.rowid.clone(),
                r.id.clone(),
                r.arrival_time.clone(),
                r.payload.as_slice(),
            )
        })
        .collect();
    NotificationBadges::format_toast_fingerprint(&refs)
}

pub fn build_snapshot_from_rows(
    badge_rows: &[BadgeRow],
    toast_rows: &[ToastRow],
    toasts: Option<Vec<SystemNotification>>,
) -> (NotificationSnapshot, String) {
    let (badges, revisions) = fold_badge_rows(badge_rows);
    let toast_print = build_toast_fingerprint(toast_rows);
    let snapshot = NotificationSnapshot {
        toasts,
        badges: Some(badges),
        revisions: Some(revisions),
    };
    (snapshot, toast_print)
}

/// Converts a WinRT notification `CreationTime.UniversalTime` to `jiff::Timestamp`,
/// falling back to `fallback` if zero/negative/out of range.
pub fn notification_time_or_now(
    universal_time: i64,
    fallback: jiff::Timestamp,
) -> jiff::Timestamp {
    crate::logic::sensors::filetime_to_timestamp(universal_time).unwrap_or(fallback)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn re_exported_notification_badges_and_counter_work() {
        let stamp = NotificationBadges::format_stamp(1024, 99, Some((512, 100)), Some(&[0x0A, 0xFF]));
        assert_eq!(stamp, "1024:99|512:100|0AFF");
        assert_eq!(
            NotificationBadges::parse_badge_value(r#"<badge value="7"/>"#).as_deref(),
            Some("7")
        );

        let mut counter = BadgeCounter::new();
        assert!(!counter.update(2, false));
        assert!(counter.update(3, false));
        assert_eq!(counter.unread(), 3);
    }

    #[test]
    fn access_hints_stamp_and_toast_gating() {
        assert_eq!(access_hint(NotificationAccess::Off), None);
        assert_eq!(access_hint(NotificationAccess::Allowed), None);
        assert_eq!(
            access_hint(NotificationAccess::Denied),
            Some("Allow notification access…")
        );
        assert_eq!(
            access_hint(NotificationAccess::Unavailable),
            Some("Windows doesn't share notification text here – app badge counts only")
        );

        assert!(stamp_changed(None, None));
        assert!(stamp_changed(Some("a"), None));
        assert!(stamp_changed(None, Some("a")));
        assert!(!stamp_changed(Some("a"), Some("a")));
        assert!(stamp_changed(Some("a"), Some("b")));

        assert!(should_query_toasts(None, Some("fp")));
        assert!(should_query_toasts(Some("fp"), None));
        assert!(!should_query_toasts(Some("fp"), Some("fp")));
        assert!(should_query_toasts(Some("fp2"), Some("fp1")));
    }

    #[test]
    fn fold_badge_rows_case_insensitive_overwrite_and_snapshot() {
        let rows = vec![
            BadgeRow {
                primary_id: "WhatsApp.App".to_string(),
                payload: r#"<badge value="2"/>"#.to_string(),
                id: "10".to_string(),
                arrival_time: "1000".to_string(),
            },
            BadgeRow {
                primary_id: "whatsapp.app".to_string(),
                payload: r#"<badge value="5"/>"#.to_string(),
                id: "11".to_string(),
                arrival_time: "2000".to_string(),
            },
            BadgeRow {
                primary_id: "NoMatch".to_string(),
                payload: "<toast/>".to_string(),
                id: "12".to_string(),
                arrival_time: "3000".to_string(),
            },
        ];
        let toasts = vec![ToastRow {
            rowid: "1".to_string(),
            id: "100".to_string(),
            arrival_time: "5000".to_string(),
            payload: b"<toast><text>Hi</text></toast>".to_vec(),
        }];

        let (snap, fp) = build_snapshot_from_rows(&rows, &toasts, None);
        let badges = snap.badges.unwrap();
        let revisions = snap.revisions.unwrap();
        assert_eq!(badges.len(), 1);
        assert_eq!(badges.get("whatsapp.app").map(String::as_str), Some("5"));
        assert_eq!(revisions.get("whatsapp.app").map(String::as_str), Some("11:2000"));
        assert!(fp.starts_with("1:100:5000:"));

        let fallback: jiff::Timestamp = "2026-11-30T12:00:00Z".parse().unwrap();
        assert_eq!(notification_time_or_now(0, fallback), fallback);
        assert_eq!(notification_time_or_now(-5, fallback), fallback);
        assert_eq!(notification_time_or_now(i64::MAX, fallback), fallback);
        let unix_epoch_ft = 11_644_473_600_i64 * 10_000_000_i64;
        assert_eq!(
            notification_time_or_now(unix_epoch_ft, fallback),
            jiff::Timestamp::UNIX_EPOCH
        );
    }
}

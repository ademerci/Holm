use std::io;
use std::path::{Component, Path, PathBuf};
use std::time::Duration;

use jiff::Timestamp;

use crate::security::SecurityGuards;
use crate::settings::QueuedSend;

/// Schedules retries and folder placement for sends queued while a friend is offline.
pub struct SendLater;

impl SendLater {
    pub const GIVE_UP_AFTER: Duration = Duration::from_secs(7 * 24 * 60 * 60);
    pub const NOTE_EVERY: Duration = Duration::from_secs(6 * 60 * 60);

    pub fn folder() -> io::Result<PathBuf> {
        SecurityGuards::get_private_temp_directory("Later")
    }

    pub fn folder_in(diag_folder: &Path) -> io::Result<PathBuf> {
        SecurityGuards::get_private_temp_directory_in("Later", diag_folder)
    }

    pub fn ask_every(waited: Duration) -> Duration {
        if waited < Duration::from_secs(2 * 60 * 60) {
            Duration::from_secs(15 * 60)
        } else {
            Duration::from_secs(60 * 60)
        }
    }

    pub fn expired(send: &QueuedSend, now: Timestamp) -> bool {
        let Ok(queued) = send.queued_utc.parse::<Timestamp>() else {
            return true;
        };
        let elapsed_secs = now.as_second() - queued.as_second();
        elapsed_secs >= Self::GIVE_UP_AFTER.as_secs() as i64
    }

    pub fn ask_due(send: &QueuedSend, now: Timestamp) -> bool {
        let Some(asked_str) = &send.asked_utc else {
            return true;
        };
        let Ok(asked) = asked_str.parse::<Timestamp>() else {
            return true;
        };
        let Ok(queued) = send.queued_utc.parse::<Timestamp>() else {
            return true;
        };
        if now < asked {
            return true;
        }
        let waited = Duration::from_secs((now.as_second() - queued.as_second()).max(0) as u64);
        let since_asked = (now.as_second() - asked.as_second()) as u64;
        since_asked >= Self::ask_every(waited).as_secs()
    }

    pub fn note_due(send: &QueuedSend, now: Timestamp) -> bool {
        let Some(noted_str) = &send.noted_utc else {
            return true;
        };
        let Ok(noted) = noted_str.parse::<Timestamp>() else {
            return true;
        };
        if now < noted {
            return true;
        }
        (now.as_second() - noted.as_second()) as u64 >= Self::NOTE_EVERY.as_secs()
    }

    /// How long until something is due for any queued send; `None` when the queue is empty.
    pub fn next_look(queue: &[QueuedSend], now: Timestamp) -> Option<Duration> {
        let mut next: Option<i64> = None;
        for send in queue {
            let Ok(queued) = send.queued_utc.parse::<Timestamp>() else {
                return Some(Duration::ZERO);
            };
            let waited = Duration::from_secs((now.as_second() - queued.as_second()).max(0) as u64);
            let give_up_at = queued.as_second() + Self::GIVE_UP_AFTER.as_secs() as i64;
            let ask_at = send
                .asked_utc
                .as_deref()
                .and_then(|s| s.parse::<Timestamp>().ok())
                .map(|t| t.as_second() + Self::ask_every(waited).as_secs() as i64)
                .unwrap_or(i64::MIN / 2);
            let note_at = send
                .noted_utc
                .as_deref()
                .and_then(|s| s.parse::<Timestamp>().ok())
                .map(|t| t.as_second() + Self::NOTE_EVERY.as_secs() as i64)
                .unwrap_or(i64::MIN / 2);

            let soonest_at = give_up_at.min(ask_at).min(note_at);
            let wait_secs = (soonest_at - now.as_second()).max(0);
            next = Some(match next {
                Some(prev) => prev.min(wait_secs),
                None => wait_secs,
            });
        }
        next.map(|s| Duration::from_secs(s as u64))
    }

    pub fn describe(send: &QueuedSend) -> String {
        if send.text {
            "a text".to_string()
        } else if send.paths.len() == 1 {
            Path::new(&send.paths[0])
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default()
        } else {
            format!("{} files", send.paths.len())
        }
    }

    pub fn is_holms_own(path: &Path, temp_folder: &Path) -> bool {
        let norm_path = lexical_abs(path);
        let norm_root = lexical_abs(temp_folder);
        #[cfg(windows)]
        {
            let p_str = norm_path.to_string_lossy().to_ascii_lowercase();
            let mut r_str = norm_root.to_string_lossy().to_ascii_lowercase();
            if !r_str.ends_with('\\') && !r_str.ends_with('/') {
                r_str.push('\\');
            }
            p_str.starts_with(&r_str)
        }
        #[cfg(not(windows))]
        {
            norm_path.starts_with(&norm_root) && norm_path != norm_root
        }
    }
}

fn lexical_abs(p: &Path) -> PathBuf {
    let abs = if p.is_absolute() {
        p.to_path_buf()
    } else {
        std::env::current_dir().unwrap_or_default().join(p)
    };
    let mut out = PathBuf::new();
    for comp in abs.components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn send_later_intervals_expiry_and_is_holms_own() {
        assert_eq!(
            SendLater::ask_every(Duration::from_secs(3600)),
            Duration::from_secs(900)
        );
        assert_eq!(
            SendLater::ask_every(Duration::from_secs(7200)),
            Duration::from_secs(3600)
        );

        let now = Timestamp::from_second(1_700_000_000).unwrap();
        let q = QueuedSend {
            id: "1".into(),
            friend_key: "k".into(),
            friend_name: "Alice".into(),
            paths: vec!["/tmp/a.zip".into()],
            text: false,
            queued_utc: Timestamp::from_second(1_700_000_000 - 1000).unwrap().to_string(),
            asked_utc: Some(Timestamp::from_second(1_700_000_000 - 900).unwrap().to_string()),
            noted_utc: Some(Timestamp::from_second(1_700_000_000 - 3600).unwrap().to_string()),
        };
        assert!(!SendLater::expired(&q, now));
        assert!(SendLater::ask_due(&q, now));
        assert!(!SendLater::note_due(&q, now));
        assert_eq!(SendLater::describe(&q), "a.zip");
        assert_eq!(SendLater::next_look(&[q], now), Some(Duration::ZERO));

        let temp = Path::new("/tmp/holm-later");
        assert!(SendLater::is_holms_own(
            Path::new("/tmp/holm-later/file.zip"),
            temp
        ));
        assert!(!SendLater::is_holms_own(
            Path::new("/tmp/holm-later/../other/file.zip"),
            temp
        ));
        assert!(!SendLater::is_holms_own(temp, temp));
    }
}

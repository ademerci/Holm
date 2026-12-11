use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};
use std::time::Duration;

use jiff::Timestamp;

use crate::diag::Diag;
use crate::security::SecurityGuards;
use crate::settings::QueuedSend;
use crate::sharing::file_transfer::FileTransfer;

/// Schedules retries and folder placement for sends queued while a friend is offline.
pub struct SendLater;

impl SendLater {
    pub const GIVE_UP_AFTER: Duration = Duration::from_secs(7 * 24 * 60 * 60);
    pub const NOTE_EVERY: Duration = Duration::from_secs(6 * 60 * 60);

    /// Where queued files wait: inside Holm's private data folder so they survive restarts.
    pub fn folder() -> io::Result<PathBuf> {
        Self::folder_in(&Diag::folder())
    }

    pub fn folder_in(diag_folder: &Path) -> io::Result<PathBuf> {
        SecurityGuards::ensure_private_directory(diag_folder)?;
        let folder = diag_folder.join("Later");
        SecurityGuards::ensure_private_directory(&folder)?;
        Ok(folder)
    }

    pub fn legacy_folder() -> io::Result<PathBuf> {
        SecurityGuards::get_private_temp_directory("Later")
    }

    pub fn legacy_folder_in(diag_folder: &Path) -> io::Result<PathBuf> {
        SecurityGuards::get_private_temp_directory_in("Later", diag_folder)
    }

    /// A queue id is a GUID in `"N"` form (32 hex chars); anything else never names a folder
    /// to delete or move into.
    pub fn is_safe_id(id: Option<&str>) -> bool {
        id.is_some_and(|s| s.len() == 32 && s.bytes().all(|b| b.is_ascii_hexdigit()))
    }

    /// Moves queued files that older versions left in the temp folder into [`Self::folder`]
    /// and updates the queue paths (skipping symlinks/reparse points and unsafe ids).
    pub fn migrate_legacy_paths(
        queue: &mut [QueuedSend],
        legacy_folder: Option<&Path>,
    ) -> bool {
        let Ok(target) = Self::folder() else {
            return false;
        };
        let legacy_buf;
        let legacy = match legacy_folder {
            Some(p) => p,
            None => {
                let Ok(l) = Self::legacy_folder() else {
                    return false;
                };
                legacy_buf = l;
                &legacy_buf
            }
        };
        Self::migrate_legacy_paths_in(queue, legacy, &target)
    }

    pub fn migrate_legacy_paths_in(
        queue: &mut [QueuedSend],
        legacy_folder: &Path,
        target_folder: &Path,
    ) -> bool {
        if queue.is_empty() {
            return false;
        }
        if lexical_abs(legacy_folder) == lexical_abs(target_folder) {
            return false;
        }
        let mut changed = false;
        for send in queue {
            if !Self::is_safe_id(Some(&send.id)) {
                continue;
            }
            for path_str in &mut send.paths {
                let path = Path::new(path_str.as_str());
                if !Self::is_holms_own(path, legacy_folder) || !path.is_file() || is_link(path) {
                    continue;
                }
                let own = target_folder.join(&send.id);
                if SecurityGuards::ensure_private_directory(&own).is_err() {
                    continue;
                }
                let Some(file_name) = path.file_name().and_then(|n| n.to_str()) else {
                    continue;
                };
                let moved = FileTransfer::unique_path(&own, file_name);
                if moved.exists() {
                    continue;
                }
                let move_res = fs::rename(path, &moved).or_else(|_| {
                    let bytes = fs::read(path)?;
                    SecurityGuards::write_private_file(&moved, &bytes)?;
                    fs::remove_file(path)
                });
                if move_res.is_ok() {
                    SecurityGuards::set_private_permissions(&moved);
                    *path_str = moved.to_string_lossy().into_owned();
                    changed = true;
                }
            }
        }
        changed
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

fn is_link(path: &Path) -> bool {
    match fs::symlink_metadata(path) {
        Ok(meta) => {
            if meta.file_type().is_symlink() {
                return true;
            }
            #[cfg(windows)]
            {
                use std::os::windows::fs::MetadataExt;
                const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
                if (meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT) != 0 {
                    return true;
                }
            }
            false
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => false,
        Err(_) => true,
    }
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

    #[test]
    fn is_safe_id_and_migrate_legacy_paths_move_valid_files_only() {
        assert!(SendLater::is_safe_id(Some("0123456789abcdef0123456789ABCDEF")));
        assert!(!SendLater::is_safe_id(None));
        assert!(!SendLater::is_safe_id(Some("..")));
        assert!(!SendLater::is_safe_id(Some("01234567-89ab-cdef-0123-456789abcdef")));

        let root = std::env::temp_dir().join(format!(
            "holm-sendlater-test-{}-{}",
            std::process::id(),
            rand::random::<u64>()
        ));
        let _ = fs::remove_dir_all(&root);
        let legacy = root.join("legacy_later");
        let diag = root.join("diag");
        fs::create_dir_all(&legacy).unwrap();
        let target = SendLater::folder_in(&diag).unwrap();
        assert_eq!(target, diag.join("Later"));

        let inside_file = legacy.join("photo.png");
        fs::write(&inside_file, b"png").unwrap();
        let outside_file = root.join("outside.txt");
        fs::write(&outside_file, b"keep").unwrap();

        let safe_id = "0123456789abcdef0123456789abcdef";
        let mut queue = vec![
            QueuedSend {
                id: safe_id.into(),
                paths: vec![
                    inside_file.to_string_lossy().into_owned(),
                    outside_file.to_string_lossy().into_owned(),
                ],
                ..Default::default()
            },
            QueuedSend {
                id: "../escape".into(),
                paths: vec![outside_file.to_string_lossy().into_owned()],
                ..Default::default()
            },
        ];

        assert!(SendLater::migrate_legacy_paths_in(&mut queue, &legacy, &target));
        assert!(!inside_file.exists());
        let expected_moved = target.join(safe_id).join("photo.png");
        assert!(expected_moved.is_file());
        assert_eq!(queue[0].paths[0], expected_moved.to_string_lossy());
        assert_eq!(queue[0].paths[1], outside_file.to_string_lossy());
        assert!(outside_file.is_file());

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(&expected_moved).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
        }

        // Second pass makes no changes
        assert!(!SendLater::migrate_legacy_paths_in(&mut queue, &legacy, &target));

        let _ = fs::remove_dir_all(&root);
    }
}

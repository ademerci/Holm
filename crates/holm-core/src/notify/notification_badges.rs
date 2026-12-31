use std::fs::{self, OpenOptions};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use crate::diag::Diag;
use crate::notify::messengers::{Messenger, Messengers};

const DOTNET_EPOCH_OFFSET_TICKS: i64 = 621_355_968_000_000_000;

/// Pure cross-OS notification badge logic (`wpndatabase.db` + 48-byte `-shm` stamp,
/// SQLite query constants, badge value extraction, toast fingerprint formatting, and `BadgeCounter`).
pub struct NotificationBadges;

impl NotificationBadges {
    pub const DATABASE: &'static str = "wpndatabase.db";
    pub const SHM_HEADER_LEN: usize = 48;

    pub const BADGE_QUERY: &'static str = "select h.PrimaryId, n.Payload, n.Id, n.ArrivalTime from Notification n join NotificationHandler h on h.RecordId = n.HandlerId where n.Type = 'badge' order by n.ArrivalTime, n.Id";
    pub const TOAST_QUERY: &'static str = "select rowid, Id, ArrivalTime, Payload from Notification where Type = 'toast' order by rowid";

    pub fn default_folder() -> PathBuf {
        #[cfg(windows)]
        {
            if let Some(local) = std::env::var_os("LOCALAPPDATA").filter(|v| !v.is_empty()) {
                return PathBuf::from(local)
                    .join("Microsoft")
                    .join("Windows")
                    .join("Notifications");
            }
        }
        Diag::config_root()
            .join("Microsoft")
            .join("Windows")
            .join("Notifications")
    }

    /// Reads `<folder>/wpndatabase.db`, optional `-wal`, and up to 48 bytes of `-shm`
    /// to detect Windows notification database commits quickly.
    pub fn stamp(folder: Option<&Path>) -> Option<String> {
        let dir = folder
            .map(PathBuf::from)
            .unwrap_or_else(Self::default_folder);
        let db_path = dir.join(Self::DATABASE);
        let db_meta = fs::metadata(&db_path).ok()?;
        let db_ticks = file_mtime_ticks(&db_meta);

        let wal_path = dir.join(format!("{}-wal", Self::DATABASE));
        let wal = fs::metadata(&wal_path)
            .ok()
            .map(|m| (m.len(), file_mtime_ticks(&m)));

        let shm_path = dir.join(format!("{}-shm", Self::DATABASE));
        let shm_header = if shm_path.exists() {
            let mut opts = OpenOptions::new();
            opts.read(true);
            #[cfg(windows)]
            {
                use std::os::windows::fs::OpenOptionsExt;
                // FILE_SHARE_READ (1) | FILE_SHARE_WRITE (2) | FILE_SHARE_DELETE (4)
                opts.share_mode(1 | 2 | 4);
            }
            let mut file = opts.open(&shm_path).ok()?;
            let mut buf = [0u8; Self::SHM_HEADER_LEN];
            let mut total = 0usize;
            while total < buf.len() {
                match file.read(&mut buf[total..]) {
                    Ok(0) => break,
                    Ok(n) => total += n,
                    Err(_) => return None,
                }
            }
            Some(buf[..total].to_vec())
        } else {
            None
        };

        Some(Self::format_stamp(
            db_meta.len(),
            db_ticks,
            wal,
            shm_header.as_deref(),
        ))
    }

    /// Formats the exact stamp string `"<db_len>:<db_ticks>[|<wal_len>:<wal_ticks>][|<UPPER_HEX>]"`.
    pub fn format_stamp(
        db_len: u64,
        db_ticks: i64,
        wal: Option<(u64, i64)>,
        shm_header: Option<&[u8]>,
    ) -> String {
        let mut out = format!("{db_len}:{db_ticks}");
        if let Some((wal_len, wal_ticks)) = wal {
            out.push('|');
            out.push_str(&format!("{wal_len}:{wal_ticks}"));
        }
        if let Some(header) = shm_header {
            out.push('|');
            for &b in header.iter().take(Self::SHM_HEADER_LEN) {
                out.push_str(&format!("{b:02X}"));
            }
        }
        out
    }

    /// Extracts the `value="..."` attribute from a Windows badge XML payload.
    pub fn parse_badge_value(payload: &str) -> Option<String> {
        let needle = "value=\"";
        let start = payload.find(needle)? + needle.len();
        let rest = &payload[start..];
        let end = rest.find('"')?;
        Some(rest[..end].to_string())
    }

    /// Formats a toast row fingerprint chunk `"{rowid}:{id}:{arrival}:{payload_hash} "`.
    pub fn format_toast_fingerprint(rows: &[(String, String, String, &[u8])]) -> String {
        let mut out = String::new();
        for (rowid, id, arrival, payload) in rows {
            let h = Self::hash_bytes(payload);
            out.push_str(&format!("{rowid}:{id}:{arrival}:{h} "));
        }
        out
    }

    /// FNV-1a 64-bit hash of `(len, bytes)` used for in-memory toast change detection without storing text.
    pub fn hash_bytes(bytes: &[u8]) -> u64 {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        for b in (bytes.len() as u64).to_le_bytes() {
            h ^= b as u64;
            h = h.wrapping_mul(0x0100_0000_01b3);
        }
        for &b in bytes {
            h ^= b as u64;
            h = h.wrapping_mul(0x0100_0000_01b3);
        }
        h
    }

    /// Numeric badge count for `app`, taking the max non-negative integer across matching app IDs.
    pub fn count_for<I, K, V>(badges: I, app: &Messenger) -> Option<i32>
    where
        I: IntoIterator<Item = (K, V)>,
        K: AsRef<str>,
        V: AsRef<str>,
    {
        let mut count: Option<i32> = None;
        for (app_id, value) in badges {
            if Messengers::for_app(Some(app_id.as_ref()), None).map(|m| m.key) != Some(app.key) {
                continue;
            }
            if let Ok(n) = value.as_ref().trim().parse::<i32>()
                && n >= 0
            {
                count = Some(count.map_or(n, |cur| cur.max(n)));
            }
        }
        count
    }
}

fn file_mtime_ticks(meta: &fs::Metadata) -> i64 {
    let Ok(mtime) = meta.modified() else {
        return DOTNET_EPOCH_OFFSET_TICKS;
    };
    let Ok(dur) = mtime.duration_since(UNIX_EPOCH) else {
        return DOTNET_EPOCH_OFFSET_TICKS;
    };
    DOTNET_EPOCH_OFFSET_TICKS + (dur.as_nanos() / 100) as i64
}

/// Tracks unread messages on a messenger's badge since the user last looked at the app.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct BadgeCounter {
    count: Option<i32>,
    seen: i32,
}

impl BadgeCounter {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn count(&self) -> Option<i32> {
        self.count
    }

    pub fn unread(&self) -> i32 {
        self.count.map(|c| (c - self.seen).max(0)).unwrap_or(0)
    }

    /// Updates the badge count. Returns `true` if a new message arrived (count went up,
    /// or `refreshed && count > 0` after the initial reading).
    pub fn update(&mut self, count: i32, refreshed: bool) -> bool {
        let before = self.count;
        self.count = Some(count);
        let Some(prev) = before else {
            return false;
        };
        if refreshed && count > 0 {
            self.seen = 0;
        }
        self.seen = self.seen.min(count);
        count > prev || (refreshed && count > 0)
    }

    pub fn mark_seen(&mut self) {
        if let Some(c) = self.count {
            self.seen = c;
        }
    }

    pub fn reset(&mut self) {
        self.count = None;
        self.seen = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    #[test]
    fn badge_counter_transitions() {
        let mut c = BadgeCounter::new();
        assert!(!c.update(3, false));
        assert_eq!(c.count(), Some(3));
        assert_eq!(c.unread(), 3);

        assert!(c.update(5, false));
        assert_eq!(c.unread(), 5);
        assert!(!c.update(5, false));

        assert!(!c.update(1, false));
        assert_eq!(c.unread(), 1);
        assert!(!c.update(0, false));
        assert_eq!(c.unread(), 0);
        assert!(c.update(2, false));
        assert_eq!(c.unread(), 2);

        c.mark_seen();
        assert_eq!(c.unread(), 0);
        assert!(c.update(3, false));
        assert_eq!(c.unread(), 1);

        // Lower after looking, then back up -> new arrival
        c.mark_seen();
        c.update(2, false);
        assert!(c.update(3, false));
        assert_eq!(c.unread(), 1);

        // Refreshed badge with same non-zero count resets seen and returns true
        c.mark_seen();
        assert!(c.update(3, true));
        assert_eq!(c.unread(), 3);

        c.reset();
        assert_eq!(c.count(), None);
        assert_eq!(c.unread(), 0);
        assert!(!c.update(9, false));
        assert_eq!(c.unread(), 9);
    }

    #[test]
    fn stamp_48_byte_shm_and_count_for() {
        let dir = std::env::temp_dir().join(format!(
            "holm-badges-test-{}-{}",
            std::process::id(),
            rand::random::<u64>()
        ));
        fs::create_dir_all(&dir).unwrap();

        // Missing db -> None
        assert_eq!(NotificationBadges::stamp(Some(&dir)), None);

        fs::write(dir.join("wpndatabase.db"), b"sqlite-db").unwrap();
        fs::write(dir.join("wpndatabase.db-wal"), b"wal").unwrap();
        let mut shm = vec![0xABu8; 64];
        shm[0] = 0x12;
        fs::write(dir.join("wpndatabase.db-shm"), &shm).unwrap();

        let s1 = NotificationBadges::stamp(Some(&dir)).unwrap();
        assert!(s1.contains("|12AB"));
        // Changing byte 60 (past first 48) keeps stamp identical; changing byte 10 changes it
        shm[60] = 0xFF;
        fs::write(dir.join("wpndatabase.db-shm"), &shm).unwrap();
        assert_eq!(NotificationBadges::stamp(Some(&dir)).unwrap(), s1);

        shm[10] = 0xCD;
        fs::write(dir.join("wpndatabase.db-shm"), &shm).unwrap();
        let s2 = NotificationBadges::stamp(Some(&dir)).unwrap();
        assert_ne!(s1, s2);

        // < 48 bytes shm still works cleanly
        fs::write(dir.join("wpndatabase.db-shm"), [0x01u8, 0x02]).unwrap();
        let s3 = NotificationBadges::stamp(Some(&dir)).unwrap();
        assert!(s3.ends_with("|0102"));

        assert_eq!(
            NotificationBadges::parse_badge_value(r#"<badge value="3"/>"#).as_deref(),
            Some("3")
        );
        assert_eq!(
            NotificationBadges::parse_badge_value(r#"<badge value="activity"/>"#).as_deref(),
            Some("activity")
        );

        let whatsapp = Messengers::get("whatsapp").unwrap();
        let mut map = HashMap::new();
        map.insert("5319275A.WhatsAppDesktop!App".to_string(), "3".to_string());
        assert_eq!(NotificationBadges::count_for(&map, whatsapp), Some(3));

        let mut glyph_map = HashMap::new();
        glyph_map.insert("whatsapp".to_string(), "activity".to_string());
        assert_eq!(NotificationBadges::count_for(&glyph_map, whatsapp), None);

        let _ = fs::remove_dir_all(&dir);
    }
}

use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;

use jiff::civil::DateTime;
use jiff::{Span, Timestamp};
use serde::{Deserialize, Deserializer, Serialize};

use crate::diag::Diag;
use crate::security::SecurityGuards;
use crate::settings::AppSettings;

/// One achievement: unlocked once `counter` reaches `goal`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Achievement {
    pub id: &'static str,
    pub title: &'static str,
    pub description: &'static str,
    pub glyph: &'static str,
    pub argb: u32,
    pub counter: &'static str,
    pub goal: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct AchievementData {
    #[serde(deserialize_with = "null_as_default")]
    pub counters: BTreeMap<String, i64>,
    #[serde(deserialize_with = "null_as_default")]
    pub unlocked: BTreeMap<String, i64>,
    /// The last day Holm was used (`"yyyy-MM-dd"`), for days in a row.
    pub streak_day: Option<String>,
}

fn null_as_default<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: Default + Deserialize<'de>,
{
    Ok(Option::<T>::deserialize(deserializer)?.unwrap_or_default())
}

type UnlockedCallback = Box<dyn FnMut(&[&'static Achievement]) + Send>;
type ChangedCallback = Box<dyn FnMut() + Send>;

/// Achievements for using Holm: counters that go up as things happen (a file sent, a timer done,
/// a day in a row) and the achievements they unlock. Kept in `achievements.json` on this PC.
pub struct AchievementBook {
    path: Option<PathBuf>,
    data: AchievementData,
    read_only_check: fn() -> bool,
    on_unlocked: Option<UnlockedCallback>,
    on_changed: Option<ChangedCallback>,
}

impl AchievementBook {
    // Counters (18)
    pub const FRIENDS: &'static str = "friends";
    pub const FILES_SENT: &'static str = "files-sent";
    pub const MEGABYTES_SENT: &'static str = "mb-sent";
    pub const MESSAGES: &'static str = "messages";
    pub const WAVES: &'static str = "waves";
    pub const STREAMS: &'static str = "streams";
    pub const STREAM_MINUTES: &'static str = "stream-minutes";
    pub const WATCHED: &'static str = "watched";
    pub const TIMERS: &'static str = "timers";
    pub const SCREENSHOTS: &'static str = "screenshots";
    pub const COLORS: &'static str = "colors";
    pub const REMINDERS: &'static str = "reminders";
    pub const SONGS: &'static str = "songs";
    pub const PROFILE_PICTURE: &'static str = "profile-picture";
    pub const NIGHT: &'static str = "night";
    pub const STREAK: &'static str = "streak";
    pub const NOTES: &'static str = "notes";
    pub const VERITY: &'static str = "verity";

    // ARGB Colors (8)
    pub const BLUE: u32 = 0xFF0A84FF;
    pub const PINK: u32 = 0xFFFF375F;
    pub const GREEN: u32 = 0xFF30D158;
    pub const PURPLE: u32 = 0xFF5E5CE6;
    pub const ORANGE: u32 = 0xFFFF9F0A;
    pub const TEAL: u32 = 0xFF32ADE6;
    pub const RED: u32 = 0xFFFF453A;
    pub const GOLD: u32 = 0xFFFFC43D;

    pub const ALL: &'static [Achievement] = &[
        Achievement {
            id: "friend-1",
            title: "Better together",
            description: "Add your first friend",
            glyph: "\u{E8FA}",
            argb: Self::PINK,
            counter: Self::FRIENDS,
            goal: 1,
        },
        Achievement {
            id: "friends-5",
            title: "Squad",
            description: "Have five friends",
            glyph: "\u{E716}",
            argb: Self::PINK,
            counter: Self::FRIENDS,
            goal: 5,
        },
        Achievement {
            id: "beam-1",
            title: "Beam me up",
            description: "Send your first file",
            glyph: "\u{E724}",
            argb: Self::BLUE,
            counter: Self::FILES_SENT,
            goal: 1,
        },
        Achievement {
            id: "beam-25",
            title: "Courier",
            description: "Send 25 files",
            glyph: "\u{E7B8}",
            argb: Self::BLUE,
            counter: Self::FILES_SENT,
            goal: 25,
        },
        Achievement {
            id: "beam-gb",
            title: "Heavy lifter",
            description: "Send 1 GB in total",
            glyph: "\u{EDA2}",
            argb: Self::BLUE,
            counter: Self::MEGABYTES_SENT,
            goal: 1024,
        },
        Achievement {
            id: "chat-1",
            title: "Say hi",
            description: "Send your first chat message",
            glyph: "\u{E8BD}",
            argb: Self::GREEN,
            counter: Self::MESSAGES,
            goal: 1,
        },
        Achievement {
            id: "chat-100",
            title: "Chatterbox",
            description: "Send 100 chat messages",
            glyph: "\u{E8F2}",
            argb: Self::GREEN,
            counter: Self::MESSAGES,
            goal: 100,
        },
        Achievement {
            id: "wave-1",
            title: "Hello there",
            description: "Wave at a friend",
            glyph: "\u{E76E}",
            argb: Self::GREEN,
            counter: Self::WAVES,
            goal: 1,
        },
        Achievement {
            id: "stream-1",
            title: "Going live",
            description: "Stream your screen to a friend",
            glyph: "\u{E714}",
            argb: Self::RED,
            counter: Self::STREAMS,
            goal: 1,
        },
        Achievement {
            id: "stream-60",
            title: "Broadcaster",
            description: "Stream for an hour in total",
            glyph: "\u{E93E}",
            argb: Self::RED,
            counter: Self::STREAM_MINUTES,
            goal: 60,
        },
        Achievement {
            id: "watch-1",
            title: "Front row",
            description: "Watch a friend's stream",
            glyph: "\u{E7B3}",
            argb: Self::RED,
            counter: Self::WATCHED,
            goal: 1,
        },
        Achievement {
            id: "timer-10",
            title: "On the clock",
            description: "Finish 10 timers",
            glyph: "\u{E916}",
            argb: Self::ORANGE,
            counter: Self::TIMERS,
            goal: 10,
        },
        Achievement {
            id: "reminder-10",
            title: "Never forget",
            description: "Have 10 reminders ring on time",
            glyph: "\u{EA8F}",
            argb: Self::ORANGE,
            counter: Self::REMINDERS,
            goal: 10,
        },
        Achievement {
            id: "notes-1",
            title: "Note to self",
            description: "Write a note in the notch",
            glyph: "\u{E70B}",
            argb: Self::ORANGE,
            counter: Self::NOTES,
            goal: 1,
        },
        Achievement {
            id: "shots-25",
            title: "Snap happy",
            description: "Take 25 screenshots",
            glyph: "\u{E722}",
            argb: Self::TEAL,
            counter: Self::SCREENSHOTS,
            goal: 25,
        },
        Achievement {
            id: "color-10",
            title: "Color nerd",
            description: "Pick 10 colors from the screen",
            glyph: "\u{E790}",
            argb: Self::TEAL,
            counter: Self::COLORS,
            goal: 10,
        },
        Achievement {
            id: "songs-100",
            title: "Soundtrack",
            description: "Play 100 songs",
            glyph: "\u{E8D6}",
            argb: Self::PURPLE,
            counter: Self::SONGS,
            goal: 100,
        },
        Achievement {
            id: "profile",
            title: "That's me",
            description: "Give yourself a profile picture",
            glyph: "\u{E77B}",
            argb: Self::PURPLE,
            counter: Self::PROFILE_PICTURE,
            goal: 1,
        },
        Achievement {
            id: "night-owl",
            title: "Night owl",
            description: "Use Holm between 2 and 4 at night",
            glyph: "\u{E708}",
            argb: Self::PURPLE,
            counter: Self::NIGHT,
            goal: 1,
        },
        Achievement {
            id: "streak-7",
            title: "Regular",
            description: "Use Holm 7 days in a row",
            glyph: "\u{E787}",
            argb: Self::GOLD,
            counter: Self::STREAK,
            goal: 7,
        },
        Achievement {
            id: "streak-30",
            title: "Part of the furniture",
            description: "Use Holm 30 days in a row",
            glyph: "\u{E734}",
            argb: Self::GOLD,
            counter: Self::STREAK,
            goal: 30,
        },
        Achievement {
            id: "verity",
            title: "Verity",
            description: "Invite Verity into your notch on Settings › General",
            glyph: "\u{E76E}",
            argb: Self::GOLD,
            counter: Self::VERITY,
            goal: 1,
        },
    ];

    pub fn new(path: Option<PathBuf>) -> Self {
        let mut data = AchievementData::default();
        if let Some(ref p) = path
            && p.exists()
        {
            match fs::read_to_string(p)
                .map_err(|e| e.to_string())
                .and_then(|txt| serde_json::from_str::<Option<AchievementData>>(&txt).map_err(|e| e.to_string()))
            {
                Ok(Some(loaded)) => data = loaded,
                Ok(None) => {}
                Err(msg) => {
                    Diag::log(&format!("Achievements unreadable, starting over: {msg}"));
                    let mut corrupt_os = p.as_os_str().to_os_string();
                    corrupt_os.push(".corrupt");
                    let corrupt_path = PathBuf::from(corrupt_os);
                    if fs::copy(p, &corrupt_path).is_ok() {
                        SecurityGuards::set_private_permissions(&corrupt_path);
                    }
                }
            }
        }
        Self {
            path,
            data,
            read_only_check: AppSettings::is_read_only,
            on_unlocked: None,
            on_changed: None,
        }
    }

    pub fn from_maps(counters: BTreeMap<String, i64>, unlocked: BTreeMap<String, i64>) -> Self {
        Self {
            path: None,
            data: AchievementData {
                counters,
                unlocked,
                streak_day: None,
            },
            read_only_check: AppSettings::is_read_only,
            on_unlocked: None,
            on_changed: None,
        }
    }

    pub fn on_unlocked(&mut self, cb: impl FnMut(&[&'static Achievement]) + Send + 'static) {
        self.on_unlocked = Some(Box::new(cb));
    }

    pub fn on_changed(&mut self, cb: impl FnMut() + Send + 'static) {
        self.on_changed = Some(Box::new(cb));
    }

    pub fn value(&self, counter: &str) -> i64 {
        self.data.counters.get(counter).copied().unwrap_or(0)
    }

    pub fn is_unlocked(&self, achievement: &Achievement) -> bool {
        self.data.unlocked.contains_key(achievement.id)
    }

    pub fn is_unlocked_id(&self, id: &str) -> bool {
        self.data.unlocked.contains_key(id)
    }

    pub fn unlocked_at(&self, achievement: &Achievement) -> Option<Timestamp> {
        let secs = *self.data.unlocked.get(achievement.id)?;
        Timestamp::from_second(secs).ok()
    }

    pub fn unlocked_count(&self) -> usize {
        Self::ALL.iter().filter(|a| self.is_unlocked(a)).count()
    }

    pub fn streak_day(&self) -> Option<&str> {
        self.data.streak_day.as_deref()
    }

    pub fn add(&mut self, counter: &str, by: i64) -> Vec<&'static Achievement> {
        self.set(counter, self.value(counter) + by)
    }

    pub fn add_at(&mut self, counter: &str, by: i64, now_unix: i64) -> Vec<&'static Achievement> {
        self.set_at(counter, self.value(counter) + by, now_unix)
    }

    pub fn set(&mut self, counter: &str, value: i64) -> Vec<&'static Achievement> {
        self.set_at(counter, value, Timestamp::now().as_second())
    }

    pub fn set_at(&mut self, counter: &str, value: i64, now_unix: i64) -> Vec<&'static Achievement> {
        if self.value(counter) == value {
            return Vec::new();
        }
        self.data.counters.insert(counter.to_string(), value);
        let unlocked: Vec<&'static Achievement> = Self::ALL
            .iter()
            .filter(|a| a.counter == counter && value >= a.goal && !self.is_unlocked(a))
            .collect();
        for a in &unlocked {
            self.data.unlocked.insert(a.id.to_string(), now_unix);
        }
        self.save();
        if !unlocked.is_empty()
            && let Some(cb) = self.on_unlocked.as_mut()
        {
            cb(&unlocked);
        }
        unlocked
    }

    /// Holm was used: counts the days in a row, and the night owl between 2 and 4.
    pub fn used(&mut self, local_now: DateTime) -> Vec<&'static Achievement> {
        self.used_at(local_now, Timestamp::now().as_second())
    }

    pub fn used_at(&mut self, local_now: DateTime, now_unix: i64) -> Vec<&'static Achievement> {
        let mut unlocked = Vec::new();
        let today = format_date(local_now);
        if self.data.streak_day.as_deref() != Some(today.as_str()) {
            let yesterday = local_now
                .date()
                .checked_sub(Span::new().days(1))
                .map(|d| format!("{:04}-{:02}-{:02}", d.year(), d.month(), d.day()))
                .unwrap_or_default();
            let streak = if self.data.streak_day.as_deref() == Some(yesterday.as_str()) {
                self.value(Self::STREAK) + 1
            } else {
                1
            };
            self.data.streak_day = Some(today);
            unlocked.extend(self.set_at(Self::STREAK, streak, now_unix));
            self.save(); // persist StreakDay even when streak stays 1
        }
        if matches!(local_now.hour(), 2 | 3) && self.value(Self::NIGHT) == 0 {
            unlocked.extend(self.set_at(Self::NIGHT, 1, now_unix));
        }
        unlocked
    }

    pub fn export_data(&self) -> AchievementData {
        self.data.clone()
    }

    /// Takes the account's merged progress silently (no unlock callbacks). Returns `true` if anything changed.
    pub fn import_data(&mut self, merged: &AchievementData) -> bool {
        let changed = merged.streak_day != self.data.streak_day
            || merged.counters.len() != self.data.counters.len()
            || merged
                .counters
                .iter()
                .any(|(k, &v)| self.value(k) != v)
            || merged.unlocked.len() != self.data.unlocked.len()
            || merged
                .unlocked
                .iter()
                .any(|(k, &v)| self.data.unlocked.get(k) != Some(&v));
        if !changed {
            return false;
        }
        for (k, &v) in &merged.counters {
            self.data.counters.insert(k.clone(), v);
        }
        for (k, &v) in &merged.unlocked {
            self.data.unlocked.insert(k.clone(), v);
        }
        self.data.streak_day = merged.streak_day.clone();
        self.save();
        true
    }

    fn save(&mut self) {
        let Some(ref path) = self.path else {
            return;
        };
        if (self.read_only_check)() {
            return;
        }
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
            && let Err(e) = SecurityGuards::ensure_private_directory(parent)
        {
            Diag::log(&format!("Couldn't save achievements: {e}"));
            return;
        }
        let json = match serde_json::to_string(&self.data) {
            Ok(j) => j,
            Err(e) => {
                Diag::log(&format!("Couldn't save achievements: {e}"));
                return;
            }
        };
        if let Err(e) = SecurityGuards::write_private_text(path, &json) {
            Diag::log(&format!("Couldn't save achievements: {e}"));
            return;
        }
        if let Some(cb) = self.on_changed.as_mut() {
            cb();
        }
    }
}

fn format_date(dt: DateTime) -> String {
    format!("{:04}-{:02}-{:02}", dt.year(), dt.month(), dt.day())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn always_read_only() -> bool {
        true
    }

    #[test]
    fn finding_her_unlocks_one_achievement_once() {
        let mut book = AchievementBook::new(None);
        let first: Vec<_> = book
            .set_at(AchievementBook::VERITY, 1, 1_700_000_000)
            .into_iter()
            .map(|a| a.id)
            .collect();
        assert_eq!(first, vec!["verity"]);
        assert!(book.set_at(AchievementBook::VERITY, 1, 1_700_000_001).is_empty());
        assert!(
            AchievementBook::ALL
                .iter()
                .any(|a| a.id == "verity" && a.glyph == "\u{E76E}")
        );
    }

    #[test]
    fn all_22_achievements_and_18_counters_metadata_and_uniqueness() {
        assert_eq!(AchievementBook::ALL.len(), 22);
        let mut ids = HashSet::new();
        let mut used_counters = HashSet::new();
        for a in AchievementBook::ALL {
            assert!(ids.insert(a.id), "duplicate id {}", a.id);
            assert!(!a.title.is_empty());
            assert!(!a.description.is_empty());
            assert!(!a.glyph.is_empty());
            assert!(a.goal > 0);
            used_counters.insert(a.counter);
        }
        assert_eq!(used_counters.len(), 18);
    }

    #[test]
    fn all_22_achievement_glyphs_match_csharp_and_exist_in_icons_txt() {
        const EXPECTED_GLYPHS: [(&str, &str); 22] = [
            ("friend-1", "\u{E8FA}"),
            ("friends-5", "\u{E716}"),
            ("beam-1", "\u{E724}"),
            ("beam-25", "\u{E7B8}"),
            ("beam-gb", "\u{EDA2}"),
            ("chat-1", "\u{E8BD}"),
            ("chat-100", "\u{E8F2}"),
            ("wave-1", "\u{E76E}"),
            ("stream-1", "\u{E714}"),
            ("stream-60", "\u{E93E}"),
            ("watch-1", "\u{E7B3}"),
            ("timer-10", "\u{E916}"),
            ("reminder-10", "\u{EA8F}"),
            ("notes-1", "\u{E70B}"),
            ("shots-25", "\u{E722}"),
            ("color-10", "\u{E790}"),
            ("songs-100", "\u{E8D6}"),
            ("profile", "\u{E77B}"),
            ("night-owl", "\u{E708}"),
            ("streak-7", "\u{E787}"),
            ("streak-30", "\u{E734}"),
            ("verity", "\u{E76E}"),
        ];

        assert_eq!(AchievementBook::ALL.len(), EXPECTED_GLYPHS.len());

        let icons_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../tools/icon-font/icons.txt");
        let icons_txt = fs::read_to_string(&icons_path)
            .unwrap_or_else(|e| panic!("failed to read {}: {e}", icons_path.display()));
        let available_codepoints: HashSet<u32> = icons_txt
            .lines()
            .filter_map(|line| {
                let trimmed = line.trim();
                if trimmed.is_empty() || trimmed.starts_with('#') {
                    return None;
                }
                let hex = trimmed.split_whitespace().next()?;
                u32::from_str_radix(hex, 16).ok()
            })
            .collect();

        for (achievement, (expected_id, expected_glyph)) in
            AchievementBook::ALL.iter().zip(EXPECTED_GLYPHS.iter())
        {
            assert_eq!(achievement.id, *expected_id);
            assert_eq!(
                achievement.glyph, *expected_glyph,
                "glyph mismatch for {}",
                achievement.id
            );

            let mut chars = achievement.glyph.chars();
            let ch = chars
                .next()
                .unwrap_or_else(|| panic!("empty glyph for {}", achievement.id));
            assert!(
                chars.next().is_none(),
                "expected single scalar glyph for {}",
                achievement.id
            );
            let cp = ch as u32;
            assert!(
                available_codepoints.contains(&cp),
                "glyph U+{cp:04X} for {} missing from tools/icon-font/icons.txt",
                achievement.id
            );
        }
    }

    #[test]
    fn add_and_set_unlock_thresholds_and_multi_unlock() {
        let mut book = AchievementBook::new(None);
        let unlocked_events = Arc::new(AtomicUsize::new(0));
        let counter = Arc::clone(&unlocked_events);
        book.on_unlocked(move |items| {
            counter.fetch_add(items.len(), Ordering::SeqCst);
        });

        let u1 = book.set_at(AchievementBook::FRIENDS, 5, 100);
        let u1_ids: Vec<_> = u1.iter().map(|a| a.id).collect();
        assert_eq!(u1_ids, vec!["friend-1", "friends-5"]);
        assert_eq!(book.unlocked_count(), 2);
        assert_eq!(unlocked_events.load(Ordering::SeqCst), 2);
        assert_eq!(
            book.unlocked_at(&AchievementBook::ALL[0]),
            Some(Timestamp::from_second(100).unwrap())
        );

        // No-op when value unchanged
        assert!(book.set_at(AchievementBook::FRIENDS, 5, 200).is_empty());

        // Lowering counter keeps achievements unlocked permanently
        assert!(book.set_at(AchievementBook::FRIENDS, 2, 300).is_empty());
        assert!(book.is_unlocked_id("friends-5"));
        assert_eq!(book.value(AchievementBook::FRIENDS), 2);

        // Add increments
        assert!(book.add_at(AchievementBook::FILES_SENT, 1, 400).len() == 1);
        assert_eq!(book.value(AchievementBook::FILES_SENT), 1);
    }

    #[test]
    fn used_calculates_consecutive_streaks_resets_on_gap_and_unlocks_night_owl() {
        let mut book = AchievementBook::new(None);
        let day1: DateTime = "2026-11-01T10:00:00".parse().unwrap();
        book.used_at(day1, 1000);
        assert_eq!(book.value(AchievementBook::STREAK), 1);
        assert_eq!(book.streak_day(), Some("2026-11-01"));

        // Same day: no change
        book.used_at("2026-11-01T18:00:00".parse().unwrap(), 1001);
        assert_eq!(book.value(AchievementBook::STREAK), 1);

        // Consecutive days 2..7
        for d in 2..=7 {
            let dt: DateTime = format!("2026-11-{d:02}T10:00:00").parse().unwrap();
            let u = book.used_at(dt, 1000 + d as i64);
            if d == 7 {
                assert_eq!(u.iter().map(|a| a.id).collect::<Vec<_>>(), vec!["streak-7"]);
            } else {
                assert!(u.is_empty());
            }
        }
        assert_eq!(book.value(AchievementBook::STREAK), 7);

        // Gap day -> resets to 1 (streak-7 stays unlocked)
        let gap: DateTime = "2026-11-10T01:59:00".parse().unwrap();
        book.used_at(gap, 2000);
        assert_eq!(book.value(AchievementBook::STREAK), 1);
        assert!(book.is_unlocked_id("streak-7"));
        assert!(!book.is_unlocked_id("night-owl"));

        // Hour 2..=3 unlocks night-owl; hour 4 does not
        let night_2: DateTime = "2026-11-10T02:30:00".parse().unwrap();
        let u = book.used_at(night_2, 2001);
        assert_eq!(u.iter().map(|a| a.id).collect::<Vec<_>>(), vec!["night-owl"]);

        let mut book2 = AchievementBook::new(None);
        book2.used_at("2026-11-10T03:59:59".parse().unwrap(), 3000);
        assert!(book2.is_unlocked_id("night-owl"));

        let mut book3 = AchievementBook::new(None);
        book3.used_at("2026-11-10T04:00:00".parse().unwrap(), 3000);
        assert!(!book3.is_unlocked_id("night-owl"));
    }

    #[test]
    fn saves_atomically_with_0600_recovers_from_corrupt_json_and_respects_read_only() {
        let dir = std::env::temp_dir().join(format!(
            "holm-achievements-test-{}-{}",
            std::process::id(),
            rand::random::<u64>()
        ));
        let path = dir.join("achievements.json");

        let changed_count = Arc::new(AtomicUsize::new(0));
        let cc = Arc::clone(&changed_count);

        {
            let mut book = AchievementBook::new(Some(path.clone()));
            book.on_changed(move || {
                cc.fetch_add(1, Ordering::SeqCst);
            });
            book.set_at(AchievementBook::NOTES, 1, 1_700_000_000);
            book.used_at("2026-11-01T12:00:00".parse().unwrap(), 1_700_000_001);
        }
        assert!(changed_count.load(Ordering::SeqCst) >= 2);

        let raw = fs::read_to_string(&path).unwrap();
        let val: serde_json::Value = serde_json::from_str(&raw).unwrap();
        assert_eq!(val["Counters"]["notes"].as_i64(), Some(1));
        assert_eq!(val["Unlocked"]["notes-1"].as_i64(), Some(1_700_000_000));
        assert_eq!(val["StreakDay"].as_str(), Some("2026-11-01"));

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(&path).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
        }

        // Reloads from disk
        let mut reloaded = AchievementBook::new(Some(path.clone()));
        assert_eq!(reloaded.value(AchievementBook::NOTES), 1);
        assert!(reloaded.is_unlocked_id("notes-1"));

        // Silent import_data
        let imported_unlock_calls = Arc::new(AtomicUsize::new(0));
        let iu = Arc::clone(&imported_unlock_calls);
        reloaded.on_unlocked(move |_| {
            iu.fetch_add(1, Ordering::SeqCst);
        });
        let mut merged = reloaded.export_data();
        merged.counters.insert(AchievementBook::TIMERS.to_string(), 10);
        merged.unlocked.insert("timer-10".to_string(), 555);
        assert!(reloaded.import_data(&merged));
        assert!(!reloaded.import_data(&merged));
        assert_eq!(imported_unlock_calls.load(Ordering::SeqCst), 0);
        assert!(reloaded.is_unlocked_id("timer-10"));

        // Corrupt JSON recovery & literal "null" JSON recovery
        fs::write(&path, "{not valid json").unwrap();
        let recovered = AchievementBook::new(Some(path.clone()));
        assert_eq!(recovered.unlocked_count(), 0);
        let mut corrupt_os = path.as_os_str().to_os_string();
        corrupt_os.push(".corrupt");
        let corrupt_path = PathBuf::from(corrupt_os);
        assert_eq!(fs::read_to_string(&corrupt_path).unwrap(), "{not valid json");

        fs::write(&path, "null").unwrap();
        let null_recovered = AchievementBook::new(Some(path.clone()));
        assert_eq!(null_recovered.unlocked_count(), 0);

        // Read-only guard skips disk writes without touching global AppSettings::set_read_only
        let ro_path = dir.join("readonly.json");
        let mut ro_book = AchievementBook::new(Some(ro_path.clone()));
        ro_book.read_only_check = always_read_only;
        ro_book.set_at(AchievementBook::VERITY, 1, 999);
        assert!(!ro_path.exists());

        // from_maps preserves in-memory state
        let mut counters = BTreeMap::new();
        counters.insert(AchievementBook::SONGS.to_string(), 100);
        let mut unlocked = BTreeMap::new();
        unlocked.insert("songs-100".to_string(), 42);
        let mem_book = AchievementBook::from_maps(counters, unlocked);
        assert_eq!(mem_book.value(AchievementBook::SONGS), 100);
        assert!(mem_book.is_unlocked_id("songs-100"));

        let _ = fs::remove_dir_all(&dir);
    }
}

use std::path::PathBuf;

use jiff::{SignedDuration, Timestamp};
use sha2::{Digest, Sha256};

/// Something copied: a text, or a picture kept as a PNG in Holm's temp folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClipEntry {
    /// Same content, same key: copying it again moves it to the top instead of adding it twice.
    pub key: String,
    pub text: Option<String>,
    pub image_path: Option<PathBuf>,
    pub width: i32,
    pub height: i32,
    pub copied_at: Timestamp,
}

impl ClipEntry {
    pub fn text(text: impl Into<String>, copied_at: Timestamp) -> Self {
        let text = text.into();
        let key = ClipboardHistory::text_key(&text);
        Self {
            key,
            text: Some(text),
            image_path: None,
            width: 0,
            height: 0,
            copied_at,
        }
    }

    pub fn image(
        key: impl Into<String>,
        image_path: impl Into<PathBuf>,
        width: i32,
        height: i32,
        copied_at: Timestamp,
    ) -> Self {
        Self {
            key: key.into(),
            text: None,
            image_path: Some(image_path.into()),
            width,
            height,
            copied_at,
        }
    }

    pub fn is_image(&self) -> bool {
        self.image_path.is_some()
    }
}

/// The last `MAX` things copied, newest first. Kept in memory only:
/// never saved with settings, never logged, never sent.
#[derive(Debug, Clone, Default)]
pub struct ClipboardHistory {
    items: Vec<ClipEntry>,
}

impl ClipboardHistory {
    pub const MAX: usize = 20;
    /// Longer texts are left out: nobody picks a whole book from a list.
    pub const MAX_TEXT_LENGTH: usize = 200_000;
    pub const DEFAULT_PREVIEW_MAX: usize = 90;

    pub fn new() -> Self {
        Self::default()
    }

    pub fn items(&self) -> &[ClipEntry] {
        &self.items
    }

    /// Moves an entry with this key to the top, as if just copied. `false` when there is none.
    pub fn bump(&mut self, key: &str, now: Timestamp) -> bool {
        let Some(idx) = self.items.iter().position(|e| e.key == key) else {
            return false;
        };
        let mut entry = self.items.remove(idx);
        entry.copied_at = now;
        self.items.insert(0, entry);
        true
    }

    /// Adds an entry on top (replacing one with the same key) and returns the ones that fell off the end.
    pub fn add(&mut self, entry: ClipEntry) -> Vec<ClipEntry> {
        let mut gone = Vec::new();
        if let Some(idx) = self.items.iter().position(|e| e.key == entry.key) {
            gone.push(self.items.remove(idx));
        }
        self.items.insert(0, entry);
        while self.items.len() > Self::MAX {
            if let Some(tail) = self.items.pop() {
                gone.push(tail);
            }
        }
        gone
    }

    pub fn remove(&mut self, key: &str) -> Option<ClipEntry> {
        let idx = self.items.iter().position(|e| e.key == key)?;
        Some(self.items.remove(idx))
    }

    pub fn clear(&mut self) -> Vec<ClipEntry> {
        std::mem::take(&mut self.items)
    }

    /// Whether a copied text belongs in the list: not blank, not huge.
    pub fn worth(text: Option<&str>) -> bool {
        let Some(t) = text else {
            return false;
        };
        !t.trim().is_empty() && t.encode_utf16().count() <= Self::MAX_TEXT_LENGTH
    }

    pub fn text_key(text: &str) -> String {
        format!("t:{}", Self::hash_prefix(text.as_bytes()))
    }

    pub fn image_key(pixels: &[u8], width: i32, height: i32) -> String {
        format!("i:{width}x{height}:{}", Self::hash_prefix(pixels))
    }

    fn hash_prefix(data: &[u8]) -> String {
        let digest = Sha256::digest(data);
        let mut out = String::with_capacity(32);
        for b in &digest[..16] {
            use std::fmt::Write;
            let _ = write!(out, "{b:02X}");
        }
        out
    }

    /// How long ago, short: `"now"`, `"4 min"`, `"2 h"`, `"3 d"`.
    pub fn ago(then: Timestamp, now: Timestamp) -> String {
        let age = then.duration_until(now);
        if age < SignedDuration::from_mins(1) {
            return "now".to_string();
        }
        if age < SignedDuration::from_hours(1) {
            return format!("{} min", age.as_mins());
        }
        if age < SignedDuration::from_hours(24) {
            return format!("{} h", age.as_hours());
        }
        format!("{} d", age.as_hours() / 24)
    }

    /// One line for the list: runs of spaces and line breaks become one space, long texts end in `"…"`.
    pub fn preview(text: &str, max: usize) -> String {
        let mut line = String::with_capacity(text.len().min(max + 1));
        let mut count = 0usize;
        let mut space = false;
        for c in text.chars() {
            if c.is_whitespace() || c.is_control() {
                space = count > 0;
                continue;
            }
            if space {
                line.push(' ');
                count += 1;
                space = false;
            }
            line.push(c);
            count += 1;
            if count > max {
                break;
            }
        }
        if count > max {
            let prefix: String = line.chars().take(max).collect();
            format!("{}…", prefix.trim_end())
        } else {
            line
        }
    }

    pub fn preview_default(text: &str) -> String {
        Self::preview(text, Self::DEFAULT_PREVIEW_MAX)
    }
}

/// What to do with a clipboard change, from the formats that apps use to mark private content.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClipVerdict {
    /// Ordinary content: it may go in the history.
    Keep,
    /// The app asked clipboard tools to leave it alone: don't read it, don't keep it.
    Skip,
    /// A password manager's `ExcludeClipboardContentFromMonitorProcessing`: skip it, and it may be wiped later.
    Private,
}

pub struct ClipboardPrivacy;

impl ClipboardPrivacy {
    /// Set by password managers (KeePass, 1Password, Bitwarden ...): clipboard tools must not look at it.
    pub const EXCLUDE_FORMAT: &'static str = "ExcludeClipboardContentFromMonitorProcessing";
    /// The older way of asking clipboard viewers to look away.
    pub const VIEWER_IGNORE_FORMAT: &'static str = "Clipboard Viewer Ignore";
    /// A DWORD; 0 keeps it out of Windows' own clipboard history (Win+V), so out of ours too.
    pub const HISTORY_FORMAT: &'static str = "CanIncludeInClipboardHistory";

    pub fn judge(
        exclude: bool,
        viewer_ignore: bool,
        can_include_in_history: Option<bool>,
    ) -> ClipVerdict {
        if exclude {
            return ClipVerdict::Private;
        }
        if viewer_ignore || can_include_in_history == Some(false) {
            return ClipVerdict::Skip;
        }
        ClipVerdict::Keep
    }
}

/// Wipes a copied password after `AFTER`, but only if the clipboard still holds it: the clipboard's
/// sequence number goes up with every change, so the same number means nobody copied anything since.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ClipboardWipe {
    armed: Option<u32>,
    sequence: u32,
}

impl ClipboardWipe {
    pub const AFTER: SignedDuration = SignedDuration::from_secs(30);

    pub fn new() -> Self {
        Self::default()
    }

    pub fn armed(&self) -> bool {
        self.armed.is_some()
    }

    /// A password was copied; `sequence` is the clipboard's number for it.
    pub fn arm(&mut self, sequence: u32) {
        self.armed = Some(sequence);
    }

    /// Something else was copied: that is no business of ours.
    pub fn disarm(&mut self) {
        self.armed = None;
    }

    /// The clipboard changed: its new number (counts every change Holm is told of).
    pub fn changed(&mut self) -> u32 {
        self.sequence = self.sequence.wrapping_add(1);
        self.sequence
    }

    /// The number of the clipboard's latest change.
    pub fn sequence(&self) -> u32 {
        self.sequence
    }

    /// Whether to wipe now; `true` at most once per password.
    pub fn take_due(&mut self, current_sequence: u32) -> bool {
        let due = self.armed == Some(current_sequence);
        self.armed = None;
        due
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::AppSettings;

    fn make_text(text: &str) -> ClipEntry {
        ClipEntry::text(text, Timestamp::now())
    }

    #[test]
    fn wipe_only_when_nothing_was_copied_since() {
        let mut wipe = ClipboardWipe::new();
        let seq = wipe.changed();
        wipe.arm(seq);
        assert!(wipe.take_due(wipe.sequence()));
        assert!(!wipe.take_due(wipe.sequence()), "once per password");

        let seq = wipe.changed();
        wipe.arm(seq);
        wipe.changed(); // something else copied
        assert!(!wipe.take_due(wipe.sequence()));
    }

    #[test]
    fn newest_comes_first() {
        let mut history = ClipboardHistory::new();
        history.add(make_text("one"));
        history.add(make_text("two"));
        let texts: Vec<_> = history
            .items()
            .iter()
            .filter_map(|e| e.text.as_deref())
            .collect();
        assert_eq!(texts, vec!["two", "one"]);
    }

    #[test]
    fn keeps_the_last_twenty_and_hands_back_the_rest() {
        let mut history = ClipboardHistory::new();
        for i in 0..20 {
            assert!(history.add(make_text(&format!("item {i}"))).is_empty());
        }
        let gone = history.add(make_text("item 20"));
        assert_eq!(history.items().len(), 20);
        assert_eq!(gone.len(), 1);
        assert_eq!(gone[0].text.as_deref(), Some("item 0"));
        assert_eq!(history.items()[0].text.as_deref(), Some("item 20"));
    }

    #[test]
    fn copying_the_same_again_moves_it_up_instead_of_adding_it_twice() {
        let mut history = ClipboardHistory::new();
        history.add(make_text("one"));
        history.add(make_text("two"));
        assert!(history.bump(&ClipboardHistory::text_key("one"), Timestamp::now()));
        let texts: Vec<_> = history
            .items()
            .iter()
            .filter_map(|e| e.text.as_deref())
            .collect();
        assert_eq!(texts, vec!["one", "two"]);
        assert!(!history.bump(&ClipboardHistory::text_key("three"), Timestamp::now()));

        let gone = history.add(make_text("two"));
        assert_eq!(gone.len(), 1);
        let texts: Vec<_> = history
            .items()
            .iter()
            .filter_map(|e| e.text.as_deref())
            .collect();
        assert_eq!(texts, vec!["two", "one"]);
    }

    #[test]
    fn remove_and_clear() {
        let mut history = ClipboardHistory::new();
        history.add(make_text("one"));
        history.add(make_text("two"));
        assert_eq!(
            history
                .remove(&ClipboardHistory::text_key("one"))
                .unwrap()
                .text
                .as_deref(),
            Some("one")
        );
        assert!(history.remove(&ClipboardHistory::text_key("one")).is_none());
        assert_eq!(history.clear().len(), 1);
        assert!(history.items().is_empty());
    }

    #[test]
    fn keys_tell_texts_and_pictures_apart() {
        assert_eq!(
            ClipboardHistory::text_key("a"),
            ClipboardHistory::text_key("a")
        );
        assert_eq!(
            ClipboardHistory::text_key("a"),
            "t:CA978112CA1BBDCAFAC231B39A23DC4D"
        );
        assert_ne!(
            ClipboardHistory::text_key("a"),
            ClipboardHistory::text_key("A")
        );
        let pixels = [1u8, 2, 3, 4];
        assert_eq!(
            ClipboardHistory::image_key(&pixels, 1, 1),
            ClipboardHistory::image_key(&[1, 2, 3, 4], 1, 1)
        );
        assert_ne!(
            ClipboardHistory::image_key(&pixels, 1, 1),
            ClipboardHistory::image_key(&[1, 2, 3, 5], 1, 1)
        );
        assert_ne!(
            ClipboardHistory::image_key(&pixels, 1, 1),
            ClipboardHistory::image_key(&pixels, 2, 1)
        );
        let img = ClipEntry::image(
            ClipboardHistory::image_key(&pixels, 1, 1),
            "/tmp/clip.png",
            1,
            1,
            Timestamp::now(),
        );
        assert!(img.is_image());
        assert!(!make_text("hi").is_image());
    }

    #[test]
    fn only_texts_worth_keeping() {
        assert!(!ClipboardHistory::worth(None));
        assert!(!ClipboardHistory::worth(Some("")));
        assert!(!ClipboardHistory::worth(Some("  \r\n ")));
        assert!(ClipboardHistory::worth(Some("x")));
        assert!(ClipboardHistory::worth(Some(
            &"x".repeat(ClipboardHistory::MAX_TEXT_LENGTH)
        )));
        assert!(!ClipboardHistory::worth(Some(
            &"x".repeat(ClipboardHistory::MAX_TEXT_LENGTH + 1)
        )));
    }

    #[test]
    fn previews_fit_one_line() {
        let cases = [
            ("hello", 90, "hello"),
            (
                "  line one\r\n\r\n  line two\t\tend  ",
                90,
                "line one line two end",
            ),
            ("abcdefghij", 5, "abcde…"),
            ("abc  defghij", 5, "abc d…"),
            ("abcd efghij", 5, "abcd…"),
            ("\0\x01hi\0", 90, "hi"),
            ("abc", 0, "…"),
        ];
        for (text, max, expected) in cases {
            assert_eq!(ClipboardHistory::preview(text, max), expected);
        }
    }

    #[test]
    fn says_how_long_ago() {
        let now: Timestamp = "2026-10-27T12:00:00Z".parse().unwrap();
        let cases = [
            (0, "now"),
            (59, "now"),
            (60, "1 min"),
            (59 * 60 + 59, "59 min"),
            (3600, "1 h"),
            (25 * 3600, "1 d"),
        ];
        for (seconds, expected) in cases {
            assert_eq!(
                ClipboardHistory::ago(now - SignedDuration::from_secs(seconds), now),
                expected
            );
        }
    }

    #[test]
    fn private_content_is_never_kept() {
        assert_eq!(
            ClipboardPrivacy::judge(true, false, None),
            ClipVerdict::Private
        );
        assert_eq!(
            ClipboardPrivacy::judge(true, true, Some(true)),
            ClipVerdict::Private
        );
        assert_eq!(
            ClipboardPrivacy::judge(false, true, None),
            ClipVerdict::Skip
        );
        assert_eq!(
            ClipboardPrivacy::judge(false, false, Some(false)),
            ClipVerdict::Skip
        );
        assert_eq!(
            ClipboardPrivacy::judge(false, false, Some(true)),
            ClipVerdict::Keep
        );
        assert_eq!(
            ClipboardPrivacy::judge(false, false, None),
            ClipVerdict::Keep
        );
    }

    #[test]
    fn settings_from_before_the_clipboard_history_still_load() {
        let old: AppSettings =
            serde_json::from_str(r#"{"Animations":false,"Calculator":false}"#).unwrap();
        assert!(!old.calculator);
        assert!(old.clipboard_history);
    }

    #[test]
    fn the_history_is_never_saved_with_the_settings() {
        let json = serde_json::to_string(&AppSettings::default()).unwrap();
        let stripped = json.replace(r#""ClipboardHistory":true"#, "");
        assert!(!stripped.contains("Clip"));
    }

    #[test]
    fn wipe_tests() {
        let mut wipe = ClipboardWipe::new();
        wipe.arm(41);
        assert!(wipe.armed());
        assert!(wipe.take_due(41));
        assert!(!wipe.armed());

        // Leaves alone whatever was copied since
        wipe.arm(41);
        assert!(!wipe.take_due(42));
        assert!(!wipe.armed());

        // Wipes only once
        wipe.arm(7);
        assert!(wipe.take_due(7));
        assert!(!wipe.take_due(7));

        // Ordinary copies disarm it
        wipe.arm(7);
        wipe.disarm();
        assert!(!wipe.take_due(7));

        // A new password restarts the wait
        wipe.arm(7);
        wipe.arm(9);
        assert!(!ClipboardWipe::new().take_due(9));
        assert!(wipe.take_due(9));

        assert_eq!(ClipboardWipe::AFTER, SignedDuration::from_secs(30));

        let old: AppSettings = serde_json::from_str(r#"{"ClipboardHistory":false}"#).unwrap();
        assert!(!old.clipboard_history);
        assert!(old.clear_passwords);
    }
}

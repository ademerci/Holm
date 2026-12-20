use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};

use super::reminders::{ReminderItem, ReminderParser};

/// What the idle notch shows on its right: the one thing that matters most.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IdleStatus {
    None,
    Reminder,
    Shelf,
}

/// The choices behind the idle notch and the "today" card of the open notch.
pub struct Today;

impl Today {
    /// A reminder this close shows in the idle notch.
    pub const REMINDER_AHEAD: SignedDuration = SignedDuration::from_hours(12);

    /// The next reminder within 12 hours, else what's on the shelf, else nothing.
    pub fn pick(
        next_reminder_utc: Option<Timestamp>,
        now_utc: Timestamp,
        shelf_count: usize,
    ) -> IdleStatus {
        if let Some(due) = next_reminder_utc
            && now_utc.duration_until(due) <= Self::REMINDER_AHEAD
        {
            return IdleStatus::Reminder;
        }
        if shelf_count > 0 {
            IdleStatus::Shelf
        } else {
            IdleStatus::None
        }
    }

    /// The note's card: its first line, and the next one (or how many more there are).
    pub fn note_card(note: Option<&str>) -> (String, String) {
        Self::note_card_with(note, |s| s.to_string())
    }

    /// Localized variant of `note_card` passing template keys through `translate`.
    pub fn note_card_with(
        note: Option<&str>,
        translate: impl Fn(&str) -> String,
    ) -> (String, String) {
        let lines: Vec<&str> = note
            .unwrap_or("")
            .split('\n')
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .collect();
        match lines.len() {
            0 => (translate("Notes"), translate("Jot something down")),
            1 => (lines[0].to_string(), translate("Your note")),
            2 => (lines[0].to_string(), lines[1].to_string()),
            n => {
                let template = translate("{0} · +{1} more");
                let formatted = template
                    .replace("{0}", lines[1])
                    .replace("{1}", &(n - 2).to_string());
                (lines[0].to_string(), formatted)
            }
        }
    }

    /// The reminder card: the next one and when (in the system time zone), or how to add one.
    pub fn reminder_card(next: Option<&ReminderItem>, now_utc: Timestamp) -> (String, String) {
        Self::reminder_card_in_tz(next, now_utc, &TimeZone::system())
    }

    /// Deterministic time-zone variant of `reminder_card`.
    pub fn reminder_card_in_tz(
        next: Option<&ReminderItem>,
        now_utc: Timestamp,
        zone: &TimeZone,
    ) -> (String, String) {
        match next {
            None => (
                "No reminders".to_string(),
                "Add one: 20 min laundry".to_string(),
            ),
            Some(r) => (
                r.text.clone(),
                ReminderParser::describe(r.due, now_utc, zone),
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn now() -> Timestamp {
        "2026-10-27T09:00:00Z".parse().unwrap()
    }

    #[test]
    fn a_reminder_today_comes_first() {
        let now = now();
        assert_eq!(
            Today::pick(Some(now + SignedDuration::from_hours(5)), now, 4),
            IdleStatus::Reminder
        );
        assert_eq!(
            Today::pick(Some(now + SignedDuration::from_hours(12)), now, 0),
            IdleStatus::Reminder
        );
        // Overdue reminder also shows first
        assert_eq!(
            Today::pick(Some(now - SignedDuration::from_mins(5)), now, 2),
            IdleStatus::Reminder
        );
    }

    #[test]
    fn then_the_shelf_then_nothing() {
        let now = now();
        assert_eq!(
            Today::pick(Some(now + SignedDuration::from_hours(48)), now, 3),
            IdleStatus::Shelf
        );
        assert_eq!(Today::pick(None, now, 1), IdleStatus::Shelf);
        assert_eq!(
            Today::pick(Some(now + SignedDuration::from_hours(13)), now, 0),
            IdleStatus::None
        );
        assert_eq!(Today::pick(None, now, 0), IdleStatus::None);
    }

    #[test]
    fn the_note_card_shows_its_first_lines() {
        let cases = [
            (None, "Notes", "Jot something down"),
            (Some("  \n \n"), "Notes", "Jot something down"),
            (Some("Buy oat milk"), "Buy oat milk", "Your note"),
            (Some("Call Lena\n\nBuy oat milk"), "Call Lena", "Buy oat milk"),
            (
                Some("Call Lena\r\nBuy oat milk\r\nBook the train\r\nPack"),
                "Call Lena",
                "Buy oat milk · +2 more",
            ),
        ];
        for (note, title, more) in cases {
            assert_eq!(Today::note_card(note), (title.to_string(), more.to_string()));
        }
        let localized = Today::note_card_with(Some("A\nB\nC\nD"), |k| match k {
            "{0} · +{1} more" => "{0} · +{1} weitere".to_string(),
            other => other.to_string(),
        });
        assert_eq!(localized, ("A".to_string(), "B · +2 weitere".to_string()));
    }

    #[test]
    fn the_reminder_card() {
        let now = now();
        assert_eq!(
            Today::reminder_card(None, now),
            (
                "No reminders".to_string(),
                "Add one: 20 min laundry".to_string()
            )
        );
        let dentist = ReminderItem::new("Dentist", now + SignedDuration::from_mins(30));
        let (title, more) = Today::reminder_card_in_tz(Some(&dentist), now, &TimeZone::UTC);
        assert_eq!(title, "Dentist");
        assert_eq!(
            more,
            ReminderParser::describe(dentist.due, now, &TimeZone::UTC)
        );
    }
}

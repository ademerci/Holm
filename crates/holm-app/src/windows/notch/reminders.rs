//! Reminders going off (`NotchWindow.Reminders.cs` `CheckReminders`/`RemindNow`): one timer is
//! planned for the next one due; on time the alarm rings and a card offers "+10 min" and "OK".
//! Ones missed while the PC was off show as soon as Holm starts.

use std::sync::Arc;

use holm_core::tools::achievements::AchievementBook;
use holm_core::tools::reminders::ReminderItem;
use holm_platform::PlatformServices;
use holm_ui::{MotionScheduler, SurfaceRole, UiEngine};
use jiff::{SignedDuration, Timestamp};

use super::timer::TIMER_DONE_TAG;
use super::{NotchCommand, NotchWindow};
use crate::l10n::{L10n, L10nArg};
use crate::state::{ActiveTool, AppState};

/// The notch tools' own timer range (201+, see `media_eq::TIMER_SLEEP`).
pub const TIMER_REMINDER: u64 = 202;
pub const REMINDER_TAG: &str = "reminder";
pub const BELL_GLYPH: char = '\u{EA8F}';

/// "Reminder · 14:30", "Reminder · 14:30 · and 2 more".
pub fn reminder_subtitle(when: &str, count: usize) -> String {
    if count <= 1 {
        L10n::format("Reminder · {0}", &[L10nArg::from(when)])
    } else {
        L10n::format(
            "Reminder · {0} · and {1} more",
            &[L10nArg::from(when), L10nArg::from(count - 1)],
        )
    }
}

fn local_hh_mm(due: Timestamp) -> String {
    let z = due.to_zoned(jiff::tz::TimeZone::system());
    format!("{:02}:{:02}", z.hour(), z.minute())
}

impl NotchWindow {
    /// Plans the next look for when the next reminder is due (at most 15 min ahead); none while
    /// reminders are off or none wait.
    pub fn arm_reminders(&self, motion: &mut MotionScheduler, reminders_on: bool, now_s: f64) {
        match self.tools.reminders.wait(Timestamp::now()) {
            Some(wait) if reminders_on => {
                let s = wait.as_secs_f64() + 0.05;
                motion.set_timer(TIMER_REMINDER, s, true, now_s);
            }
            _ => motion.set_timer_enabled(TIMER_REMINDER, false, now_s),
        }
    }

    /// Shows what has come due and plans the next look. Also for after a wake. Returns whether
    /// anything went off (the notch needs `apply_state`).
    pub fn check_reminders(
        &mut self,
        engine: &mut UiEngine,
        state: &mut AppState,
        platform: &PlatformServices,
        busy: bool,
        now_s: f64,
    ) -> bool {
        engine.motion.set_timer_enabled(TIMER_REMINDER, false, now_s);
        if !state.settings.reminders {
            return false;
        }
        let now = Timestamp::now();
        let due = self.tools.reminders.take_due(now);
        if !due.is_empty() {
            state.settings.reminder_list = self.tools.reminders.to_settings();
            self.pending_commands.push(NotchCommand::SaveSettings);
            self.remind_now(&due, platform, busy, &mut engine.motion, now_s);
            if self.tools.active_tool == ActiveTool::Reminders
                && let Some(surf) = engine.surfaces.get_mut(&SurfaceRole::OverlayNotch)
            {
                self.tools.rebuild_reminder_rows(&mut surf.scene, &state.look, now);
            }
        }
        self.arm_reminders(&mut engine.motion, true, now_s);
        !due.is_empty()
    }

    fn remind_now(
        &mut self,
        due: &[ReminderItem],
        platform: &PlatformServices,
        busy: bool,
        motion: &mut MotionScheduler,
        now_s: f64,
    ) {
        let Some(first) = due.first() else {
            return;
        };
        holm_core::diag::Diag::log(&format!("Reminder due ({})", due.len()));
        platform.sound.play_alarm();
        {
            let mut book = self.achievements.lock().unwrap_or_else(|e| e.into_inner());
            let _ = book.add(AchievementBook::REMINDERS, due.len() as i64);
        }
        let when = local_hh_mm(first.due);
        if busy {
            // A transfer is showing: don't take its place.
            self.notify.show_peek(&first.text, &when, 10.0, now_s, motion);
            return;
        }
        self.tools.due_reminder = Some(first.text.clone());
        self.notify.show_task_card(
            REMINDER_TAG,
            &first.text,
            &reminder_subtitle(&when, due.len()),
            Some("+10 min"),
            Some("OK"),
            None,
            None,
            None,
            None,
            Some(BELL_GLYPH),
            Some(60.0),
            now_s,
            motion,
            Arc::new(|_, _| {}),
        );
    }

    /// The card of a reminder or of the timer was answered; `false` for any other card.
    pub(crate) fn tool_task_button(
        &mut self,
        idx: usize,
        state: &mut AppState,
        now_s: f64,
        motion: &mut MotionScheduler,
    ) -> bool {
        let tag = match self.notify.active_task_tag() {
            Some(t @ (REMINDER_TAG | TIMER_DONE_TAG)) => t,
            _ => return false,
        };
        // A click that lands as the card appears was meant for what was there before.
        if self
            .notify
            .task
            .as_ref()
            .is_some_and(|t| now_s - t.shown_at_s < 0.6)
        {
            return true;
        }
        let snooze = idx == 0;
        if tag == TIMER_DONE_TAG {
            self.notify.hide_task_with_motion(now_s, motion);
            if snooze {
                self.start_timer(SignedDuration::from_mins(5), motion, now_s);
            }
            return true;
        }
        self.notify.hide_task_with_motion(now_s, motion);
        if let Some(text) = self.tools.due_reminder.take()
            && snooze
        {
            let due = Timestamp::now() + SignedDuration::from_mins(10);
            self.tools.reminders.add(text, due);
            state.settings.reminder_list = self.tools.reminders.to_settings();
            self.pending_commands.push(NotchCommand::SaveSettings);
            self.arm_reminders(motion, state.settings.reminders, now_s);
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn subtitle_counts_the_others() {
        // Other tests switch the language meanwhile: check the numbers, not the words.
        assert!(reminder_subtitle("14:30", 1).contains("14:30"));
        let more = reminder_subtitle("14:30", 3);
        assert!(more.contains("14:30") && more.contains('2'));
    }
}

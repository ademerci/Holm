//! The notch timer (`NotchWindow.Timer.cs`): Right-click › Timer, the open notch's timer row,
//! and the "Timer done" card with "+5 min" and "OK".

use std::sync::Arc;

use holm_core::tools::achievements::AchievementBook;
use holm_core::tools::countdown::Countdown;
use holm_ui::MotionScheduler;
use jiff::{SignedDuration, Timestamp};

use super::NotchWindow;
use super::notify_center::notify_timers::COUNTDOWN_TICK;
use crate::host::MenuItemSpec;
use crate::l10n::L10n;

/// Right-click › Timer lengths (`TimerMinutes`).
pub const TIMER_MINUTES: [i64; 8] = [1, 5, 10, 15, 25, 30, 45, 60];
pub const TIMER_GLYPH: char = '\u{E916}';
pub const TIMER_DONE_TAG: &str = "timer-done";

/// "5 minutes are up", "1 minute is up" (the C# text, not translated there either).
pub fn done_detail(length: SignedDuration) -> String {
    let length = Countdown::describe(length);
    let verb = if length.starts_with("1 ") { " is up" } else { " are up" };
    format!("{length}{verb}")
}

/// Seconds to the moment the shown second changes, so a tick never skips one.
pub fn next_tick_s(left: SignedDuration) -> f64 {
    let ms = left.as_millis().max(0) % 1000;
    (ms as f64 + 15.0) / 1000.0
}

/// What a timer menu item does (`timer_<what>` ids).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TimerMenuPick {
    Start(i64),
    TogglePause,
    Add(i64),
    Stop,
}

impl TimerMenuPick {
    pub fn parse(id: &str) -> Option<Self> {
        let rest = id.strip_prefix("timer_")?;
        match rest {
            "pause" => Some(Self::TogglePause),
            "add1" => Some(Self::Add(1)),
            "add5" => Some(Self::Add(5)),
            "stop" => Some(Self::Stop),
            mins => mins
                .parse::<i64>()
                .ok()
                .filter(|m| TIMER_MINUTES.contains(m))
                .map(Self::Start),
        }
    }
}

/// Timer › 1 minute … 1 hour; while one runs: Pause or Resume, +1 minute, +5 minutes, Stop.
pub fn timer_menu(countdown: Option<&Countdown>, now: Timestamp) -> MenuItemSpec {
    let action = |id: &str, label: String| MenuItemSpec::Action {
        id: id.to_string(),
        label,
        enabled: true,
        checked: None,
    };
    if let Some(cd) = countdown {
        let label = L10n::format_str("Timer · {0}", &[&Countdown::format(cd.remaining(now))]);
        return MenuItemSpec::Submenu {
            label,
            enabled: true,
            items: vec![
                action(
                    "timer_pause",
                    if cd.paused() { "Resume" } else { "Pause" }.to_string(),
                ),
                action("timer_add1", "+1 minute".to_string()),
                action("timer_add5", "+5 minutes".to_string()),
                action("timer_stop", "Stop".to_string()),
            ],
        };
    }
    MenuItemSpec::Submenu {
        label: "Timer".to_string(),
        enabled: true,
        items: TIMER_MINUTES
            .iter()
            .map(|m| {
                action(
                    &format!("timer_{m}"),
                    Countdown::describe(SignedDuration::from_mins(*m)),
                )
            })
            .collect(),
    }
}

impl NotchWindow {
    /// Plans the next tick for when the shown second changes; none while paused or stopped.
    pub(crate) fn schedule_timer_tick(&self, motion: &mut MotionScheduler, now_s: f64) {
        match self.notify.countdown.as_ref() {
            Some(cd) if !cd.paused() => {
                let left = cd.remaining(Timestamp::now());
                motion.set_timer(COUNTDOWN_TICK, next_tick_s(left), true, now_s);
            }
            _ => motion.set_timer_enabled(COUNTDOWN_TICK, false, now_s),
        }
    }

    pub(crate) fn start_timer(&mut self, length: SignedDuration, motion: &mut MotionScheduler, now_s: f64) {
        self.notify.countdown = Countdown::new(length, Timestamp::now()).ok();
        holm_core::diag::Diag::log(&format!("Timer started: {}", Countdown::describe(length)));
        self.schedule_timer_tick(motion, now_s);
    }

    pub(crate) fn stop_timer(&mut self, motion: &mut MotionScheduler, now_s: f64) {
        self.notify.countdown = None;
        self.schedule_timer_tick(motion, now_s);
    }

    /// The open notch's Start/Pause/Resume button: no timer starts five minutes.
    pub(crate) fn toggle_timer_pause(&mut self, motion: &mut MotionScheduler, now_s: f64) {
        let now = Timestamp::now();
        match self.notify.countdown.as_mut() {
            None => return self.start_timer(SignedDuration::from_mins(5), motion, now_s),
            Some(cd) if cd.is_done(now) => self.notify.countdown = None,
            Some(cd) if cd.paused() => cd.resume(now),
            Some(cd) => cd.pause(now),
        }
        self.schedule_timer_tick(motion, now_s);
    }

    /// More time; without a timer it starts one of that length (and its tick).
    pub(crate) fn add_timer_time(&mut self, more: SignedDuration, motion: &mut MotionScheduler, now_s: f64) {
        match self.notify.countdown.as_mut() {
            Some(cd) => cd.add(more, Timestamp::now()),
            None => return self.start_timer(more, motion, now_s),
        }
        self.schedule_timer_tick(motion, now_s);
    }

    pub(crate) fn pick_timer_menu(&mut self, pick: TimerMenuPick, motion: &mut MotionScheduler, now_s: f64) {
        match pick {
            TimerMenuPick::Start(m) => self.start_timer(SignedDuration::from_mins(m), motion, now_s),
            TimerMenuPick::TogglePause => {
                if self.notify.countdown.is_some() {
                    self.toggle_timer_pause(motion, now_s);
                }
            }
            TimerMenuPick::Add(m) => self.add_timer_time(SignedDuration::from_mins(m), motion, now_s),
            TimerMenuPick::Stop => self.stop_timer(motion, now_s),
        }
    }

    /// `COUNTDOWN_TICK`: shows what's left, or ends the timer. Returns whether the notch changed.
    pub fn on_timer_tick(
        &mut self,
        platform: &holm_platform::PlatformServices,
        busy: bool,
        motion: &mut MotionScheduler,
        now_s: f64,
    ) -> bool {
        let Some(cd) = self.notify.countdown.as_ref() else {
            motion.set_timer_enabled(COUNTDOWN_TICK, false, now_s);
            return false;
        };
        if !cd.is_done(Timestamp::now()) {
            self.schedule_timer_tick(motion, now_s);
            return true;
        }
        let length = cd.length();
        self.notify.countdown = None;
        motion.set_timer_enabled(COUNTDOWN_TICK, false, now_s);
        holm_core::diag::Diag::log("Timer done");
        platform.sound.play_alarm();
        {
            let mut book = self.achievements.lock().unwrap_or_else(|e| e.into_inner());
            let _ = book.add(AchievementBook::TIMERS, 1);
        }
        if busy {
            // A transfer is showing: don't take its place.
            self.notify
                .show_peek("Timer done", &Countdown::describe(length), 8.0, now_s, motion);
        } else {
            self.notify.show_task_card(
                TIMER_DONE_TAG,
                "Timer done",
                &done_detail(length),
                Some("+5 min"),
                Some("OK"),
                None,
                None,
                None,
                None,
                Some(TIMER_GLYPH),
                Some(30.0),
                now_s,
                motion,
                Arc::new(|_, _| {}),
            );
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn menu_ids_round_trip() {
        assert_eq!(TimerMenuPick::parse("timer_25"), Some(TimerMenuPick::Start(25)));
        assert_eq!(TimerMenuPick::parse("timer_7"), None);
        assert_eq!(TimerMenuPick::parse("timer_pause"), Some(TimerMenuPick::TogglePause));
        assert_eq!(TimerMenuPick::parse("timer_add5"), Some(TimerMenuPick::Add(5)));
        assert_eq!(TimerMenuPick::parse("timer_stop"), Some(TimerMenuPick::Stop));
        assert_eq!(TimerMenuPick::parse("timer"), None);
        let MenuItemSpec::Submenu { items, .. } = timer_menu(None, Timestamp::now()) else {
            panic!("submenu");
        };
        assert_eq!(items.len(), TIMER_MINUTES.len());
    }

    #[test]
    fn done_text_and_tick() {
        assert_eq!(done_detail(SignedDuration::from_mins(1)), "1 minute is up");
        assert_eq!(done_detail(SignedDuration::from_mins(5)), "5 minutes are up");
        assert!((next_tick_s(SignedDuration::from_millis(4_250)) - 0.265).abs() < 1e-9);
    }
}

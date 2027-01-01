//! Reminders (`tools.md` G1 to G3, H1, H2; TLA-024 to TLA-027, TLA-032). Times are `Wall` ms; the zone comes in as
//! `offset_at(wall) -> minutes`.

mod parse;

pub use parse::{Parsed, parse};

use crate::common::{HOUR, MINUTE, local};
use std::collections::HashSet;

/// Longest input, in UTF-16 code units.
pub const MAX_INPUT: usize = 200;
/// "+10 min" of the card.
pub const SNOOZE: i64 = 10 * MINUTE;
/// `Tools(ReminderCheck)` period.
pub const CHECK_EVERY: i64 = 15 * MINUTE;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reminder {
    pub id: [u8; 16],
    pub text: String,
    pub due: i64,
}

/// The id as written in `ReminderList`: 32 lower-case hex.
pub fn id_text(id: &[u8; 16]) -> String {
    id.iter().map(|b| format!("{b:02x}")).collect()
}

/// Sorted by due time, then id (G2).
pub fn sort(list: &mut [Reminder]) {
    list.sort_by_key(|r| (r.due, r.id));
}

/// "When" of G2; the core writes the text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum When {
    InMinutes(i64),
    Today(i64, i64),
    Tomorrow(i64, i64),
    /// Weekday (0 is Monday), hour, minute.
    Weekday(u8, i64, i64),
}

pub fn when(due: i64, now: i64, offset_at: &dyn Fn(i64) -> i32) -> When {
    let left = due - now;
    if left > 0 && left < HOUR {
        return When::InMinutes(((left + MINUTE - 1) / MINUTE).max(1));
    }
    let d = local(due, offset_at);
    let n = local(now, offset_at);
    match d.days - n.days {
        0 => When::Today(d.hour, d.minute),
        1 if left > 0 => When::Tomorrow(d.hour, d.minute),
        _ => When::Weekday(d.weekday, d.hour, d.minute),
    }
}

/// The due reminders not yet rung in this run, earliest first (G3 step 3).
pub fn due_now<'a>(list: &'a [Reminder], rung: &HashSet<[u8; 16]>, now: i64) -> Vec<&'a Reminder> {
    let mut v: Vec<&Reminder> = list
        .iter()
        .filter(|r| r.due <= now && !rung.contains(&r.id))
        .collect();
    v.sort_by_key(|r| (r.due, r.id));
    v
}

/// Where `Tools(ReminderDue)` is armed: the earliest due time of a reminder not yet rung (G3 step 1).
pub fn next_due(list: &[Reminder], rung: &HashSet<[u8; 16]>) -> Option<i64> {
    list.iter()
        .filter(|r| !rung.contains(&r.id))
        .map(|r| r.due)
        .min()
}

/// The next reminder, overdue first, however far (H2).
pub fn next(list: &[Reminder]) -> Option<&Reminder> {
    list.iter().min_by(|a, b| (a.due, a.id).cmp(&(b.due, b.id)))
}

/// The idle notch's one item (H1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Idle {
    /// Bell and `HH:mm` of this due time.
    Bell(i64),
    /// Shelf icon and count.
    Shelf(usize),
    Nothing,
}

pub fn idle(reminders_on: bool, list: &[Reminder], shelf: usize, now: i64) -> Idle {
    match next(list) {
        Some(r) if reminders_on && r.due - now <= 12 * HOUR => Idle::Bell(r.due),
        _ if shelf > 0 => Idle::Shelf(shelf),
        _ => Idle::Nothing,
    }
}

/// "+10 min" on a card (G3 step 5): the old one goes, a new one with the same text comes.
pub fn snooze(list: &mut Vec<Reminder>, id: &[u8; 16], new_id: [u8; 16], now: i64) -> bool {
    let Some(p) = list.iter().position(|r| &r.id == id) else {
        return false;
    };
    let old = list.remove(p);
    list.push(Reminder {
        id: new_id,
        text: old.text,
        due: now + SNOOZE,
    });
    sort(list);
    true
}

#[cfg(test)]
mod tests;

//! S8: achievements in the hub's state; the rules are `holm_tools::achievements`.

use super::{C, Card, Counter, Effect, Raised, State, TimerKey, raise};
use crate::common::Mono;
use crate::scheduler::Due;
use holm_tools::achievements::{Trophies, Use};

const SAVE_MS: u64 = 5_000;

pub fn to_file(t: &Trophies) -> holm_account::section::Trophies {
    holm_account::section::Trophies {
        counters: t.counters.clone(),
        unlocked: t.unlocked.clone(),
        streak_day: t.streak_day.clone(),
    }
}

pub fn from_file(t: holm_account::section::Trophies) -> Trophies {
    Trophies {
        counters: t.counters,
        unlocked: t.unlocked,
        streak_day: t.streak_day,
    }
}

impl State {
    fn now_s(c: &C) -> i64 {
        c.now.wall.0.div_euclid(1000)
    }

    fn popups(&self) -> bool {
        self.settings
            .bools
            .get("AchievementPopups")
            .copied()
            .unwrap_or(true)
    }

    /// S8.3 on `Started` and `NotchOpened`.
    pub(super) fn used(&mut self, c: &mut C) {
        let u = Use::at(c.now.wall.0, self.offset_min);
        match &mut self.trophies {
            Some(t) => {
                self.unsaved.used(u);
                if t.used(u) {
                    self.changed(c, false, true);
                }
            }
            None => self.waiting.used(u),
        }
    }

    pub(super) fn counter(&mut self, c: &mut C, f: Counter) {
        match &mut self.trophies {
            Some(t) => {
                self.unsaved.fact(&f);
                if t.apply(&f) {
                    self.changed(c, f.quiet(), !f.friends_only());
                }
            }
            None => self.waiting.fact(&f),
        }
    }

    /// S8.4 after a change of a counter or the streak day.
    fn changed(&mut self, c: &mut C, quiet: bool, kept: bool) {
        let now = Self::now_s(c);
        let new = self
            .trophies
            .as_mut()
            .map(|t| t.unlock(now))
            .unwrap_or_default();
        for id in &new {
            if !quiet {
                self.loud(c, id);
            }
        }
        if !new.is_empty() {
            self.count(c);
        }
        self.trophies_changed(c, kept);
    }

    fn count(&self, c: &mut C) {
        if let Some(t) = &self.trophies {
            raise(c, Raised::AchievementCount(t.count()));
        }
    }

    fn trophies_changed(&mut self, c: &mut C, kept: bool) {
        raise(c, Raised::TrophiesChanged { kept });
        if !self.save_armed {
            self.save_armed = true;
            c.arm(
                TimerKey::SaveTrophies,
                Due::mono(Mono(c.now.mono.0 + SAVE_MS), 0),
            );
        }
    }

    fn loud(&mut self, c: &mut C, id: &'static str) {
        raise(c, Raised::AchievementUnlocked(id));
        if self.popups() {
            self.pending_cards.push(id);
            self.send_card(c);
        }
    }

    /// S8.5: one card holding every pending unlock; before `NotchReady` they only collect.
    pub(super) fn send_card(&mut self, c: &mut C) {
        if self.notch_ready && !self.pending_cards.is_empty() {
            c.emit(Effect::Card(Card::of(&self.pending_cards)));
        }
    }

    pub(super) fn save_trophies(&mut self, c: &mut C) {
        self.save_armed = false;
        if let Some(t) = &self.trophies {
            c.emit(Effect::SaveTrophies(holm_account::section::write_trophies(
                &to_file(t),
            )));
        }
    }

    /// S8.1.
    pub(super) fn trophies_loaded(&mut self, c: &mut C, file: Option<Trophies>) {
        let Some(file) = file else {
            if self.trophies.is_none() {
                self.trophies_failed = true;
            }
            return;
        };
        self.trophies_failed = false;
        let now = Self::now_s(c);
        let mut loud = Vec::new();
        match self.trophies.take() {
            None => {
                let mut t = file;
                t.unlock(now);
                std::mem::take(&mut self.waiting).replay(&mut t, now, false, |id, l| {
                    if l {
                        loud.push(id);
                    }
                });
                self.trophies = Some(t);
            }
            Some(mem) => {
                // A second `Loaded`: the file, the earlier unlock times and later day of memory, then `Unsaved` quietly.
                let mut t = file;
                for (id, at) in &mem.unlocked {
                    match t.unlocked.iter_mut().find(|e| e.0 == *id) {
                        Some(e) => e.1 = e.1.min(*at),
                        None => t.unlocked.push((id.clone(), *at)),
                    }
                }
                let day = t.streak_day.take();
                t.streak_day = match (day, mem.streak_day) {
                    (Some(a), Some(b)) => Some(a.max(b)),
                    (a, b) => a.or(b),
                };
                self.unsaved.clone().replay(&mut t, now, true, |_, _| {});
                t.unlock(now);
                self.trophies = Some(t);
            }
        }
        for id in loud {
            self.loud(c, id);
        }
        self.count(c);
        self.trophies_changed(c, false);
    }

    /// S8.7: merged by the same three rules, quietly; ignored unless loaded.
    pub(super) fn trophies_synced(&mut self, c: &mut C, merged: Trophies) {
        let Some(t) = &mut self.trophies else { return };
        t.merge(&merged);
        if !t.unlock(Self::now_s(c)).is_empty() {
            self.count(c);
        }
        self.trophies_changed(c, false);
    }
}

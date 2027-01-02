//! Achievements of `hub.md` S8 (HUB-024, HUB-025): the 22 of the chapter's table, the counters, the streak and
//! night owl, unlocking, the facts that wait before the file loads, the merge of a sync and the order of the page.
//! The area `hub` of `holm-core` owns the state and calls these pure functions.

use holm_base::time::day_text;
use std::collections::BTreeMap;

/// One row of `features/hub.md`, *Achievements*.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Def {
    pub id: &'static str,
    pub title: &'static str,
    pub description: &'static str,
    pub counter: &'static str,
    pub goal: i64,
    pub colour: u32,
    pub icon: u32,
}

const FRIENDS: u32 = 0xFF375F;
const BEAM: u32 = 0x0A84FF;
const CHAT: u32 = 0x30D158;
const STREAM: u32 = 0xFF453A;
const TIME: u32 = 0xFF9F0A;
const SHOTS: u32 = 0x32ADE6;
const SONGS: u32 = 0x5E5CE6;
const STREAK: u32 = 0xFFC43D;

macro_rules! def {
    ($id:literal, $t:literal, $d:literal, $c:literal, $g:expr, $col:expr, $i:expr) => {
        Def {
            id: $id,
            title: $t,
            description: $d,
            counter: $c,
            goal: $g,
            colour: $col,
            icon: $i,
        }
    };
}

/// The chapter's table, in its order (the "table order" of S8.6).
pub const TABLE: [Def; 22] = [
    def!(
        "friend-1",
        "Better together",
        "Add your first friend",
        "friends",
        1,
        FRIENDS,
        0xE8FA
    ),
    def!(
        "friends-5",
        "Squad",
        "Have five friends",
        "friends",
        5,
        FRIENDS,
        0xE716
    ),
    def!(
        "beam-1",
        "Beam me up",
        "Send your first file",
        "files-sent",
        1,
        BEAM,
        0xE724
    ),
    def!(
        "beam-25",
        "Courier",
        "Send 25 files",
        "files-sent",
        25,
        BEAM,
        0xE7B8
    ),
    def!(
        "beam-gb",
        "Heavy lifter",
        "Send 1 GB in total",
        "mb-sent",
        1024,
        BEAM,
        0xEDA2
    ),
    def!(
        "chat-1",
        "Say hi",
        "Send your first chat message",
        "messages",
        1,
        CHAT,
        0xE8BD
    ),
    def!(
        "chat-100",
        "Chatterbox",
        "Send 100 chat messages",
        "messages",
        100,
        CHAT,
        0xE8F2
    ),
    def!(
        "wave-1",
        "Hello there",
        "Wave at a friend",
        "waves",
        1,
        CHAT,
        0xE76E
    ),
    def!(
        "stream-1",
        "Going live",
        "Stream your screen to a friend",
        "streams",
        1,
        STREAM,
        0xE714
    ),
    def!(
        "stream-60",
        "Broadcaster",
        "Stream for an hour in total",
        "stream-minutes",
        60,
        STREAM,
        0xE93E
    ),
    def!(
        "watch-1",
        "Front row",
        "Watch a friend's stream",
        "watched",
        1,
        STREAM,
        0xE7B3
    ),
    def!(
        "timer-10",
        "On the clock",
        "Finish 10 timers",
        "timers",
        10,
        TIME,
        0xE916
    ),
    def!(
        "reminder-10",
        "Never forget",
        "Have 10 reminders ring on time",
        "reminders",
        10,
        TIME,
        0xEA8F
    ),
    def!(
        "notes-1",
        "Note to self",
        "Write a note in the notch",
        "notes",
        1,
        TIME,
        0xE70B
    ),
    def!(
        "shots-25",
        "Snap happy",
        "Take 25 screenshots",
        "screenshots",
        25,
        SHOTS,
        0xE722
    ),
    def!(
        "color-10",
        "Color nerd",
        "Pick 10 colors from the screen",
        "colors",
        10,
        SHOTS,
        0xE790
    ),
    def!(
        "songs-100",
        "Soundtrack",
        "Play 100 songs",
        "songs",
        100,
        SONGS,
        0xE8D6
    ),
    def!(
        "profile",
        "That's me",
        "Give yourself a profile picture",
        "profile-picture",
        1,
        SONGS,
        0xE77B
    ),
    def!(
        "night-owl",
        "Night owl",
        "Use Holm between 2 and 4 at night",
        "night",
        1,
        SONGS,
        0xE708
    ),
    def!(
        "streak-7",
        "Regular",
        "Use Holm 7 days in a row",
        "streak",
        7,
        STREAK,
        0xE787
    ),
    def!(
        "streak-30",
        "Part of the furniture",
        "Use Holm 30 days in a row",
        "streak",
        30,
        STREAK,
        0xE734
    ),
    def!(
        "verity",
        "Verity",
        "Invite Verity into your notch on Settings › General",
        "verity",
        1,
        STREAK,
        0xE76E
    ),
];

pub fn def(id: &str) -> Option<&'static Def> {
    TABLE.iter().find(|d| d.id == id)
}

/// `achievements.json` (`formats-files.md` 9) in memory; unknown names are kept in their place.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Trophies {
    pub counters: Vec<(String, i64)>,
    pub unlocked: Vec<(String, i64)>,
    pub streak_day: Option<String>,
}

fn get(list: &[(String, i64)], k: &str) -> Option<i64> {
    list.iter().find(|e| e.0 == k).map(|e| e.1)
}

fn put(list: &mut Vec<(String, i64)>, k: &str, v: i64) -> bool {
    match list.iter_mut().find(|e| e.0 == k) {
        Some(e) if e.1 == v => false,
        Some(e) => {
            e.1 = v;
            true
        }
        None => {
            list.push((k.to_owned(), v));
            true
        }
    }
}

/// A counter fact of S8.2. "Add" adds, "set" replaces.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Fact {
    FriendsCount {
        n: i64,
        quiet: bool,
    },
    ProfilePictureSaved {
        quiet: bool,
    },
    Sent {
        files: i64,
        mib: i64,
    },
    MessageCounted,
    WaveCounted,
    WentLive,
    StreamedMinutes(i64),
    FirstPictureWatched,
    /// `Counted(name, n)` of tools, outside, media and winter.
    Counted(String, i64),
}

enum Move {
    Add(&'static str, i64),
    Set(&'static str, i64, bool),
}

impl Fact {
    fn moves(&self) -> Vec<Move> {
        match self {
            Fact::FriendsCount { n, quiet } => vec![Move::Set("friends", *n, *quiet)],
            Fact::ProfilePictureSaved { quiet } => vec![Move::Set("profile-picture", 1, *quiet)],
            Fact::Sent { files, mib } => {
                vec![Move::Add("files-sent", *files), Move::Add("mb-sent", *mib)]
            }
            Fact::MessageCounted => vec![Move::Add("messages", 1)],
            Fact::WaveCounted => vec![Move::Add("waves", 1)],
            Fact::WentLive => vec![Move::Add("streams", 1)],
            Fact::StreamedMinutes(n) => vec![Move::Add("stream-minutes", *n)],
            Fact::FirstPictureWatched => vec![Move::Add("watched", 1)],
            Fact::Counted(name, n) => match name.as_str() {
                "notes" => vec![Move::Set("notes", 1, false)],
                "timers" => vec![Move::Add("timers", *n)],
                "reminders" => vec![Move::Add("reminders", *n)],
                "colors" => vec![Move::Add("colors", *n)],
                "screenshots" => vec![Move::Add("screenshots", *n)],
                "songs" => vec![Move::Add("songs", *n)],
                "verity" => vec![Move::Set("verity", 1, false)],
                _ => Vec::new(),
            },
        }
    }

    /// True for a fact whose unlocks are quiet (S8.4).
    pub fn quiet(&self) -> bool {
        matches!(
            self,
            Fact::FriendsCount { quiet: true, .. } | Fact::ProfilePictureSaved { quiet: true }
        )
    }

    /// Only the `friends` counter: no `KeptChanged` (hub.md *Inputs and outputs*).
    pub fn friends_only(&self) -> bool {
        matches!(self, Fact::FriendsCount { .. })
    }
}

/// One use of Holm for S8.3: the local day (days since 1970) and whether it was 02:00 to 03:59.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Use {
    pub day: i64,
    pub night: bool,
}

impl Use {
    /// `wall_ms` and the local offset in minutes at that instant.
    pub fn at(wall_ms: i64, offset_min: i32) -> Use {
        let local = wall_ms + i64::from(offset_min) * 60_000;
        let day = local.div_euclid(86_400_000);
        let hour = local.rem_euclid(86_400_000) / 3_600_000;
        Use {
            day,
            night: (2..4).contains(&hour),
        }
    }
}

impl Trophies {
    pub fn counter(&self, name: &str) -> i64 {
        get(&self.counters, name).unwrap_or(0)
    }

    pub fn unlocked_at(&self, id: &str) -> Option<i64> {
        get(&self.unlocked, id)
    }

    /// Applies a fact; true when a counter changed.
    pub fn apply(&mut self, f: &Fact) -> bool {
        let mut changed = false;
        for m in f.moves() {
            changed |= match m {
                Move::Add(_, 0) => false,
                Move::Add(k, n) => {
                    let v = self.counter(k).saturating_add(n);
                    put(&mut self.counters, k, v)
                }
                Move::Set(k, v, _) => put(&mut self.counters, k, v),
            };
        }
        changed
    }

    /// S8.3 for one use; true when something changed.
    pub fn used(&mut self, u: Use) -> bool {
        let today = day_text(u.day);
        let mut changed = false;
        if self.streak_day.as_deref() != Some(today.as_str()) {
            let streak = if self.streak_day.as_deref() == Some(day_text(u.day - 1).as_str()) {
                self.counter("streak").saturating_add(1)
            } else {
                1
            };
            put(&mut self.counters, "streak", streak);
            self.streak_day = Some(today);
            changed = true;
        }
        if u.night {
            changed |= put(&mut self.counters, "night", 1);
        }
        changed
    }

    /// S8.4: every achievement whose goal is reached and not yet unlocked gets `now_s`; the new ids in table order.
    pub fn unlock(&mut self, now_s: i64) -> Vec<&'static str> {
        let mut new = Vec::new();
        for d in &TABLE {
            if self.unlocked_at(d.id).is_none() && self.counter(d.counter) >= d.goal {
                self.unlocked.push((d.id.to_owned(), now_s));
                new.push(d.id);
            }
        }
        new
    }

    /// The number of the 22 unlocked; unknown ids are not counted (S8.1).
    pub fn count(&self) -> usize {
        TABLE
            .iter()
            .filter(|d| self.unlocked_at(d.id).is_some())
            .count()
    }

    /// S8.7 and ACC-014: higher counter, earlier unlock, later streak day win.
    pub fn merge(&mut self, other: &Trophies) {
        for (k, v) in &other.counters {
            let mine = get(&self.counters, k);
            if mine.is_none_or(|m| *v > m) {
                put(&mut self.counters, k, *v);
            }
        }
        for (k, v) in &other.unlocked {
            let mine = get(&self.unlocked, k);
            if mine.is_none_or(|m| *v < m) {
                put(&mut self.unlocked, k, *v);
            }
        }
        self.streak_day = later_day(self.streak_day.take(), other.streak_day.clone());
    }
}

fn later_day(a: Option<String>, b: Option<String>) -> Option<String> {
    match (a, b) {
        (Some(a), Some(b)) => Some(if b > a { b } else { a }),
        (a, b) => a.or(b),
    }
}

/// Facts that came while the file was not loaded (S8.1), also `Unsaved` of a second `Loaded`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Waiting {
    sums: BTreeMap<&'static str, i64>,
    /// Per set counter: the last quiet value, and the last loud value that came after it.
    sets: BTreeMap<&'static str, (Option<i64>, Option<i64>)>,
    uses: Vec<Use>,
}

impl Waiting {
    pub fn is_empty(&self) -> bool {
        self.sums.is_empty() && self.sets.is_empty() && self.uses.is_empty()
    }

    pub fn fact(&mut self, f: &Fact) {
        for m in f.moves() {
            match m {
                Move::Add(k, n) => *self.sums.entry(k).or_default() += n,
                Move::Set(k, v, quiet) => {
                    let e = self.sets.entry(k).or_default();
                    if quiet {
                        *e = (Some(v), None);
                    } else {
                        e.1 = Some(v);
                    }
                }
            }
        }
    }

    pub fn used(&mut self, u: Use) {
        if !self.uses.contains(&u) {
            self.uses.push(u);
        }
    }

    /// Step (2) of S8.1: applies the facts to `t`; every unlock goes to `unlock(id, loud)` in order.
    /// `quiet_all` makes every unlock quiet (a second `Loaded`).
    pub fn replay(
        self,
        t: &mut Trophies,
        now_s: i64,
        quiet_all: bool,
        mut unlock: impl FnMut(&'static str, bool),
    ) {
        let mut step = |t: &mut Trophies, loud: bool| {
            for id in t.unlock(now_s) {
                unlock(id, loud && !quiet_all);
            }
        };
        for (k, n) in self.sums {
            let v = t.counter(k).saturating_add(n);
            put(&mut t.counters, k, v);
            step(t, true);
        }
        for (k, (quiet, loud)) in self.sets {
            if let Some(v) = quiet {
                put(&mut t.counters, k, v);
                step(t, false);
            }
            if let Some(v) = loud {
                put(&mut t.counters, k, v);
                step(t, true);
            }
        }
        let mut uses = self.uses;
        uses.sort();
        for u in uses {
            t.used(u);
            step(t, true);
        }
    }
}

/// One tile of the page (S8.6).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tile {
    pub def: &'static Def,
    pub unlocked_at: Option<i64>,
    pub value: i64,
}

/// S8.6: unlocked first, newest first (same second: table order); then by value / goal, highest first, ties in
/// table order.
pub fn tiles(t: &Trophies) -> Vec<Tile> {
    let mut all: Vec<(usize, Tile)> = TABLE
        .iter()
        .enumerate()
        .map(|(i, d)| {
            (
                i,
                Tile {
                    def: d,
                    unlocked_at: t.unlocked_at(d.id),
                    value: t.counter(d.counter).max(0),
                },
            )
        })
        .collect();
    all.sort_by(|(ia, a), (ib, b)| match (a.unlocked_at, b.unlocked_at) {
        (Some(x), Some(y)) => y.cmp(&x).then(ia.cmp(ib)),
        (Some(_), None) => std::cmp::Ordering::Less,
        (None, Some(_)) => std::cmp::Ordering::Greater,
        // value / goal compared without division: a.v * b.g vs b.v * a.g
        (None, None) => (i128::from(b.value) * i128::from(a.def.goal))
            .cmp(&(i128::from(a.value) * i128::from(b.def.goal)))
            .then(ia.cmp(ib)),
    });
    all.into_iter().map(|(_, t)| t).collect()
}

#[cfg(test)]
mod tests;

//! Recipient pace (`chat.md` *Recipient pace*, O3, O4): per recipient inbox and class a bucket of the old
//! receiver's allowance plus the reserve, and `unheard` with its cap.

use super::WEEK;
use crate::pacing::{Bucket, RESERVE};
use std::collections::{HashMap, VecDeque};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Class {
    Msg,
    Group,
    Small,
    List,
}

impl Class {
    pub const ALL: [Class; 4] = [Class::Msg, Class::Group, Class::Small, Class::List];

    /// Bucket capacity, which is also the cap of `unheard`.
    pub fn cap(self) -> u32 {
        match self {
            Class::Msg => 10,
            Class::Group => 12,
            Class::Small => 15,
            Class::List => 2,
        }
    }

    /// The old receiver's refill time plus the reserve.
    pub fn spacing(self) -> i64 {
        RESERVE
            + match self {
                Class::Msg => 3,
                Class::Group | Class::Small => 2,
                Class::List => 1200,
            }
    }

    /// The name in `holm3.json` `Unheard`.
    pub fn name(self) -> &'static str {
        match self {
            Class::Msg => "msg",
            Class::Group => "group",
            Class::Small => "small",
            Class::List => "list",
        }
    }

    pub fn parse(s: &str) -> Option<Class> {
        Class::ALL.into_iter().find(|c| c.name() == s)
    }
}

/// The stored form of one row of `Unheard`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stored {
    pub unheard: u32,
    /// Times of the last posts, oldest first.
    pub posts: Vec<i64>,
}

#[derive(Clone, Debug)]
struct Row {
    bucket: Bucket,
    unheard: u32,
    posts: VecDeque<i64>,
}

impl Row {
    fn new(class: Class, now: i64) -> Row {
        Row {
            bucket: Bucket::new(class.cap(), class.spacing(), now),
            unheard: 0,
            posts: VecDeque::new(),
        }
    }

    fn unheard(&self, now: i64) -> u32 {
        // The relay holds no note for more than 7 days.
        match self.posts.back() {
            Some(t) if now - t > WEEK => 0,
            None => 0,
            _ => self.unheard,
        }
    }
}

/// Why a note cannot go now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wait {
    /// No token: it may go at this time.
    Token(i64),
    /// `unheard` is at the cap: it waits until the recipient is heard (O4).
    Cap,
}

#[derive(Debug, Default)]
pub struct Pace {
    rows: HashMap<(String, Class), Row>,
    heard_at: HashMap<String, i64>,
}

impl Pace {
    fn row(&mut self, to: &str, class: Class, now: i64) -> &mut Row {
        self.rows
            .entry((to.to_owned(), class))
            .or_insert_with(|| Row::new(class, now))
    }

    /// Start: `unheard` from `Unheard`; tokens the smaller of capacity minus `unheard` and what the stored post
    /// times leave of a full bucket.
    pub fn restore(&mut self, to: &str, class: Class, stored: &Stored, now: i64) {
        let first = stored.posts.first().copied().unwrap_or(now);
        let mut b = Bucket::new(class.cap(), class.spacing(), first);
        for t in &stored.posts {
            b.take(*t);
        }
        let mut row = Row {
            bucket: b,
            unheard: stored.unheard,
            posts: stored.posts.iter().copied().collect(),
        };
        let left = row.bucket.left(now);
        let limit = class.cap().saturating_sub(row.unheard(now));
        if left > limit {
            row.bucket.limit(limit, now);
        }
        self.rows.insert((to.to_owned(), class), row);
    }

    /// What to store: post times none older than a full refill, at most a bucket, the newest always.
    pub fn stored(&mut self, to: &str, class: Class, now: i64) -> Stored {
        let row = self.row(to, class, now);
        let full = i64::from(class.cap()) * class.spacing();
        let newest = row.posts.back().copied();
        let mut posts: Vec<i64> = row
            .posts
            .iter()
            .copied()
            .filter(|t| now - t <= full)
            .collect();
        if posts.is_empty()
            && let Some(n) = newest
        {
            posts.push(n);
        }
        Stored {
            unheard: row.unheard(now),
            posts,
        }
    }

    /// May a note of `class` go to `to` now?
    pub fn check(&mut self, to: &str, class: Class, now: i64) -> Result<(), Wait> {
        let row = self.row(to, class, now);
        if row.unheard(now) >= class.cap() {
            return Err(Wait::Cap);
        }
        match row.bucket.next_at(now) {
            t if t <= now => Ok(()),
            t => Err(Wait::Token(t)),
        }
    }

    /// A post starts: take a token, `unheard` + 1.
    pub fn posted(&mut self, to: &str, class: Class, now: i64) {
        let row = self.row(to, class, now);
        row.unheard = row.unheard(now) + 1;
        row.bucket.take(now);
        row.posts.push_back(now);
        while row.posts.len() > class.cap() as usize {
            row.posts.pop_front();
        }
    }

    /// `Later`: the token and the `unheard` count are given back.
    pub fn give_back(&mut self, to: &str, class: Class, now: i64) {
        let row = self.row(to, class, now);
        row.bucket.give_back();
        row.unheard = row.unheard.saturating_sub(1);
        row.posts.pop_back();
    }

    /// The recipient is heard: `unheard` = 0 in every class; a capped class opens with capacity minus `unheard`.
    pub fn heard(&mut self, to: &str, now: i64) {
        self.heard_at.insert(to.to_owned(), now);
        for class in Class::ALL {
            if let Some(row) = self.rows.get_mut(&(to.to_owned(), class)) {
                let u = row.unheard(now);
                if u >= class.cap() {
                    row.bucket.limit(class.cap().saturating_sub(u), now);
                }
                row.unheard = 0;
            }
        }
    }

    /// An own copy of a note to `to` came from my other computer, with its time `t`.
    pub fn copy_seen(&mut self, to: &str, class: Class, t: i64, now: i64) {
        let after = self.heard_at.get(to).is_none_or(|h| t > *h);
        let row = self.row(to, class, now);
        row.bucket.take(now);
        if after {
            row.unheard = row.unheard(now) + 1;
            row.posts.push_back(now);
        }
    }

    pub fn unheard(&mut self, to: &str, class: Class, now: i64) -> u32 {
        self.row(to, class, now).unheard(now)
    }

    /// O4: whether any class of `to` is held by the cap.
    pub fn capped(&mut self, to: &str, now: i64) -> bool {
        Class::ALL
            .into_iter()
            .any(|c| self.row(to, c, now).unheard(now) >= c.cap())
    }
}

//! O1 to O4 (presence) and W1, W2 (waves).

use holm_wire::note::Kind;
use std::collections::{HashMap, VecDeque};

/// O1: a friend is online for 2 min after the last sign of life.
pub const ONLINE: i64 = 120;

/// O1: does this note count as a sign of life? `age` as D4; `waited` never counts.
pub fn is_sign_of_life(kind: Kind, age: i64, waited: bool) -> bool {
    if waited {
        return false;
    }
    match kind {
        Kind::Ping | Kind::Here | Kind::Wave | Kind::Stream | Kind::VideoCall => true,
        Kind::Chat
        | Kind::React
        | Kind::ChatEdit
        | Kind::Waiting
        | Kind::GroupInvite
        | Kind::GroupChat
        | Kind::GroupReact
        | Kind::GroupLeave
        | Kind::GroupChatEdit => age <= 30,
        _ => false,
    }
}

/// Presence of all friends (T4). Lost at the end.
#[derive(Debug, Default)]
pub struct Presence {
    last: HashMap<String, i64>,
    asked: HashMap<String, i64>,
    answered: HashMap<String, i64>,
}

impl Presence {
    pub fn online(&self, key: &str, now: i64) -> bool {
        self.last.get(key).is_some_and(|t| now - t < ONLINE)
    }

    /// A sign of life: `true` when the friend was offline (`FriendOnline`).
    pub fn heard(&mut self, key: &str, now: i64) -> bool {
        let was = self.online(key, now);
        self.last.insert(key.to_string(), now);
        !was
    }

    /// O4: a failed post marks the friend offline at once. `true` if they were online (`FriendOffline`).
    pub fn failed(&mut self, key: &str, now: i64) -> bool {
        let was = self.online(key, now);
        self.last.remove(key);
        was
    }

    /// When the next online friend runs out, for the timer `PresenceEnd`.
    pub fn next_end(&self) -> Option<i64> {
        self.last.values().map(|t| t + ONLINE).min()
    }

    /// `PresenceEnd`: friends whose 2 min ran out (`FriendOffline`).
    pub fn expire(&mut self, now: i64) -> Vec<String> {
        let gone: Vec<String> = self
            .last
            .iter()
            .filter(|(_, t)| now - **t >= ONLINE)
            .map(|(k, _)| k.clone())
            .collect();
        for k in &gone {
            self.last.remove(k);
        }
        gone
    }

    /// O2: nobody is asked more than once a minute (unless `after_run`). Records the ask when allowed.
    pub fn may_ask(&mut self, key: &str, now: i64, after_run: bool) -> bool {
        let ok = after_run || self.asked.get(key).is_none_or(|t| now - t >= 60);
        if ok {
            self.asked.insert(key.to_string(), now);
        }
        ok
    }

    /// O3: `here` at most once per 10 s per friend.
    pub fn may_answer(&mut self, key: &str, now: i64) -> bool {
        let ok = self.answered.get(key).is_none_or(|t| now - t >= 10);
        if ok {
            self.answered.insert(key.to_string(), now);
        }
        ok
    }

    /// B1: a removed friend's presence goes.
    pub fn forget(&mut self, key: &str) {
        self.last.remove(key);
        self.asked.remove(key);
        self.answered.remove(key);
    }
}

/// W1, W2: once per key in 30 s and 20 per hour in all, on the monotonic clock.
#[derive(Debug, Default)]
pub struct Limiter {
    per: HashMap<String, i64>,
    hour: VecDeque<(i64, String)>,
}

impl Limiter {
    /// `Ok` and counted, or `Err(seconds to wait)`.
    pub fn try_take(&mut self, key: &str, now: i64) -> Result<(), i64> {
        while self.hour.front().is_some_and(|(t, _)| now - t >= 3600) {
            self.hour.pop_front();
        }
        if let Some(t) = self.per.get(key)
            && now - t < 30
        {
            return Err(30 - (now - t));
        }
        if self.hour.len() >= 20 {
            return Err(3600 - (now - self.hour[0].0));
        }
        self.per.insert(key.to_string(), now);
        self.hour.push_back((now, key.to_string()));
        Ok(())
    }

    /// W1: on failure the counts are given back, so the user may try again at once.
    pub fn give_back(&mut self, key: &str) {
        self.per.remove(key);
        if let Some(i) = self.hour.iter().rposition(|(_, k)| k == key) {
            self.hour.remove(i);
        }
    }
}

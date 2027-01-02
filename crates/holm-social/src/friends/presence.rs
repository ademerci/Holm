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

impl Presence {
    /// O7: the time of the last sign of life of a friend who is online.
    pub fn last(&self, key: &str, now: i64) -> Option<i64> {
        self.last.get(key).copied().filter(|t| now - t < ONLINE)
    }
}

/// O6: what this computer is doing, as the areas report it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Doing {
    /// Streaming the screen to this many friends.
    pub streaming_to: Option<usize>,
    /// A call in another app (its name); counts only with the switch *Calls*.
    pub call_app: Option<String>,
    pub calls_switch: bool,
    /// A full-screen program in front that is not a browser nor a listed player (program name).
    pub game: Option<String>,
    /// Music playing: (title, artist or else the player).
    pub music: Option<(String, String)>,
    /// A running timer's end (wall seconds).
    pub timer_ends: Option<i64>,
    pub achievements: i32,
}

/// O6: `Y`, `V`, `W` of the own activity (`Z` is kept by the caller), the first that applies.
pub fn activity(d: &Doing, now: i64) -> Option<(String, String, Option<String>)> {
    let cut = |s: &str| holm_base::text::clusters(s).take(80).collect::<String>();
    if let Some(n) = d.streaming_to {
        let to = if n == 1 {
            "to one friend".to_string()
        } else {
            format!("to {n} friends")
        };
        return Some(("stream".into(), "Streaming their screen".into(), Some(to)));
    }
    if let Some(app) = d.call_app.as_ref().filter(|_| d.calls_switch) {
        return Some(("call".into(), "In a call".into(), Some(cut(app))));
    }
    if let Some(g) = &d.game {
        let mut cs = g.chars();
        let g = cs
            .next()
            .map(|f| f.to_uppercase().chain(cs).collect::<String>())
            .unwrap_or_default();
        return Some(("game".into(), cut(&g), None));
    }
    if let Some((title, by)) = &d.music {
        return Some(("music".into(), cut(title), Some(cut(by))));
    }
    if let Some(end) = d.timer_ends.filter(|e| *e > now) {
        let left = end - now;
        let time = if left >= 3600 {
            format!("{}:{:02}:{:02}", left / 3600, left / 60 % 60, left % 60)
        } else {
            format!("{}:{:02}", left / 60, left % 60)
        };
        return Some((
            "timer".into(),
            "On a timer".into(),
            Some(format!("{time} left")),
        ));
    }
    None
}

impl Presence {
    /// O2: when the once-a-minute rule next allows asking this friend.
    pub fn next_ask(&self, key: &str) -> Option<i64> {
        self.asked.get(key).map(|t| t + 60)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn activity_takes_the_first_that_applies_o6() {
        let mut d = Doing {
            music: Some(("Song".into(), "Band".into())),
            game: Some("doom".into()),
            timer_ends: Some(100),
            ..Doing::default()
        };
        assert_eq!(
            activity(&d, 0).unwrap(),
            ("game".into(), "Doom".into(), None)
        );
        d.call_app = Some("Teams".into());
        assert_eq!(
            activity(&d, 0).unwrap().0,
            "game",
            "a call needs the switch Calls"
        );
        d.calls_switch = true;
        assert_eq!(activity(&d, 0).unwrap().1, "In a call");
        d.streaming_to = Some(1);
        assert_eq!(activity(&d, 0).unwrap().2.as_deref(), Some("to one friend"));
        let t = Doing {
            timer_ends: Some(125),
            ..Doing::default()
        };
        assert_eq!(activity(&t, 0).unwrap().2.as_deref(), Some("2:05 left"));
        assert_eq!(activity(&t, 125), None, "a finished timer doesn't count");
        let long = Doing {
            music: Some(("x".repeat(100), "y".into())),
            ..Doing::default()
        };
        assert_eq!(activity(&long, 0).unwrap().1.len(), 80);
    }
}

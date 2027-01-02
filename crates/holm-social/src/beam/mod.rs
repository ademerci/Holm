//! Area `beam` of the Desk (`transfer.md` *State*): send later (L.1 to L.10) and the state table *Waiting send*.
//! The Desk only decides; `Out` carries what the core asks of the Session, the disk and `friends.md`. Time is UTC
//! ticks (100 ns) of the caller's clock, so tests run on fake time.

pub mod desk;
pub mod phone;
pub mod send;
pub mod share;
pub mod slot;
pub mod switch;

use holm_base::time::{Time, Zone};
use holm_wire::transfer::WaitingSend;
use std::collections::{BTreeMap, HashSet};

const S: i64 = 10_000_000;
const MIN: i64 = 60 * S;
const HOUR: i64 = 60 * MIN;

/// Derived row state of a waiting send (state table *Waiting send*).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Row {
    Waiting,
    Due,
    Running,
    Declined,
    Paused,
}

/// How a try started from the queue ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TryEnd {
    Sent,
    /// Any no, also automatic.
    No,
    /// Failed without a no, or cancelled by the user.
    Failed,
    /// L.6: every path was missing when the try started.
    AllGone,
}

/// What the Desk asks for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Out {
    /// `Disk::Save(settings)` with `write_queue` of `Later::queue`.
    Save,
    /// `Disk::DropLater(id)`: deletes `Later/<id>/` and the `Declined` mark.
    DropLater(String),
    /// Mark `id` in `holm3.json` `Declined` (true) or clear it (false).
    MarkDeclined(String, bool),
    /// L.4: start an ordinary new send from P.1 for this entry.
    Start(String),
    /// Cancel the running try of this entry.
    CancelTry(String),
    /// L.3: facts for `friends.md`.
    AskFriend(String),
    TellWaiting(String),
    /// A line for the notch.
    Say(String),
}

/// The waiting list: `SendQueue` plus the `Declined` marks, in memory.
#[derive(Clone, Debug, Default)]
pub struct Later {
    pub queue: Vec<WaitingSend>,
    pub declined: HashSet<String>,
    /// Setting `SendLater`.
    pub on: bool,
    due: Vec<String>,
    running: Option<String>,
    /// Finished try of an entry that must go once it ends (7 days passed while running).
    expire_after: bool,
    tidy_done: bool,
    next_at: i64,
}

fn t(ticks: i64) -> Time {
    Time {
        ticks,
        zone: Zone::Utc,
    }
}

impl Later {
    /// At start (and after a restart): the queue read by `read_queue` and the stored `Declined` ids.
    pub fn new(queue: Vec<WaitingSend>, declined: HashSet<String>, on: bool) -> Later {
        let declined = declined
            .into_iter()
            .filter(|d| queue.iter().any(|e| e.id == *d))
            .collect();
        Later {
            queue,
            declined,
            on,
            ..Later::default()
        }
    }

    pub fn row(&self, id: &str) -> Option<Row> {
        self.queue.iter().find(|e| e.id == id)?;
        Some(if self.running.as_deref() == Some(id) {
            Row::Running
        } else if !self.on {
            Row::Paused
        } else if self.declined.contains(id) {
            Row::Declined
        } else if self.due.iter().any(|d| d == id) {
            Row::Due
        } else {
            Row::Waiting
        })
    }

    /// L.10: the row's two lines.
    pub fn lines(&self, id: &str) -> Option<(String, String)> {
        let e = self.queue.iter().find(|e| e.id == id)?;
        let name = if e.text {
            "a text".to_string()
        } else if e.paths.len() == 1 {
            let p = &e.paths[0];
            p.rsplit(['/', '\\']).next().unwrap_or(p).to_string()
        } else {
            format!("{} files", e.paths.len())
        };
        let second = match self.row(id)? {
            Row::Paused => "Paused (Send later is off)".to_string(),
            Row::Declined => format!("{} declined", e.friend_name),
            _ => "Goes when their Holm is back".to_string(),
        };
        Some((format!("For {}: {name}", e.friend_name), second))
    }

    /// L.2: a new entry (the caller has kept its ZIP or text in `Later/<id>/` already).
    pub fn queue(&mut self, e: WaitingSend) -> Vec<Out> {
        self.queue.push(e);
        vec![Out::Save]
    }

    fn remove(&mut self, id: &str, out: &mut Vec<Out>) {
        self.queue.retain(|e| e.id != id);
        self.due.retain(|d| d != id);
        self.declined.remove(id);
        out.push(Out::DropLater(id.to_string()));
        out.push(Out::Save);
    }

    /// L.4: P2 step 9 is done; `moved` maps old paths to new ones.
    pub fn tidy_done(&mut self, moved: &[(String, String)]) -> Vec<Out> {
        self.tidy_done = true;
        let mut changed = false;
        for e in &mut self.queue {
            for p in &mut e.paths {
                if let Some((_, to)) = moved.iter().find(|(from, _)| from == p) {
                    *p = to.clone();
                    changed = true;
                }
            }
        }
        if changed { vec![Out::Save] } else { vec![] }
    }

    /// L.4: the friend was heard; their waiting, not declined sends become due.
    pub fn friend_heard(&mut self, key: &str) {
        if !self.on {
            return;
        }
        for e in &self.queue {
            if e.friend_key == key
                && !self.declined.contains(&e.id)
                && self.running.as_deref() != Some(&e.id)
                && !self.due.contains(&e.id)
            {
                self.due.push(e.id.clone());
            }
        }
    }

    /// *Don't send*.
    pub fn dont_send(&mut self, id: &str) -> Vec<Out> {
        let mut out = Vec::new();
        if self.running.as_deref() == Some(id) {
            self.running = None;
            out.push(Out::CancelTry(id.to_string()));
        }
        if self.queue.iter().any(|e| e.id == id) {
            self.remove(id, &mut out);
        }
        out
    }

    /// *Try again* on a declined row: due at once, mark cleared.
    pub fn try_again(&mut self, id: &str) -> Vec<Out> {
        if !self.declined.remove(id) {
            return vec![];
        }
        if !self.due.iter().any(|d| d == id) {
            self.due.push(id.to_string());
        }
        self.next_at = 0;
        vec![Out::MarkDeclined(id.to_string(), false)]
    }

    /// L.7: the friend was removed.
    pub fn friend_removed(&mut self, key: &str) -> Vec<Out> {
        let mut out = Vec::new();
        let ids: Vec<(String, String)> = self
            .queue
            .iter()
            .filter(|e| e.friend_key == key)
            .map(|e| (e.id.clone(), e.friend_name.clone()))
            .collect();
        for (id, name) in ids {
            if self.running.as_deref() == Some(&id) {
                self.running = None;
                out.push(Out::CancelTry(id.clone()));
            }
            self.remove(&id, &mut out);
            out.push(Out::Say(format!("Not sent: {name} is no longer a friend")));
        }
        out
    }

    /// L.7 `QueueExpiry`, at start and hourly: 7 days after `QueuedUtc`. A running try goes on to its end.
    pub fn expire(&mut self, now: i64) -> Vec<Out> {
        let mut out = Vec::new();
        let old: Vec<(String, String)> = self
            .queue
            .iter()
            .filter(|e| now - e.queued.ticks >= 7 * 24 * HOUR)
            .map(|e| (e.id.clone(), e.friend_name.clone()))
            .collect();
        for (id, name) in old {
            if self.running.as_deref() == Some(&id) {
                self.expire_after = true;
                continue;
            }
            self.remove(&id, &mut out);
            out.push(Out::Say(format!("Couldn't reach {name} within a week")));
        }
        out
    }

    /// L.8: `SendLater` switched.
    pub fn set_on(&mut self, on: bool) {
        self.on = on;
        if !on {
            self.due.clear();
        }
    }

    /// L.5: the running try ended.
    pub fn try_ended(&mut self, end: TryEnd) -> Vec<Out> {
        let Some(id) = self.running.take() else {
            return vec![];
        };
        let mut out = Vec::new();
        let name = self
            .queue
            .iter()
            .find(|e| e.id == id)
            .map(|e| e.friend_name.clone())
            .unwrap_or_default();
        match end {
            TryEnd::Sent => {
                self.remove(&id, &mut out);
                return out;
            }
            TryEnd::AllGone => {
                self.remove(&id, &mut out);
                out.push(Out::Say(format!("Not sent to {name}: the files are gone")));
                return out;
            }
            TryEnd::No => {
                self.declined.insert(id.clone());
                out.push(Out::MarkDeclined(id.clone(), true));
            }
            TryEnd::Failed => {}
        }
        if std::mem::take(&mut self.expire_after) {
            self.remove(&id, &mut out);
            out.push(Out::Say(format!("Couldn't reach {name} within a week")));
        }
        out
    }

    /// L.3 and L.4 (`QueueAsk`, `QueueNote`, `QueueNext`): called on every timer; `slot_free` is false while the
    /// slot is taken or `NotchCanShow(false)`.
    pub fn tick(&mut self, now: i64, slot_free: bool) -> Vec<Out> {
        let mut out = Vec::new();
        if !self.on {
            return out;
        }
        // L.3: per friend, the oldest not declined entry sets the times.
        let mut friends: BTreeMap<String, (i64, Option<i64>, Option<i64>)> = BTreeMap::new();
        for e in self.queue.iter().filter(|e| !self.declined.contains(&e.id)) {
            let f = friends
                .entry(e.friend_key.clone())
                .or_insert((e.queued.ticks, None, None));
            f.0 = f.0.min(e.queued.ticks);
            f.1 = f.1.max(e.asked.map(|a| a.ticks));
            f.2 = f.2.max(e.noted.map(|n| n.ticks));
        }
        for (key, (oldest, asked, noted)) in friends {
            let every = if now - oldest < 2 * HOUR {
                15 * MIN
            } else {
                HOUR
            };
            if now - asked.unwrap_or(oldest) >= every {
                out.push(Out::AskFriend(key.clone()));
                self.stamp(&key, now, true);
            }
            let note_at = noted.map_or(oldest + 5 * S, |n| n + 6 * HOUR);
            if now >= note_at {
                out.push(Out::TellWaiting(key.clone()));
                self.stamp(&key, now, false);
            }
        }
        if out
            .iter()
            .any(|o| matches!(o, Out::AskFriend(_) | Out::TellWaiting(_)))
        {
            out.push(Out::Save);
        }
        // L.4: one at a time, 30 s apart.
        if self.tidy_done && self.running.is_none() && !self.due.is_empty() && now >= self.next_at {
            self.next_at = now + 30 * S;
            if slot_free {
                let id = self.due.remove(0);
                self.running = Some(id.clone());
                out.push(Out::Start(id));
            }
        }
        out
    }

    fn stamp(&mut self, key: &str, now: i64, ask: bool) {
        for e in self.queue.iter_mut().filter(|e| e.friend_key == key) {
            if ask {
                e.asked = Some(t(now));
            } else {
                e.noted = Some(t(now));
            }
        }
    }
}

/// L.9: whether a friend's `ping` or `waiting` is answered with `here`. `last_here` is when this friend last got one.
pub fn answer_here(
    beam_on: bool,
    is_friend: bool,
    ping: bool,
    age_secs: i64,
    now: i64,
    last_here: Option<i64>,
) -> bool {
    let young = if ping {
        age_secs < 30
    } else {
        age_secs < 24 * 3600
    };
    beam_on && is_friend && young && last_here.is_none_or(|l| now - l >= 10 * S)
}

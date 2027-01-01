//! The Book's lists: incoming and own requests (R2 to R4, R8, T1, T2), invite codes (C1, C7, T3) and names (R4).

use holm_base::text::remove_unsafe;

const DAY: i64 = 86_400;
/// R4, R8: incoming requests are listed 2 days; at most 32.
const IN_MAX: usize = 32;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InRequest {
    pub id: String,
    pub key: String,
    pub name: String,
    /// Arrival time: now minus the relay age (R4).
    pub sent: i64,
    pub by_invite: bool,
}

/// `IncomingFriendRequests`, in arrival order.
#[derive(Debug, Default)]
pub struct Incoming {
    pub list: Vec<InRequest>,
}

impl Incoming {
    /// R4 after the door and the gate. `true` if the request is listed (new or refreshed).
    pub fn add(&mut self, r: InRequest) -> bool {
        if let Some(old) = self
            .list
            .iter_mut()
            .find(|o| o.id == r.id && o.key == r.key)
        {
            old.name = r.name;
            return true;
        }
        if self.list.len() >= IN_MAX {
            if !r.by_invite {
                return false;
            }
            // A request that passed C7 replaces the oldest.
            if let Some(i) = (0..self.list.len()).min_by_key(|&i| self.list[i].sent) {
                self.list.remove(i);
            }
        }
        self.list.push(r);
        true
    }

    /// R6 receiving side: a `cancel-request` from the sender of `id`.
    pub fn cancel(&mut self, id: &str, sender: &str) -> Option<InRequest> {
        let i = self
            .list
            .iter()
            .position(|r| r.id == id && r.key == sender)?;
        Some(self.list.remove(i))
    }

    /// B1, B2: every request of that key goes.
    pub fn drop_key(&mut self, key: &str) {
        self.list.retain(|r| r.key != key);
    }

    /// R8: older than 2 days go; the ids that went (for `CardDone`).
    pub fn expire(&mut self, now: i64) -> Vec<String> {
        let (gone, keep): (Vec<_>, Vec<_>) =
            self.list.drain(..).partition(|r| now - r.sent > 2 * DAY);
        self.list = keep;
        gone.into_iter().map(|r| r.id).collect()
    }

    /// K1: above 32 the newest stay.
    pub fn tidy(&mut self) {
        self.list.sort_by_key(|r| r.sent);
        let extra = self.list.len().saturating_sub(IN_MAX);
        self.list.drain(..extra);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OutState {
    Posting,
    Sent,
    Withdrawing,
}

/// An entry of `PendingFriendRequests` (T1).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OutRequest {
    pub id: String,
    pub key: String,
    pub sent: i64,
    pub by_invite: bool,
    pub state: OutState,
}

impl OutRequest {
    /// R2: listed for 2 days after `sent` (`Hidden` after that).
    pub fn listed(&self, now: i64) -> bool {
        now - self.sent <= 2 * DAY
    }

    /// R2, R8: kept 11 days.
    pub fn kept(&self, now: i64) -> bool {
        now - self.sent <= 11 * DAY
    }

    /// R3: a "yes" or "no" counts only if `R` matches, the entry is at most 11 days old and the sender's key is the
    /// card's.
    pub fn answered_by(&self, r: &str, sender: &str, now: i64) -> bool {
        self.id == r && self.key == sender && self.kept(now)
    }
}

/// An entry of `FriendInvites` as C1 and C7 need it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Invite {
    pub code: String,
    /// Wall seconds.
    pub expires: i64,
}

/// C1: the newest entry with more than 1 hour left, not from before the inbox move when `hide_before` is set
/// (`InboxMove.At`). `None`: a new code is made (C2).
pub fn shown_code(invites: &[Invite], now: i64, hide_before: Option<i64>) -> Option<&Invite> {
    invites
        .iter()
        .filter(|i| i.expires - now > 3600)
        .filter(|i| hide_before.is_none_or(|at| i.expires >= at + 43_080))
        .max_by_key(|i| i.expires)
}

/// C7: the request's `T` and the relay's arrival time are both at most 5 min after the code's expiry and differ
/// by at most 10 min.
pub fn proof_time_ok(t: i64, arrival: i64, expires: i64) -> bool {
    t <= expires + 300 && arrival <= expires + 300 && (t - arrival).abs() <= 600
}

/// R4, R10: two names are the same after cleaning, case ignored.
pub fn same_name(a: &str, b: &str) -> bool {
    let clean = |s: &str| remove_unsafe(s, false, false).trim().to_lowercase();
    let (a, b) = (clean(a), clean(b));
    !a.is_empty() && a == b
}

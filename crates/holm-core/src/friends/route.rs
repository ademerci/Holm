//! Servers S1, S2, S4, S6 to S8 and the start tidying K1 of `friends.md`.

use super::{Book, RELAY};
use holm_social::inbox::fork_host;
use holm_wire::KeyText;
use holm_wire::relay::{TopicKind, topic_kind};

pub const NTFY: &str = "https://ntfy.sh";

/// Where a note to a friend goes (S1: always by HTTPS through the relay area).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Route {
    Relay(String),
    /// S4: the own server.
    Own(String, String),
    /// S6: only with `AllowLegacyNtfy`.
    Ntfy(String),
    /// S2: "{name} must send you a new code." (*text wanted*).
    NewCode,
    /// S2, S7: an untrusted or fork server; nothing is sent, no connection.
    Refused,
}

fn trim(s: &str) -> &str {
    s.trim_end_matches('/')
}

/// Host and port (443 when not written), lower case.
fn host(s: &str) -> Option<String> {
    let rest = s.strip_prefix("https://")?;
    let h = rest.split(['/', '?', '#']).next()?.to_ascii_lowercase();
    if h.is_empty() || h.contains('@') {
        return None;
    }
    Some(if h.contains(':') { h } else { h + ":443" })
}

/// S4: a `FriendsServer` that is safe (HTTPS, no fork host) and neither the relay nor (switch off) ntfy.sh.
// shortcut: the full 6.4 `check_server` lives in holm-net, which the core can't name (findings item 14);
// this keeps its HTTPS and fork rules only. Move 6.4 to holm-base to use it here.
pub fn safe_server(s: &str) -> bool {
    host(s).is_some() && !fork_host(s)
}

pub fn own_server(b: &Book) -> Option<&str> {
    let s = trim(b.own_server.as_deref()?);
    let same = |o: &str| host(s) == host(o);
    (safe_server(s) && !same(RELAY) && (b.legacy_ntfy || !same(NTFY))).then_some(s)
}

/// S8: the server every own card names.
pub fn card_server(b: &Book) -> &str {
    own_server(b).unwrap_or(RELAY)
}

fn any_inbox(i: &str) -> bool {
    (1..=64).contains(&i.len())
        && i.bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-')
}

/// S1, S2, S6, S7: the route of a note to a friend with this card.
pub fn route(b: &Book, server: Option<&str>, inbox: &str) -> Route {
    let server = server.map(trim).filter(|s| !s.is_empty());
    if server.is_some_and(fork_host) {
        return Route::Refused;
    }
    let inbox = inbox.to_string();
    match server {
        Some(NTFY) if b.legacy_ntfy => {
            if any_inbox(&inbox) {
                Route::Ntfy(inbox)
            } else {
                Route::Refused
            }
        }
        None | Some(RELAY) | Some(NTFY) => {
            if topic_kind(&inbox) == Some(TopicKind::Inbox) {
                Route::Relay(inbox)
            } else {
                Route::NewCode
            }
        }
        Some(s) if own_server(b) == Some(s) && any_inbox(&inbox) => {
            Route::Own(s.to_string(), inbox)
        }
        Some(_) => Route::Refused,
    }
}

/// S6: a failed relay post (not `Later`) of these kinds is tried once more on ntfy.sh.
pub fn ntfy_again(b: &Book, kind: holm_wire::note::Kind, friend_on_relay: bool) -> bool {
    use holm_wire::note::Kind::*;
    b.legacy_ntfy
        && friend_on_relay
        && !matches!(
            kind,
            Request | Response | CancelRequest | Files | Stream | VideoCall
        )
}

fn canon(k: &str) -> Option<String> {
    // Both old spellings (standard and URL base64) are read: the standard one is turned into URL form first.
    let url: String = k
        .trim()
        .chars()
        .map(|c| match c {
            '+' => '-',
            '/' => '_',
            c => c,
        })
        .filter(|c| *c != '=')
        .collect();
    KeyText::parse(&url).ok().map(|k| k.as_str().to_string())
}

/// K1: tidies the Book at start. Returns whether anything changed (then it is saved).
/// Entries with an invalid key stay in the file; they are never used.
pub fn tidy(b: &mut Book, now: i64) -> bool {
    let before = format!("{b:?}");
    let own = canon(&b.own_key);
    // Empty and double entries: the last one stays; keys written in canonical form.
    let mut seen = std::collections::HashSet::new();
    let mut kept = Vec::new();
    for mut f in std::mem::take(&mut b.friends).into_iter().rev() {
        if f.key.trim().is_empty() {
            continue;
        }
        match canon(&f.key) {
            Some(k) if Some(&k) == own.as_ref() => continue,
            Some(k) => {
                if !seen.insert(k.clone()) {
                    continue;
                }
                f.key = k;
            }
            None => {}
        }
        kept.push(f);
    }
    kept.reverse();
    b.friends = kept;
    let mut blocked: Vec<(String, String)> = Vec::new();
    for (k, n) in std::mem::take(&mut b.blocked) {
        if let Some(k) = canon(&k)
            && !blocked.iter().any(|(x, _)| *x == k)
        {
            blocked.push((k, n));
        }
    }
    b.blocked = blocked;
    if b.own_server.as_deref().is_some_and(|s| !safe_server(s)) {
        b.own_server = None;
        b.friends_relay = true;
    }
    for u in &mut b.unheard {
        if u.since == 0 {
            u.since = now;
        }
    }
    before != format!("{b:?}")
}

/// P3, P5: what went to a friend not heard from since (`Unheard` in `holm3.json`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Unheard {
    pub key: String,
    /// `card` notes posted since the friend was last heard.
    pub card: u32,
    /// Wall seconds of the newest `card` post.
    pub last_card: i64,
    /// Wall seconds of `waiting` notes within the last 24 h.
    pub waiting: Vec<i64>,
    /// `waiting` notes posted since the friend was last heard.
    pub waiting_unheard: u32,
    /// K1 `FriendsSeen` pairing: set to now when missing.
    pub since: i64,
}

/// P3: at most 2 `card` notes on their way to a friend not heard; the count lapses after 7 days.
pub fn card_may_go(u: Option<&Unheard>, now: i64) -> bool {
    u.is_none_or(|u| u.card < 2 || now - u.last_card > 7 * 86_400)
}

/// P5: one `waiting` per 6 h and at most 4 within 24 h.
pub fn waiting_may_go(u: Option<&Unheard>, now: i64) -> bool {
    let Some(u) = u else { return true };
    let day: Vec<_> = u.waiting.iter().filter(|t| now - **t < 86_400).collect();
    day.len() < 4 && day.iter().all(|t| now - **t >= 6 * 3_600)
}

//! Shared folder `inbox` (`crates.md` M1): the function `door` of `friends.md` D1 to D4, the order of checks for
//! every opened note and its sorting into own computer, friend or stranger.

use crate::pacing::{Arrival, Class, From, Gate, Proof, Verdict};
use holm_wire::note::{Kind, age, in_window, max_age};
use std::collections::{HashMap, HashSet};

/// A group kind's answer from the copy of `GroupsChanged` (D1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GroupAnswer {
    /// Before the first `GroupsChanged` of this run.
    NotYet,
    Member,
    UnknownGroup,
    /// Left, or the sender is not in it.
    Refused,
}

/// What the door knows (read-only), built by the friends area.
#[derive(Clone, Debug, Default)]
pub struct Known {
    pub own_key: String,
    pub device_id: Option<String>,
    pub blocked: HashSet<String>,
    /// Friends' keys and the server of their saved card.
    pub friends: HashMap<String, Option<String>>,
    /// Incoming request ids and their senders, and friends' `AddedByRequestId`, for `cancel-request` (L2).
    pub requests: HashMap<String, String>,
}

/// One opened note as the relay area hands it (`NoteToDoor`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NoteIn {
    pub sender: String,
    pub device: Option<String>,
    pub kind: Kind,
    pub t: i64,
    pub relay_age: i64,
    /// `relay.md` R5: delivered late.
    pub waited: bool,
    /// The replay id is known (handled list or an open ticket).
    pub seen: bool,
    pub ticket: u64,
    /// `R` of a `cancel-request`.
    pub request_id: Option<String>,
    /// C7's verdict for a `request` with `X`.
    pub proof: Proof,
    /// For group kinds.
    pub group: GroupAnswer,
    /// A part of a group list (G4: from a non-member it is a violation at once).
    pub list_part: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Door {
    Drop,
    Queued,
    Pass(From),
}

/// Why a note was dropped, for the log counter (D1: no name, no key).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    Seen,
    Blocked,
    Time,
    Server,
    Silenced,
    Sort,
    Gate,
}

/// S7: a host that contains `holynotch`, or is `elifox.ch` or `62-83-85-236.sslip.io` or under them.
pub fn fork_host(server: &str) -> bool {
    let rest = server.split_once("://").map_or(server, |(_, r)| r);
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    let host = host.rsplit_once('@').map_or(host, |(_, h)| h);
    let host = host
        .split(':')
        .next()
        .unwrap_or("")
        .trim_end_matches('.')
        .to_ascii_lowercase();
    host.contains("holynotch")
        || ["elifox.ch", "62-83-85-236.sslip.io"]
            .iter()
            .any(|f| host == *f || host.ends_with(&format!(".{f}")))
}

fn is_group(kind: Kind) -> bool {
    matches!(
        kind,
        Kind::GroupInvite
            | Kind::GroupChat
            | Kind::GroupReact
            | Kind::GroupLeave
            | Kind::GroupChatEdit
    )
}

/// The receiving class of table L2 for the friends' kinds (chat's kinds pass here and are gated by `chat.md`).
/// Chat's receiving rows (`chat.md` *Sender gate*).
pub fn chat_class(kind: Kind) -> Class {
    match kind {
        Kind::Chat => Class::Msg,
        Kind::GroupChat => Class::Group,
        Kind::React
        | Kind::ChatEdit
        | Kind::GroupReact
        | Kind::GroupChatEdit
        | Kind::GroupLeave => Class::Small,
        _ => Class::Free,
    }
}

pub fn class_of(kind: Kind, from: From, cancel_matches: bool) -> Class {
    match kind {
        Kind::Files | Kind::Stream | Kind::VideoCall => Class::Offer,
        Kind::Ping | Kind::Here | Kind::Waiting => Class::Talk,
        Kind::Profile => Class::Card,
        Kind::Request | Kind::Added if from == From::Friend => Class::Card,
        Kind::Request | Kind::Added => Class::Stranger,
        Kind::CancelRequest if !cancel_matches => Class::Stranger,
        _ => Class::Free,
    }
}

/// D4: the age a note is judged by, and whether its kind is still acted on (L1).
pub fn fresh(kind: Kind, now: i64, t: i64, relay_age: i64) -> bool {
    match (kind, max_age(kind)) {
        (Kind::Request, Some(m)) => (now - t) <= m && relay_age <= m,
        (_, Some(m)) => age(now, t, relay_age) <= m,
        (_, None) => true,
    }
}

/// `door(gate, known, now, note)` of D1: the first check that says no ends it.
pub fn door(gate: &mut Gate, known: &Known, now: i64, note: &NoteIn) -> Result<Door, Why> {
    if note.seen {
        return Err(Why::Seen);
    }
    if known.blocked.contains(&note.sender) {
        return Err(Why::Blocked);
    }
    if !in_window(note.t, now) {
        return Err(Why::Time);
    }
    if let Some(Some(server)) = known.friends.get(&note.sender)
        && fork_host(server)
    {
        return Err(Why::Server);
    }
    if gate.is_silenced(&note.sender, now) {
        return Err(Why::Silenced);
    }
    // D3: sorting.
    let from = if note.sender == known.own_key {
        match &note.device {
            Some(d) if is_device_id(d) && known.device_id.as_deref() != Some(d.as_str()) => {
                From::Own
            }
            _ => return Err(Why::Sort),
        }
    } else if known.friends.contains_key(&note.sender) {
        From::Friend
    } else {
        From::Stranger
    };
    let member = matches!(note.group, GroupAnswer::Member | GroupAnswer::NotYet);
    if from == From::Stranger {
        let ok = match note.kind {
            Kind::Request | Kind::Response | Kind::CancelRequest | Kind::Added => true,
            Kind::GroupChat => member || note.group == GroupAnswer::UnknownGroup,
            k if is_group(k) => member,
            _ => false,
        };
        if !ok {
            if note.list_part && is_group(note.kind) {
                // G4: a part of a group list from someone neither a friend nor in that group: a violation at once.
                gate.violation(&note.sender, now);
                return Err(Why::Gate);
            }
            return Err(Why::Sort);
        }
    }
    let cancel_matches = note
        .request_id
        .as_ref()
        .is_some_and(|r| known.requests.get(r) == Some(&note.sender));
    // Group kinds of a member who is not a friend are treated like a friend's (G2), by chat's rows.
    let (gate_from, class) =
        if is_group(note.kind) || matches!(note.kind, Kind::Chat | Kind::React | Kind::ChatEdit) {
            (
                if from == From::Stranger {
                    From::Friend
                } else {
                    from
                },
                chat_class(note.kind),
            )
        } else {
            (from, class_of(note.kind, from, cancel_matches))
        };
    let catch_up = note.relay_age > 30 && from != From::Stranger;
    let arrival = Arrival {
        from: gate_from,
        class,
        proof: note.proof,
        catch_up,
        ticket: note.ticket,
    };
    match gate.pass(&note.sender, arrival, now) {
        Verdict::Pass => Ok(Door::Pass(from)),
        Verdict::Wait | Verdict::Held => Ok(Door::Queued),
        Verdict::Drop => Err(Why::Gate),
    }
}

/// V1: a device id is 32 lower-case hex.
pub fn is_device_id(d: &str) -> bool {
    d.len() == 32
        && d.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

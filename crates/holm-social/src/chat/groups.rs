//! Groups (`chat.md` *Group*, G1, G4, I7).

use super::{Group, Member};
use holm_data::chats::MAX_GROUPS;
use holm_wire::group::GroupList;

/// Members of a new group or after adding (question 12); lists that came may hold 16.
pub const MAX_NEW: usize = 12;
pub const MAX_ACCEPTED: usize = 16;
/// Version jump accepted from a list (CHT-014).
pub const MAX_JUMP: i64 = 100;

/// The local state of a group, derived (*Group*).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Local {
    Active,
    Orphaned,
}

pub fn local(g: &Group, me: &str) -> Local {
    if g.members.iter().any(|m| m.key == me) {
        Local::Active
    } else {
        Local::Orphaned
    }
}

/// Who sent a list, as the door sorted them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sender {
    Own,
    Friend,
    Other,
}

/// What I7 did with a complete list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    Ignored,
    /// Rule 3: a new group from a friend while 64 exist ("{name} added you to a group, but you have 64 groups.").
    TooMany,
    New(Group),
    /// The known group changed (`accepted`: a higher version or a new member).
    Merged {
        accepted: bool,
    },
    Unchanged,
}

/// A friend of mine, as the friends snapshot has them: name, inbox name and server.
pub struct FriendCard<'a> {
    pub key: &'a str,
    pub name: &'a str,
    pub inbox: &'a str,
    pub server: Option<&'a str>,
}

fn entry(m: &holm_wire::group::Member, friends: &[FriendCard<'_>]) -> Member {
    match friends.iter().find(|f| f.key == m.key) {
        Some(f) => Member {
            key: m.key.clone(),
            name: f.name.to_owned(),
            topic: f.inbox.to_owned(),
            server: f.server.map(str::to_owned),
        },
        None => Member {
            key: m.key.clone(),
            name: m.name.clone(),
            topic: m.inbox.clone(),
            server: m.server.clone(),
        },
    }
}

/// I7 rules 1 to 6 for one complete list from `sender_key`. `groups` is the Book's list; `left` its `LeftGroups`.
#[allow(clippy::too_many_arguments)]
pub fn take_list(
    groups: &mut Vec<Group>,
    left: &[String],
    list: &GroupList,
    me: &str,
    sender_key: &str,
    sender: Sender,
    friends: &[FriendCard<'_>],
    now: i64,
) -> Outcome {
    let has = |k: &str| list.members.iter().any(|m| m.key == k);
    if !has(me) || (sender != Sender::Own && !has(sender_key)) {
        return Outcome::Ignored;
    }
    if left.contains(&list.id) {
        return Outcome::Ignored;
    }
    let Some(g) = groups.iter_mut().find(|g| g.id == list.id) else {
        if sender == Sender::Other {
            return Outcome::Ignored;
        }
        if groups.len() >= MAX_GROUPS {
            return Outcome::TooMany;
        }
        let mut members: Vec<Member> = Vec::new();
        for m in &list.members {
            if members.len() == MAX_ACCEPTED {
                break;
            }
            if !members.iter().any(|x| x.key == m.key) {
                members.push(entry(m, friends));
            }
        }
        let g = Group {
            id: list.id.clone(),
            name: list.name.clone(),
            color: list.colour.clone(),
            version: list.version.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32,
            members,
            gone: Vec::new(),
            created: now,
        };
        groups.push(g.clone());
        return Outcome::New(g);
    };
    // Rule 4: a known group only from a member or an own computer.
    if sender != Sender::Own && !g.members.iter().any(|m| m.key == sender_key) {
        return Outcome::Ignored;
    }
    let known = i64::from(g.version);
    if list.version > known + MAX_JUMP {
        return Outcome::Ignored;
    }
    let mut added = false;
    for m in &list.members {
        if g.members.len() >= MAX_ACCEPTED {
            break;
        }
        if g.gone.contains(&m.key) || g.members.iter().any(|x| x.key == m.key) {
            continue;
        }
        g.members.push(entry(m, friends));
        added = true;
    }
    let higher = list.version > known;
    if !(higher || added) {
        return Outcome::Unchanged;
    }
    // Rule 5: in a list that is accepted, every entry of a friend of mine is taken from my friends list.
    for m in &mut g.members {
        if let Some(f) = friends.iter().find(|f| f.key == m.key) {
            m.name = f.name.to_owned();
            m.topic = f.inbox.to_owned();
            m.server = f.server.map(str::to_owned);
        }
    }
    if higher {
        g.name = list.name.clone();
        g.color = list.colour.clone();
        g.version = list.version as i32;
    }
    Outcome::Merged { accepted: true }
}

/// `group-leave` from a member (I3): the member moves from `Members` to `Gone`.
pub fn member_left(g: &mut Group, key: &str) -> bool {
    let Some(i) = g.members.iter().position(|m| m.key == key) else {
        return false;
    };
    g.members.remove(i);
    if !g.gone.iter().any(|k| k == key) {
        g.gone.push(key.to_owned());
    }
    true
}

/// G4 and P3: whether "+ {name}" is offered for `friend`: fewer than 12 members, not a member, not gone.
pub fn may_add(g: &Group, friend: &str) -> bool {
    g.members.len() < MAX_NEW
        && !g.members.iter().any(|m| m.key == friend)
        && !g.gone.iter().any(|k| k == friend)
}

/// The record as a list to write (`formats-notes.md` 5.1).
pub fn as_list(g: &Group) -> GroupList {
    GroupList {
        id: g.id.clone(),
        name: g.name.clone(),
        colour: g.color.clone(),
        version: i64::from(g.version),
        members: g
            .members
            .iter()
            .map(|m| holm_wire::group::Member {
                key: m.key.clone(),
                name: m.name.clone(),
                inbox: m.topic.clone(),
                server: m.server.clone(),
            })
            .collect(),
    }
}

/// G1 and G4: the list still fits two parts.
pub fn fits(g: &GroupList) -> bool {
    holm_wire::group::write_parts(g).len() <= 2
}

/// Leaving (G5): the record goes and its id is added to `LeftGroups` (the last 500 are kept).
pub fn leave(groups: &mut Vec<Group>, left: &mut Vec<String>, id: &str) {
    groups.retain(|g| g.id != id);
    left.retain(|l| l != id);
    left.push(id.to_owned());
    if left.len() > holm_data::chats::MAX_LEFT {
        left.remove(0);
    }
}

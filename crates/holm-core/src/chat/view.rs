//! The chat view (`chat.md` *The view*, P1 to P4), built from the State after each call.

use super::{GifState, State, group_id, is_group};
use holm_data::chats::Message;
use holm_social::chat::book::{MAX_WAITING, unread_text};
use holm_social::chat::groups;
use holm_social::chat::outbox::{EState, Kind as OKind, Own};

/// P1: the newest 80, then 160 more per "Show earlier messages".
pub const FIRST: usize = 80;
pub const MORE: usize = 160;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub chat: String,
    pub name: String,
    pub group: bool,
    pub online: bool,
    /// "You: …", "{name}: …", or for a conversation without messages "Say hi 👋" / "{n} members".
    pub last: String,
    pub time: Option<i64>,
    pub unread: Option<String>,
    /// A kept conversation of a former friend: right-click offers *Delete chat…*.
    pub former: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BoxState {
    On,
    Full(String),
    Off(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bubble {
    pub id: String,
    pub mine: bool,
    pub sender: Option<String>,
    pub text: String,
    pub gif: Option<(String, GifState)>,
    pub time: i64,
    pub state: Option<String>,
    /// Emoji with the names of who chose it.
    pub reactions: Vec<(String, Vec<String>)>,
    pub can_edit: bool,
    pub can_react: bool,
    pub can_cancel: bool,
    pub edited: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Panel {
    pub title: String,
    pub me: String,
    /// Name with "(not a friend)" for others, and whether it is a friend.
    pub members: Vec<(String, bool)>,
    /// "+ {name}": (key, name).
    pub add: Vec<(String, String)>,
    pub not_up_to_date: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Open {
    pub chat: String,
    pub header: String,
    pub header_line: Option<String>,
    pub r#box: BoxState,
    /// "{n} messages" from 2 on.
    pub parts: Option<usize>,
    /// (message id, refusal line).
    pub editing: Option<(String, Option<String>)>,
    pub messages: Vec<Bubble>,
    pub has_earlier: bool,
    pub panel: Option<Panel>,
    pub empty: Option<String>,
    /// P3: the 60 digits in two lines of six groups of five (CHT-031).
    pub safety: Option<String>,
    /// *Mark verified* is offered: one friend, not a group.
    pub can_verify: bool,
    /// The "+" for files (P6, CHT-032): 1:1 only.
    pub files: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct View {
    pub loaded: bool,
    pub rows: Vec<Row>,
    pub search: String,
    pub known: Vec<String>,
    pub open: Option<Open>,
    pub quick: Vec<String>,
    /// "No chat called …" or "No friends yet".
    pub list_line: Option<String>,
    pub gif_line: Option<String>,
    pub gif_key_form: bool,
    pub found_gifs: Vec<String>,
    pub recent_gifs: Vec<String>,
}

pub fn build(s: &State) -> View {
    let Some(snap) = s.snap.as_ref() else {
        // Until the first `FriendsChanged` no conversation shows (B6).
        return View {
            loaded: false,
            rows: Vec::new(),
            search: s.search.clone(),
            known: Vec::new(),
            open: None,
            quick: s.quick.clone(),
            list_line: None,
            gif_line: None,
            gif_key_form: false,
            found_gifs: Vec::new(),
            recent_gifs: Vec::new(),
        };
    };
    let mut rows: Vec<Row> = Vec::new();
    for f in &snap.friends {
        if snap.blocked.contains(&f.key) {
            continue;
        }
        rows.push(row(s, &f.key, &f.name, false, f.online, false));
    }
    for g in &s.book.0.groups {
        let key = format!("group:{}", g.id);
        rows.push(row(s, &key, &g.name, true, false, false));
    }
    for (k, _) in &s.former {
        if !rows.iter().any(|r| r.chat == *k) && s.book.conversation(k).is_some() {
            let name = s.name_of(k);
            rows.push(row(s, k, &name, false, false, true));
        }
    }
    for (k, _) in &s.book.0.chats {
        if !is_group(k) && !rows.iter().any(|r| r.chat == *k) && !snap.blocked.contains(k) {
            let name = s.name_of(k);
            rows.push(row(s, k, &name, false, false, true));
        }
    }
    rows.sort_by(|a, b| match (a.time, b.time) {
        (Some(x), Some(y)) => y.cmp(&x).then_with(|| a.name.cmp(&b.name)),
        (Some(_), None) => std::cmp::Ordering::Less,
        (None, Some(_)) => std::cmp::Ordering::Greater,
        (None, None) => a.name.cmp(&b.name),
    });
    let known: Vec<String> = rows.iter().map(|r| r.chat.clone()).collect();
    let needle = s.search.trim().to_lowercase();
    let mut list_line = None;
    if !needle.is_empty() {
        rows.retain(|r| r.name.to_lowercase().contains(&needle));
        if rows.is_empty() {
            list_line = Some(format!("No chat called {}", s.search.trim()));
        }
    } else if rows.is_empty() {
        list_line = Some("No friends yet".into());
    }
    let open = s.open.as_deref().map(|chat| open(s, chat));
    View {
        loaded: s.loaded(),
        rows,
        search: s.search.clone(),
        known,
        open,
        quick: s.quick.clone(),
        list_line,
        gif_line: s.gifs.line.clone(),
        gif_key_form: s.gifs.search == super::gifs::Searching::NoKey,
        found_gifs: s.gifs.found.clone(),
        recent_gifs: s.gifs.recent.clone(),
    }
}

fn visible(s: &State, chat: &str) -> Vec<Message> {
    let blocked: &[String] = s.snap.as_ref().map_or(&[], |x| x.blocked.as_slice());
    s.book
        .conversation(chat)
        .map(|l| {
            l.iter()
                .filter(|m| m.sender_key.as_ref().is_none_or(|k| !blocked.contains(k)))
                .cloned()
                .collect()
        })
        .unwrap_or_default()
}

fn row(s: &State, chat: &str, name: &str, group: bool, online: bool, former: bool) -> Row {
    let list = visible(s, chat);
    let (last, time) = match list.last() {
        Some(m) => {
            let text = if m.gif.is_some() {
                "GIF".to_owned()
            } else {
                m.text.clone()
            };
            let who = if m.mine {
                "You: ".to_owned()
            } else if group {
                format!("{}: ", sender(s, chat, m))
            } else {
                String::new()
            };
            (format!("{who}{text}"), Some(m.sent))
        }
        None if group => {
            let n = s.group(group_id(chat)).map_or(0, |g| g.members.len());
            (format!("{n} members"), None)
        }
        None if online => ("Active now".into(), None),
        None => ("Say hi 👋".into(), None),
    };
    Row {
        chat: chat.to_owned(),
        name: name.to_owned(),
        group,
        online,
        last,
        time,
        unread: unread_text(s.book.unread(chat)),
        former,
    }
}

fn sender(s: &State, chat: &str, m: &Message) -> String {
    if m.mine {
        return s
            .snap
            .as_ref()
            .map(|x| x.own_name.clone())
            .unwrap_or_default();
    }
    let key = m.sender_key.as_deref().unwrap_or(chat);
    if s.friend(key).is_some() {
        return s.name_of(key);
    }
    m.sender_name.clone().unwrap_or_else(|| s.name_of(key))
}

fn open(s: &State, chat: &str) -> Open {
    let group = is_group(chat);
    let list = visible(s, chat);
    let start = list.len().saturating_sub(s.show.max(FIRST));
    let last_id = list.last().map(|m| m.id.clone());
    let off = s.box_off(chat);
    let messages: Vec<Bubble> = list[start..]
        .iter()
        .map(|m| {
            bubble(
                s,
                chat,
                m,
                last_id.as_deref() == Some(m.id.as_str()),
                off.is_none(),
            )
        })
        .collect();
    let waiting = list
        .iter()
        .filter(|m| m.mine && matches!(s.own_state(chat, m), Own::Held | Own::Posting))
        .count();
    let r#box = match off {
        Some(line) => BoxState::Off(line.into()),
        None if waiting + s.draft_parts > MAX_WAITING => {
            BoxState::Full("Too many messages are still waiting.".into())
        }
        None => BoxState::On,
    };
    let (header, header_line, panel, empty) = if group {
        let g = s.group(group_id(chat));
        let n = g.map_or(0, |g| g.members.len());
        let name = g.map_or(String::new(), |g| g.name.clone());
        let late = late_members(s, chat);
        let line = late.clone().or_else(|| {
            s.orphan_line.contains(group_id(chat)).then(|| {
                "You have a new identity. A member has to add you to this group again.".to_owned()
            })
        });
        (
            format!("{name} ({n})"),
            line,
            g.map(|g| panel(s, g, late)),
            list.is_empty()
                .then(|| format!("End-to-end encrypted group · {n} members")),
        )
    } else {
        let f = s.friend(chat);
        let line = match f {
            Some(f)
                if s.snap
                    .as_ref()
                    .is_some_and(|x| x.friends.iter().filter(|o| o.name == f.name).count() > 1) =>
            {
                Some("Duplicate name — check safety number".to_owned())
            }
            Some(f) if !f.online => Some("Offline · messages wait 7 days".to_owned()),
            _ => None,
        };
        (
            s.name_of(chat),
            line,
            None,
            list.is_empty()
                .then(|| "Messages are sealed so only the two of you can read them.".to_owned()),
        )
    };
    Open {
        chat: chat.to_owned(),
        header,
        header_line,
        r#box,
        parts: (s.draft_parts >= 2).then_some(s.draft_parts),
        editing: s
            .editing
            .as_ref()
            .filter(|(k, _)| k == chat)
            .map(|(_, id)| (id.clone(), s.edit_line.clone())),
        messages,
        has_earlier: start > 0,
        panel,
        empty,
        safety: safety(s, chat),
        can_verify: !group && s.friend(chat).is_some(),
        files: !group,
    }
}

/// P3: `crypto.md` F14 for a friend, or over the member list of a group (with myself), whatever its order.
pub fn safety(s: &State, chat: &str) -> Option<String> {
    let own = &s.snap.as_ref()?.own_key;
    if is_group(chat) {
        let g = s.group(group_id(chat))?;
        let mut keys: Vec<&str> = g.members.iter().map(|m| m.key.as_str()).collect();
        keys.push(own);
        holm_data::chats::group_safety_number(&g.id, &keys)
    } else {
        holm_data::chats::safety_number(own, &s.friend(chat)?.key)
    }
}

/// G3: "Not up to date yet: {names}" while any member's newest list waits.
fn late_members(s: &State, chat: &str) -> Option<String> {
    let id = group_id(chat);
    let names: Vec<String> = s
        .outbox
        .entries
        .iter()
        .filter(|e| e.kind == OKind::GroupList && e.item == id && e.state != EState::Gone)
        .map(|e| s.name_of(&e.to))
        .collect();
    (!names.is_empty()).then(|| format!("Not up to date yet: {}", names.join(", ")))
}

fn panel(s: &State, g: &holm_data::chats::Group, late: Option<String>) -> Panel {
    let me = s.me();
    let own = s
        .snap
        .as_ref()
        .map(|x| x.own_name.clone())
        .unwrap_or_default();
    let members = g
        .members
        .iter()
        .filter(|m| m.key != me)
        .map(|m| {
            let friend = s.friend(&m.key).is_some();
            let name = if friend {
                s.name_of(&m.key)
            } else {
                format!("{} (not a friend)", m.name)
            };
            (name, friend)
        })
        .collect();
    let add = if g.members.len() >= groups::MAX_NEW {
        Vec::new()
    } else {
        s.snap
            .as_ref()
            .map(|x| {
                x.friends
                    .iter()
                    .filter(|f| groups::may_add(g, &f.key))
                    .filter(|f| {
                        let mut next = groups::as_list(g);
                        next.members.push(holm_wire::group::Member {
                            key: f.key.clone(),
                            name: f.name.clone(),
                            inbox: f.inbox.clone(),
                            server: f.server.clone(),
                        });
                        groups::fits(&next)
                    })
                    .map(|f| (f.key.clone(), f.name.clone()))
                    .collect()
            })
            .unwrap_or_default()
    };
    Panel {
        title: format!("{} ({})", g.name, g.members.len()),
        me: format!("{own} (You)"),
        members,
        add,
        not_up_to_date: late,
    }
}

fn bubble(s: &State, chat: &str, m: &Message, last: bool, on: bool) -> Bubble {
    let group = is_group(chat);
    let own = m.mine.then(|| s.own_state(chat, m));
    let items = |kind: OKind| -> Vec<String> {
        s.outbox
            .entries
            .iter()
            .filter(|e| e.kind == kind && e.item == m.id && e.state == EState::Failed)
            .map(|e| s.name_of(&e.to))
            .collect()
    };
    let state = match own {
        None => None,
        Some(Own::Held) => Some("Waiting to send…".to_owned()),
        Some(Own::Posting) => Some("Sending…".to_owned()),
        Some(Own::Sent) => {
            let edit = items(OKind::Edit);
            if !edit.is_empty() {
                Some(edit_line(&edit, group))
            } else if !items(OKind::Reaction).is_empty() {
                Some("Reaction not delivered · Try again".to_owned())
            } else {
                last.then(|| "Sent".to_owned())
            }
        }
        Some(Own::Partly) => {
            let names = items(OKind::GroupMessage);
            Some(format!(
                "Not sent to {}: {} · Click to try again",
                names.len(),
                names.join(", ")
            ))
        }
        Some(Own::Failed) => Some(
            s.fail_lines
                .get(&m.id)
                .cloned()
                .unwrap_or_else(|| "Not sent · Click to try again".to_owned()),
        ),
        Some(Own::Blocked) => Some(format!(
            "Not sent · {}'s server isn't trusted",
            s.name_of(chat)
        )),
    };
    let mut reactions: Vec<(String, Vec<String>)> = Vec::new();
    let mut add = |e: &str, who: String| match reactions.iter_mut().find(|(x, _)| x == e) {
        Some((_, names)) => names.push(who),
        None => reactions.push((e.to_owned(), vec![who])),
    };
    let me = s
        .snap
        .as_ref()
        .map(|x| x.own_name.clone())
        .unwrap_or_default();
    if group {
        for (k, e) in m.group_reactions.iter().flatten() {
            let who = if k == s.me() {
                me.clone()
            } else {
                s.name_of(k)
            };
            add(e, who);
        }
    } else {
        if let Some(e) = &m.their_reaction {
            add(e, s.name_of(chat));
        }
        if let Some(e) = &m.my_reaction {
            add(e, me);
        }
    }
    Bubble {
        id: m.id.clone(),
        mine: m.mine,
        sender: (group && !m.mine).then(|| sender(s, chat, m)),
        text: m.text.clone(),
        gif: m.gif.as_ref().map(|l| (l.clone(), s.gifs.state(l))),
        time: m.sent,
        state,
        reactions,
        can_edit: s.can_edit(chat, m),
        can_react: on,
        can_cancel: m.mine
            && on
            && s.outbox.entries.iter().any(|e| {
                e.item == m.id
                    && matches!(e.kind, OKind::Message | OKind::GroupMessage)
                    && e.state == EState::Waiting
            }),
        edited: m.edited,
    }
}

fn edit_line(names: &[String], group: bool) -> String {
    if group {
        format!("{} still have the old text · Try again", names.join(", "))
    } else {
        format!("{} still has the old text · Try again", names.join(", "))
    }
}

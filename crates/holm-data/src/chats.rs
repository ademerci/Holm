//! The JSON of `chats.json` (`formats-files.md` 6.2, 6.3 items 3 to 5, 5.9): read and written. The envelope
//! (`HMC1`, the storage key) is the sealing job's (`crypto.md` F9).

use crate::doc::Damaged;
use holm_base::json::{Encoder, Node, Record, Refused, Source, Value, Writer, kind, parse};
use holm_crypto::KeyText;
/// CHT-031: the safety numbers of `crypto.md` F14, for the chat page (P3).
pub use holm_crypto::{group_safety_number, safety_number};

pub const MAX_MESSAGES: usize = 300;
pub const MAX_GROUPS: usize = 64;
pub const MAX_LEFT: usize = 500;

/// The four states in their order (numbers 0 to 3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Sending,
    Sent,
    Failed,
    Received,
}

const STATES: [(State, &str); 4] = [
    (State::Sending, "Sending"),
    (State::Sent, "Sent"),
    (State::Failed, "Failed"),
    (State::Received, "Received"),
];

impl State {
    pub fn name(self) -> &'static str {
        STATES
            .iter()
            .find(|(s, _)| *s == self)
            .map(|(_, n)| *n)
            .unwrap_or("Failed")
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Message {
    pub id: String,
    pub mine: bool,
    pub text: String,
    pub sent: i64,
    pub state: State,
    pub my_reaction: Option<String>,
    pub their_reaction: Option<String>,
    pub gif: Option<String>,
    pub sender_key: Option<String>,
    pub sender_name: Option<String>,
    pub group_reactions: Option<Vec<(String, String)>>,
    pub edited: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Member {
    pub key: String,
    pub name: String,
    pub topic: String,
    pub server: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Group {
    pub id: String,
    pub name: String,
    pub color: Option<String>,
    pub version: i32,
    pub members: Vec<Member>,
    pub gone: Vec<String>,
    pub created: i64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Chats {
    /// Conversation key → messages, oldest first, in file order.
    pub chats: Vec<(String, Vec<Message>)>,
    pub unread: Vec<(String, i32)>,
    pub groups: Vec<Group>,
    pub left: Vec<String>,
}

/// What was read: the content, and how many messages could not be understood (they are left out; the file is
/// copied aside before the first write, `chat.md` B1).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Read {
    pub chats: Chats,
    pub not_understood: usize,
}

fn text(n: &Node) -> Result<String, Refused> {
    kind::text(n).map(Option::unwrap_or_default)
}

fn state(n: &Node) -> Result<State, Refused> {
    match &n.value {
        Value::Text(Ok(s)) => STATES
            .iter()
            .find(|(_, name)| name.eq_ignore_ascii_case(s))
            .map(|(st, _)| *st)
            .ok_or(Refused),
        Value::Number => {
            let i = kind::int64(n)?;
            usize::try_from(i)
                .ok()
                .and_then(|i| STATES.get(i))
                .map(|(s, _)| *s)
                .ok_or(Refused)
        }
        _ => Err(Refused),
    }
}

fn canon(key: String) -> String {
    KeyText::parse(&key).map_or(key, |k| k.as_str().to_owned())
}

/// `None`: the message cannot be understood (a wrong type or an unknown state).
fn message(n: &Node) -> Option<Message> {
    let Value::Object(members) = &n.value else {
        return None;
    };
    if members.iter().any(|(k, _)| k.is_err()) {
        return None;
    }
    let mut r = Record::root(n).ok()??;
    let reactions = r.get(
        "GroupReactions",
        kind::or_null(|n: &Node| {
            let Value::Object(list) = &n.value else {
                return Err(Refused);
            };
            let mut out = Vec::new();
            for (k, v) in list {
                let k = k.clone().map_err(|_| Refused)?;
                if let Some(t) = kind::text(v)? {
                    out.retain(|(o, _): &(String, String)| *o != k);
                    out.push((k, t));
                }
            }
            Ok(out)
        }),
    );
    let m = Message {
        id: r.get("Id", text).unwrap_or_default(),
        mine: r.get("Mine", kind::boolean).unwrap_or(false),
        text: r.get("Text", text).unwrap_or_default(),
        sent: r.get("Sent", kind::int64).unwrap_or(0),
        state: r.get("State", state).unwrap_or(State::Sending),
        my_reaction: r.get("MyReaction", kind::text).flatten(),
        their_reaction: r.get("TheirReaction", kind::text).flatten(),
        gif: r.get("Gif", kind::text).flatten(),
        sender_key: r.get("SenderKey", kind::text).flatten(),
        sender_name: r.get("SenderName", kind::text).flatten(),
        group_reactions: reactions.flatten(),
        edited: r.get("Edited", kind::boolean).unwrap_or(false),
    };
    r.refused().is_empty().then_some(m)
}

fn list_of<T>(n: &Node, item: impl Fn(&Node) -> Result<T, Refused>) -> Result<Vec<T>, Refused> {
    match &n.value {
        Value::Null => Ok(Vec::new()),
        Value::List(items) => items
            .iter()
            .filter(|i| i.value != Value::Null)
            .map(item)
            .collect(),
        _ => Err(Refused),
    }
}

fn member(n: &Node) -> Result<Member, Refused> {
    let mut r = Record::root(n).map_err(|_| Refused)?.ok_or(Refused)?;
    let m = Member {
        key: canon(r.get("Key", text).unwrap_or_default()),
        name: r.get("Name", text).unwrap_or_default(),
        topic: r.get("Topic", text).unwrap_or_default(),
        server: r.get("Server", kind::text).flatten(),
    };
    r.refused().is_empty().then_some(m).ok_or(Refused)
}

fn group(n: &Node) -> Result<Group, Refused> {
    let mut r = Record::root(n).map_err(|_| Refused)?.ok_or(Refused)?;
    let g = Group {
        id: r.get("Id", text).unwrap_or_default(),
        name: r.get("Name", text).unwrap_or_default(),
        color: r.get("Color", kind::text).flatten(),
        version: r.get("Version", kind::int32).unwrap_or(1),
        members: r
            .get("Members", |n: &Node| list_of(n, member))
            .unwrap_or_default(),
        gone: r
            .get("Gone", |n: &Node| list_of(n, |i: &Node| text(i).map(canon)))
            .unwrap_or_default(),
        created: r.get("Created", kind::int64).unwrap_or(0),
    };
    r.refused().is_empty().then_some(g).ok_or(Refused)
}

/// 6.3 items 3 to 5 on the plain JSON (already opened if it was sealed).
pub fn read(bytes: &[u8]) -> Result<Read, Damaged> {
    let root = parse(bytes, Source::File).map_err(|_| Damaged)?;
    let mut r = Record::root(&root).map_err(|_| Damaged)?.ok_or(Damaged)?;
    let mut not_understood = 0;
    let chats = r
        .get("Chats", |n: &Node| match &n.value {
            Value::Null => Ok(Vec::new()),
            Value::Object(list) => {
                let mut out: Vec<(String, Vec<Node>)> = Vec::new();
                for (k, v) in list {
                    let k = k.clone().map_err(|_| Refused)?;
                    let items = match &v.value {
                        Value::Null => Vec::new(),
                        Value::List(items) => items.clone(),
                        _ => return Err(Refused),
                    };
                    out.retain(|(o, _)| *o != k);
                    out.push((k, items));
                }
                Ok(out)
            }
            _ => Err(Refused),
        })
        .unwrap_or_default();
    let unread = r
        .get("Unread", |n: &Node| match &n.value {
            Value::Null => Ok(Vec::new()),
            Value::Object(list) => {
                let mut out: Vec<(String, i32)> = Vec::new();
                for (k, v) in list {
                    let k = k.clone().map_err(|_| Refused)?;
                    let c = kind::int32(v)?;
                    out.retain(|(o, _)| *o != k);
                    out.push((k, c));
                }
                Ok(out)
            }
            _ => Err(Refused),
        })
        .unwrap_or_default();
    let mut groups = r
        .get("Groups", |n: &Node| list_of(n, group))
        .unwrap_or_default();
    let mut left = r
        .get("LeftGroups", |n: &Node| list_of(n, text))
        .unwrap_or_default();
    if !r.refused().is_empty() {
        // A wrong type outside a single message refuses the whole file (6.3 item 4).
        return Err(Damaged);
    }
    let chats = chats
        .into_iter()
        .map(|(k, items)| {
            let mut msgs: Vec<Message> = items
                .iter()
                .filter(|i| i.value != Value::Null)
                .filter_map(|i| {
                    let m = message(i);
                    not_understood += usize::from(m.is_none());
                    m
                })
                .collect();
            if msgs.len() > MAX_MESSAGES {
                msgs.drain(..msgs.len() - MAX_MESSAGES);
            }
            (k, msgs)
        })
        .collect();
    groups.truncate(MAX_GROUPS);
    if left.len() > MAX_LEFT {
        left.drain(..left.len() - MAX_LEFT);
    }
    Ok(Read {
        chats: Chats {
            chats,
            unread,
            groups,
            left,
        },
        not_understood,
    })
}

fn opt(w: &mut Writer, v: &Option<String>) {
    match v {
        Some(s) => w.text(s),
        None => w.null(),
    };
}

/// 6.2: default encoder, nulls written, the four state names only, lists never `null`.
pub fn render(c: &Chats) -> String {
    let mut w = Writer::new(Encoder::Default);
    w.begin_object();
    w.name("Chats").begin_object();
    for (key, msgs) in &c.chats {
        w.name(key).begin_list();
        for m in msgs.iter().skip(msgs.len().saturating_sub(MAX_MESSAGES)) {
            w.begin_object();
            w.name("Id").text(&m.id);
            w.name("Mine").boolean(m.mine);
            w.name("Text").text(&m.text);
            w.name("Sent").int(m.sent);
            w.name("State").text(m.state.name());
            w.name("MyReaction");
            opt(&mut w, &m.my_reaction);
            w.name("TheirReaction");
            opt(&mut w, &m.their_reaction);
            w.name("Gif");
            opt(&mut w, &m.gif);
            w.name("SenderKey");
            opt(&mut w, &m.sender_key);
            w.name("SenderName");
            opt(&mut w, &m.sender_name);
            w.name("GroupReactions");
            match &m.group_reactions {
                Some(list) => {
                    w.begin_object();
                    for (k, v) in list {
                        w.name(k).text(v);
                    }
                    w.end_object();
                }
                None => {
                    w.null();
                }
            }
            w.name("Edited").boolean(m.edited);
            w.end_object();
        }
        w.end_list();
    }
    w.end_object();
    w.name("Unread").begin_object();
    for (k, n) in &c.unread {
        w.name(k).int(i64::from(*n));
    }
    w.end_object();
    w.name("Groups").begin_list();
    for g in c.groups.iter().take(MAX_GROUPS) {
        w.begin_object();
        w.name("Id").text(&g.id);
        w.name("Name").text(&g.name);
        w.name("Color");
        opt(&mut w, &g.color);
        w.name("Version").int(i64::from(g.version));
        w.name("Members").begin_list();
        for m in &g.members {
            w.begin_object();
            w.name("Key").text(&m.key);
            w.name("Name").text(&m.name);
            w.name("Topic").text(&m.topic);
            w.name("Server");
            opt(&mut w, &m.server);
            w.end_object();
        }
        w.end_list();
        w.name("Gone").begin_list();
        for k in &g.gone {
            w.text(k);
        }
        w.end_list();
        w.name("Created").int(g.created);
        w.end_object();
    }
    w.end_list();
    w.name("LeftGroups").begin_list();
    for id in c.left.iter().skip(c.left.len().saturating_sub(MAX_LEFT)) {
        w.text(id);
    }
    w.end_list();
    w.end_object();
    w.finish()
}

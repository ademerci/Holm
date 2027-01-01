//! Group list parts (`formats-notes.md` 4.3, 5.1 and 6.7).

use crate::{ServerCheck, cut_clusters, guid_n, is_inbox_name};
use holm_base::json::{Encoder, Record, Source, Writer, kind, parse};
use holm_base::text::clean_line;
use holm_crypto::KeyText;
use std::collections::BTreeMap;

const NTFY: &str = "https://ntfy.sh";
const MAX_PART: usize = 1600;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Member {
    /// Canonical public key text.
    pub key: String,
    pub name: String,
    pub inbox: String,
    /// Without a trailing `/`; `None` means ntfy.sh.
    pub server: Option<String>,
}

/// A whole group list: the stored record's values when writing, a put-together list when reading.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GroupList {
    pub id: String,
    pub name: String,
    pub colour: Option<String>,
    pub version: i64,
    pub members: Vec<Member>,
}

fn part_json(list: &GroupList, name: &str, members: &[Member], p: usize, q: usize) -> String {
    let mut w = Writer::new(Encoder::Relaxed);
    w.begin_object();
    w.name("id").text(&list.id);
    w.name("n").text(name);
    if let Some(c) = &list.colour {
        w.name("c").text(&c.to_ascii_uppercase());
    }
    w.name("v").int(list.version);
    w.name("p").int(p as i64);
    w.name("q").int(q as i64);
    w.name("m").begin_list();
    for m in members {
        w.begin_object();
        w.name("k").text(&m.key);
        w.name("n").text(cut_clusters(&m.name, |s| s.len() <= 120));
        w.name("t").text(&m.inbox);
        if let Some(s) = m.server.as_deref().filter(|s| *s != NTFY) {
            w.name("s").text(s);
        }
        w.end_object();
    }
    w.end_list();
    w.end_object();
    w.finish()
}

/// 5.1: the texts of every part, in order; each goes as its own `group-invite` note.
pub fn write_parts(list: &GroupList) -> Vec<String> {
    let name = match cut_clusters(&list.name, |s| s.len() <= 160) {
        "" => "Group",
        n => n,
    };
    let mut parts: Vec<Vec<Member>> = vec![Vec::new()];
    for m in &list.members {
        let cur = parts.last_mut().expect("one part");
        cur.push(m.clone());
        if cur.len() > 1 && part_json(list, name, cur, 16, 16).len() > MAX_PART {
            let m = cur.pop().expect("just pushed");
            parts.push(vec![m]);
        }
    }
    let q = parts.len();
    parts
        .iter()
        .enumerate()
        .map(|(p, ms)| part_json(list, name, ms, p, q))
        .collect()
}

/// One part as read by 6.7.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Part {
    pub id: String,
    pub name: String,
    pub colour: Option<String>,
    pub version: i64,
    pub p: i64,
    pub q: i64,
    pub members: Vec<Member>,
}

fn member(r: &mut Record, server_ok: ServerCheck) -> Option<Member> {
    let k = r.get("k", kind::text).flatten();
    let n = r.get("n", kind::text).flatten();
    let t = r.get("t", kind::text).flatten();
    let s = r.get("s", kind::text).flatten();
    let inbox = t.filter(|t| is_inbox_name(t))?;
    let key = KeyText::parse(&k?).ok()?.as_str().to_owned();
    let server = match s {
        None => None,
        Some(s) => {
            let s = s.trim().trim_end_matches('/');
            let s = if s.is_empty() { NTFY } else { s };
            if crate::units(s) > 200 || !server_ok(s) {
                return None;
            }
            Some(s.to_owned())
        }
    };
    Some(Member {
        key,
        name: n
            .and_then(|n| clean_line(&n, 40))
            .unwrap_or_else(|| "Friend".to_owned()),
        inbox,
        server,
    })
}

/// 6.7 items 1 to 7: the decoded bytes of `M` of a `group-invite` whose `E` is `e`. `None` throws the part away.
pub fn read_part(bytes: &[u8], e: &str, server_ok: ServerCheck) -> Option<Part> {
    let text = String::from_utf8_lossy(bytes);
    if text.trim().is_empty() || text.len() > MAX_PART {
        return None;
    }
    let node = parse(text.as_bytes(), Source::Network).ok()?;
    let mut r = Record::root(&node).ok()??;
    let id = r.get("id", kind::text).flatten();
    let n = r.get("n", kind::text).flatten();
    let c = r.get("c", kind::text).flatten();
    let v = r.get("v", kind::int64).unwrap_or(0);
    let p = r.get("p", kind::int64).unwrap_or(0);
    let q = r.get("q", kind::int64).unwrap_or(0);
    let m = r.get("m", kind::list(kind::record(|r| member(r, server_ok))));
    if !r.refused().is_empty() {
        return None;
    }
    let id = id.filter(|id| guid_n(id) && id == e)?;
    let name = clean_line(&n?, 40)?;
    if !(1..=16).contains(&q) || !(0..q).contains(&p) || !(1..=1_000_000).contains(&v) {
        return None;
    }
    let entries = m.flatten()?;
    if !(1..=16).contains(&entries.len()) {
        return None;
    }
    let mut members: Vec<Member> = Vec::new();
    for entry in entries {
        let m = entry.flatten()?;
        if !members.iter().any(|x| x.key == m.key) {
            members.push(m);
        }
    }
    let colour = c.filter(|c| {
        c.len() == 7 && c.starts_with('#') && c[1..].bytes().all(|b| b.is_ascii_hexdigit())
    });
    Some(Part {
        id,
        name,
        colour: colour.map(|c| c.to_ascii_uppercase()),
        version: v,
        p,
        q,
        members,
    })
}

/// The parts of one list (same sender, `id` and `v`), put together as 2.10.1 does (6.7, last list).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pending {
    pub q: i64,
    /// The time of the first part.
    pub time: i64,
    pub parts: BTreeMap<i64, Part>,
}

impl Pending {
    pub fn new(part: Part, time: i64) -> Pending {
        Pending {
            q: part.q,
            time,
            parts: BTreeMap::from([(part.p, part)]),
        }
    }

    /// Adds a part: the same `p` takes the earlier one's place; another `q` starts the list again.
    pub fn add(&mut self, part: Part, time: i64) {
        if part.q != self.q {
            *self = Pending::new(part, time);
        } else {
            self.parts.insert(part.p, part);
        }
    }

    /// The list once every part is there; `None` too for a complete list with fewer than 2 members.
    pub fn complete(&self) -> Option<GroupList> {
        if (0..self.q).any(|p| !self.parts.contains_key(&p)) {
            return None;
        }
        let first = &self.parts[&0];
        let mut members: Vec<Member> = Vec::new();
        for m in self.parts.values().flat_map(|p| &p.members) {
            if members.len() < 16 && !members.iter().any(|x| x.key == m.key) {
                members.push(m.clone());
            }
        }
        (members.len() >= 2).then(|| GroupList {
            id: first.id.clone(),
            name: first.name.clone(),
            colour: first.colour.clone(),
            version: first.version,
            members,
        })
    }
}

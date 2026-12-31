//! A JSON file kept as an ordered list of (member name, raw value text) (`storage.md` *State*, S5 step 1;
//! `architecture.md` 7.3): unchanged members keep their raw text and place, unknown members stay.

use holm_base::json::{self, Node, Source, Value};

/// The top-level object of a data file.
#[derive(Clone, Debug, PartialEq)]
pub struct Doc {
    /// A name that stood twice is held once: the last value at the place of the first (`formats-files.md` 5.8).
    members: Vec<(String, Node)>,
}

/// The file is damaged: not one JSON object (also empty, `null`, comments, a trailing comma).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Damaged;

impl Doc {
    /// The strict reader of `formats-basics.md` 5; a byte order mark is skipped.
    pub fn parse(bytes: &[u8]) -> Result<Doc, Damaged> {
        let root = json::parse(bytes, Source::File).map_err(|_| Damaged)?;
        let Value::Object(list) = root.value else {
            return Err(Damaged);
        };
        let mut members: Vec<(String, Node)> = Vec::new();
        for (name, node) in list {
            let name = name.map_err(|_| Damaged)?;
            match members.iter_mut().find(|(n, _)| *n == name) {
                Some(slot) => slot.1 = node,
                None => members.push((name, node)),
            }
        }
        Ok(Doc { members })
    }

    pub fn empty() -> Doc {
        Doc {
            members: Vec::new(),
        }
    }

    pub fn get(&self, name: &str) -> Option<&Node> {
        self.members.iter().find(|(n, _)| n == name).map(|(_, v)| v)
    }

    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.members.iter().map(|(n, _)| n.as_str())
    }

    /// Writes the object: each member keeps its place and raw text unless `changes` gives new raw text for it.
    /// Changed members the file lacks go before the next name of `order` that the file has, else at the end
    /// (before `last`). Names in `drop` are left out. `last` is written as the last member.
    pub fn render(
        &self,
        changes: &[(&str, String)],
        order: &[&str],
        drop: &[&str],
        last: Option<(&str, &str)>,
    ) -> String {
        let last_name = last.map(|l| l.0);
        let mut out: Vec<(String, String)> = self
            .members
            .iter()
            .filter(|(n, _)| !drop.contains(&n.as_str()) && Some(n.as_str()) != last_name)
            .map(|(n, v)| {
                let raw = changes
                    .iter()
                    .find(|(c, _)| c == n)
                    .map_or(v.raw.clone(), |(_, r)| r.clone());
                (n.clone(), raw)
            })
            .collect();
        for (name, raw) in changes {
            if out.iter().any(|(n, _)| n == name) || drop.contains(name) || Some(*name) == last_name
            {
                continue;
            }
            let pos = order
                .iter()
                .position(|o| o == name)
                .and_then(|i| {
                    order[i + 1..]
                        .iter()
                        .find_map(|next| out.iter().position(|(n, _)| n == next))
                })
                .unwrap_or(out.len());
            out.insert(pos, ((*name).to_owned(), raw.clone()));
        }
        if let Some((n, raw)) = last {
            out.push((n.to_owned(), raw.to_owned()));
        }
        let mut s = String::from("{");
        for (i, (n, raw)) in out.iter().enumerate() {
            if i > 0 {
                s.push(',');
            }
            json::write_str(&mut s, n, json::Encoder::Default);
            s.push(':');
            s.push_str(raw);
        }
        s.push('}');
        s
    }
}

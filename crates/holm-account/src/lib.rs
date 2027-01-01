//! `holm-account`: the account sync of `account-sync.md` and the formats of `formats-account.md`.
//!
//! Built here: requests and answers (`wire`), the five sections (`section`), `account.json` (`file`), the pure
//! merge M0 to M4 and the identity decision I2 (`merge`), and the account fake of `ci.md` (`fake`). The state
//! tables of the area (S, P, A, B, O, D, U) run in the core and are not built here (`docs/findings-pkg-2-7.md`).

pub mod fake;
pub mod file;
pub mod merge;
pub mod section;
pub mod wire;

#[cfg(test)]
mod tests;

use holm_base::json::{Encoder, Node, Value, write_str};

/// The five sections in the order of writing (S7) and deleting (D3).
pub const SECTIONS: [&str; 5] = ["identity", "friends", "profile", "settings", "achievements"];

/// 365 days in ms (5.4).
pub const YEAR_MS: i64 = 365 * 86_400_000;

/// A text in the relaxed encoder's form.
pub fn relaxed(s: &str) -> String {
    let mut o = String::new();
    write_str(&mut o, s, Encoder::Relaxed);
    o
}

/// The relaxed form of an optional text (`null` written out).
pub fn relaxed_opt(s: Option<&str>) -> String {
    s.map_or_else(|| "null".into(), relaxed)
}

/// The value of a JSON node in the relaxed form, for comparing by value (W1, W3): another escape or number form is
/// the same value. `None` when a text holds a lone surrogate or a number is not finite.
pub fn canon(n: &Node) -> Option<String> {
    Some(match &n.value {
        Value::Null => "null".into(),
        Value::Bool(b) => b.to_string(),
        Value::Number => holm_base::number::write_f64(n.raw.parse().ok()?)?,
        Value::Text(t) => relaxed(t.as_ref().ok()?),
        Value::List(l) => {
            let items: Option<Vec<String>> = l.iter().map(canon).collect();
            format!("[{}]", items?.join(","))
        }
        Value::Object(m) => {
            let items: Option<Vec<String>> = m
                .iter()
                .map(|(k, v)| Some(format!("{}:{}", relaxed(k.as_ref().ok()?), canon(v)?)))
                .collect();
            format!("{{{}}}", items?.join(","))
        }
    })
}

/// `canon` of a raw text.
pub fn canon_text(raw: &str) -> Option<String> {
    canon(&holm_base::json::parse(raw.as_bytes(), holm_base::json::Source::Network).ok()?)
}

/// Members of an object node in order, names that read only.
pub(crate) fn members(n: &Node) -> Option<Vec<(&str, &Node)>> {
    match &n.value {
        Value::Object(m) => m
            .iter()
            .map(|(k, v)| k.as_deref().ok().map(|k| (k, v)))
            .collect(),
        _ => None,
    }
}

/// The last member `name` of an object (the last name wins).
pub(crate) fn member<'a>(m: &[(&str, &'a Node)], name: &str) -> Option<&'a Node> {
    m.iter().rev().find(|(k, _)| *k == name).map(|(_, v)| *v)
}

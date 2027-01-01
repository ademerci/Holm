//! The long friend code as a note or a card reads it (`formats-identity.md` 6.3).

use crate::{ServerCheck, cut_clusters, is_inbox_name, units};
use holm_base::base64;
use holm_base::json::{Record, Source, kind, parse};
use holm_base::text::remove_unsafe;
use holm_crypto::KeyText;

const PREFIX: &str = "WNF1.";

/// A friend card read from a long friend code.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FriendCard {
    pub name: String,
    pub inbox: String,
    pub key: KeyText,
    /// `None`: the friend names no server, which means ntfy (6.3 step 7).
    pub server: Option<String>,
}

/// Steps 1 and 2: the text of the first match of `WNF1\.[A-Za-z0-9_-]{40,2000}`, greedy.
fn find_text(text: &str) -> Option<&str> {
    if units(text) > 10_000 {
        return None;
    }
    let mut from = 0;
    while let Some(at) = text[from..].find(PREFIX) {
        let start = from + at;
        let body = &text[start + PREFIX.len()..];
        let n = body
            .bytes()
            .take(2000)
            .take_while(|b| b.is_ascii_alphanumeric() || *b == b'_' || *b == b'-')
            .count();
        if n >= 40 {
            return Some(&body[..n]);
        }
        from = start + 1;
    }
    None
}

/// 6.3: the first friend code in `text`, or `None` ("no code").
pub fn read(text: &str, server_ok: ServerCheck) -> Option<FriendCard> {
    let bytes = base64::decode_url(find_text(text)?)?;
    let node = parse(&bytes, Source::Network).ok()?;
    let mut r = Record::root(&node).ok()??;
    let n = r.get("n", kind::text).flatten();
    let t = r.get("t", kind::text).flatten();
    let k = r.get("k", kind::text).flatten();
    let s = r.get("s", kind::text);
    if !r.refused().is_empty() {
        return None;
    }
    let inbox = t.filter(|t| is_inbox_name(t))?;
    let key = KeyText::parse(&k?).ok()?;
    let server = match s.flatten() {
        None => None,
        Some(s) if s.trim().is_empty() => Some("https://ntfy.sh".to_owned()),
        Some(s) => {
            let s = s.trim().trim_end_matches('/');
            if !server_ok(s) {
                return None;
            }
            Some(s.to_owned())
        }
    };
    Some(FriendCard {
        name: card_name(n.as_deref().unwrap_or("")),
        inbox,
        key,
        server,
    })
}

/// 6.3 step 8: unsafe characters removed, trimmed, cut to 40 units between whole clusters, no trim after.
pub(crate) fn card_name(n: &str) -> String {
    let clean = remove_unsafe(n, false, true);
    let cut = cut_clusters(clean.trim(), |p| units(p) <= 40);
    if cut.is_empty() {
        "Friend".to_owned()
    } else {
        cut.to_owned()
    }
}

/// 6.2: the own long friend code. `name` is the profile name, `account` the computer account's name (step 1);
/// `server` is `FriendsServer` when it counts as set, else the relay (step 4), chosen by the caller.
pub fn write(name: &str, account: &str, inbox: &str, key: &KeyText, server: &str) -> String {
    let line = holm_base::text::clean_line(name, 40)
        .or_else(|| holm_base::text::clean_line(account, 40))
        .unwrap_or_default();
    let n = cut_clusters(&line, |p| units(p) <= 40).trim();
    let mut w = holm_base::json::Writer::new(holm_base::json::Encoder::Default);
    w.begin_object()
        .name("n")
        .text(if n.is_empty() { "Friend" } else { n })
        .name("t")
        .text(inbox)
        .name("k")
        .text(key.as_str())
        .name("s")
        .text(server)
        .end_object();
    format!("{PREFIX}{}", base64::encode_url(w.finish().as_bytes()))
}

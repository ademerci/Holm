//! `account.json` (`formats-account.md` 7). The two sealed members are passed through as the texts the disk thread
//! gives (`storage.md` S7); this module neither seals nor opens.

use crate::{member, members, relaxed, relaxed_opt};
use holm_base::json::{Node, Source, Value, parse};

/// `State`: the memory of the last sync. Maps keep the order read; new names go last.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct State {
    /// Setting name → raw JSON value.
    pub settings_values: Vec<(String, String)>,
    pub settings_stamps: Vec<(String, i64)>,
    pub profile_hash: Option<String>,
    pub profile_stamp: i64,
    pub friends_added: Vec<(String, i64)>,
    pub friends_known: Vec<String>,
    pub friends_removed: Vec<(String, i64)>,
    pub identity_fingerprint: Option<String>,
    pub identity_stamp: i64,
}

/// Look up a name in an ordered map.
pub fn get<'a, T>(m: &'a [(String, T)], k: &str) -> Option<&'a T> {
    m.iter().find(|e| e.0 == k).map(|e| &e.1)
}

/// Set a name in an ordered map, keeping its place or adding it last.
pub fn put<T>(m: &mut Vec<(String, T)>, k: &str, v: T) {
    match m.iter_mut().find(|e| e.0 == k) {
        Some(e) => e.1 = v,
        None => m.push((k.to_owned(), v)),
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct AccountFile {
    pub email: Option<String>,
    pub uid: Option<String>,
    pub refresh_token: Option<String>,
    pub data_key: Option<String>,
    pub last_sync: Option<i64>,
    pub state: State,
    /// Unknown top-level members with their raw text, kept on save.
    pub extra: Vec<(String, String)>,
}

/// Reading of 7.
#[derive(Debug, PartialEq)]
pub enum Reading {
    /// `Uid` null, missing or empty, or the file is `{}` / `null` (AJ4).
    SignedOut,
    /// A uid, but `RefreshToken` or `DataKey` null or empty (AJ5): a sealed member that does not open (P2).
    Damaged,
    SignedIn(Box<AccountFile>),
    /// Not JSON, or a member of another kind (AJ3): the whole file is refused.
    Refused,
}

fn opt_text(n: Option<&Node>) -> Result<Option<String>, ()> {
    match n.map(|n| &n.value) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Text(Ok(s))) => Ok(Some(s.clone())),
        _ => Err(()),
    }
}

fn opt_long(n: Option<&Node>) -> Result<Option<i64>, ()> {
    match n {
        None => Ok(None),
        Some(n) if n.value == Value::Null => Ok(None),
        Some(n) if n.value == Value::Number => n.raw.parse().map(Some).map_err(|_| ()),
        _ => Err(()),
    }
}

fn longs(n: Option<&Node>) -> Result<Vec<(String, i64)>, ()> {
    let Some(n) = n.filter(|n| n.value != Value::Null) else {
        return Ok(Vec::new());
    };
    let mut out = Vec::new();
    for (k, v) in members(n).ok_or(())? {
        put(&mut out, k, opt_long(Some(v))?.ok_or(())?);
    }
    Ok(out)
}

fn read_state(n: Option<&Node>) -> Result<State, ()> {
    let Some(n) = n.filter(|n| n.value != Value::Null) else {
        return Ok(State::default());
    };
    let m = members(n).ok_or(())?;
    let mut s = State::default();
    if let Some(v) = member(&m, "SettingsValues").filter(|n| n.value != Value::Null) {
        for (k, v) in members(v).ok_or(())? {
            put(&mut s.settings_values, k, v.raw.clone());
        }
    }
    s.settings_stamps = longs(member(&m, "SettingsStamps"))?;
    s.profile_hash = opt_text(member(&m, "ProfileHash"))?;
    s.profile_stamp = opt_long(member(&m, "ProfileStamp"))?.unwrap_or(0);
    s.friends_added = longs(member(&m, "FriendsAdded"))?;
    if let Some(l) = member(&m, "FriendsKnown").filter(|n| n.value != Value::Null) {
        let Value::List(l) = &l.value else {
            return Err(());
        };
        for k in l {
            s.friends_known.push(opt_text(Some(k))?.ok_or(())?);
        }
    }
    s.friends_removed = longs(member(&m, "FriendsRemoved"))?;
    s.identity_fingerprint = opt_text(member(&m, "IdentityFingerprint"))?;
    s.identity_stamp = opt_long(member(&m, "IdentityStamp"))?.unwrap_or(0);
    Ok(s)
}

const TOP: [&str; 6] = [
    "Email",
    "Uid",
    "RefreshToken",
    "DataKey",
    "LastSync",
    "State",
];

pub fn read(bytes: &[u8]) -> Reading {
    let Ok(root) = parse(bytes, Source::File) else {
        return Reading::Refused;
    };
    if root.value == Value::Null {
        return Reading::SignedOut;
    }
    let Some(m) = members(&root) else {
        return Reading::Refused;
    };
    let f = (|| -> Result<AccountFile, ()> {
        Ok(AccountFile {
            email: opt_text(member(&m, "Email"))?,
            uid: opt_text(member(&m, "Uid"))?,
            refresh_token: opt_text(member(&m, "RefreshToken"))?,
            data_key: opt_text(member(&m, "DataKey"))?,
            last_sync: opt_long(member(&m, "LastSync"))?,
            state: read_state(member(&m, "State"))?,
            extra: m
                .iter()
                .filter(|(k, _)| !TOP.contains(k))
                .map(|(k, v)| ((*k).to_owned(), v.raw.clone()))
                .collect(),
        })
    })();
    match f {
        Err(()) => Reading::Refused,
        Ok(f) if f.uid.as_deref().unwrap_or("").is_empty() => Reading::SignedOut,
        Ok(f)
            if f.refresh_token.as_deref().unwrap_or("").is_empty()
                || f.data_key.as_deref().unwrap_or("").is_empty() =>
        {
            Reading::Damaged
        }
        Ok(f) => Reading::SignedIn(Box::new(f)),
    }
}

fn map<T>(m: &[(String, T)], v: impl Fn(&T) -> String) -> String {
    let items: Vec<String> = m
        .iter()
        .map(|(k, x)| format!("{}:{}", relaxed(k), v(x)))
        .collect();
    format!("{{{}}}", items.join(","))
}

/// Writes all six members and all nine of `State`, relaxed, compact, unknown top-level members after them.
pub fn write(f: &AccountFile) -> String {
    let s = &f.state;
    let known: Vec<String> = s.friends_known.iter().map(|k| relaxed(k)).collect();
    let state = format!(
        "{{\"SettingsValues\":{},\"SettingsStamps\":{},\"ProfileHash\":{},\"ProfileStamp\":{},\"FriendsAdded\":{},\"FriendsKnown\":[{}],\"FriendsRemoved\":{},\"IdentityFingerprint\":{},\"IdentityStamp\":{}}}",
        map(&s.settings_values, |v| v.clone()),
        map(&s.settings_stamps, i64::to_string),
        relaxed_opt(s.profile_hash.as_deref()),
        s.profile_stamp,
        map(&s.friends_added, i64::to_string),
        known.join(","),
        map(&s.friends_removed, i64::to_string),
        relaxed_opt(s.identity_fingerprint.as_deref()),
        s.identity_stamp
    );
    let mut out = format!(
        "{{\"Email\":{},\"Uid\":{},\"RefreshToken\":{},\"DataKey\":{},\"LastSync\":{},\"State\":{state}",
        relaxed_opt(f.email.as_deref()),
        relaxed_opt(f.uid.as_deref()),
        relaxed_opt(f.refresh_token.as_deref()),
        relaxed_opt(f.data_key.as_deref()),
        f.last_sync.map_or("null".into(), |v| v.to_string()),
    );
    for (k, v) in &f.extra {
        out.push_str(&format!(",{}:{v}", relaxed(k)));
    }
    out.push('}');
    out
}

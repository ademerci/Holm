//! `settings.json` (`formats-files.md` 5, `storage.md` S3 steps 5 to 8 and S5 step 1).

use crate::doc::{Damaged, Doc};
use holm_base::json::{Node, Value};
use holm_base::time::Time;

/// Vector F1: the file 2.10.1 writes with every default; it fixes name, order and default of the 128 members.
pub const F1: &str = include_str!("f1.json");

/// The member names of F1 in order.
pub fn f1_names() -> &'static [String] {
    static N: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();
    N.get_or_init(|| {
        Doc::parse(F1.as_bytes())
            .expect("F1 reads")
            .names()
            .map(str::to_owned)
            .collect()
    })
}

/// The default raw text of an F1 member.
pub fn f1_default(name: &str) -> Option<String> {
    Doc::parse(F1.as_bytes())
        .ok()?
        .get(name)
        .map(|n| n.raw.clone())
}

/// A wrong type inside these members makes the part `Settings`, and with it `Identity`, `Failed(Damaged)` (SET-002).
pub const CRITICAL: [&str; 7] = [
    "Friends",
    "FriendsKey",
    "FriendsTopic",
    "BlockedKeys",
    "NoteText",
    "ReminderList",
    "SendQueue",
];

#[derive(Clone, Copy)]
enum Ty {
    Text,
    TextOrNull,
    Texts,
    Double,
    DoubleOrNull,
    Int32,
    Int64OrNull,
    Int64s,
    DateOrNull,
    TimeOrNull,
    Objects(&'static [(&'static str, Field)]),
    Bool,
}

#[derive(Clone, Copy)]
enum Field {
    Text,
    Uint32,
    Int64,
    Int64OrNull,
    Bool,
    Time,
    TimeOrNull,
    Texts,
    Card,
}

const CARD: &[(&str, Field)] = &[
    ("Name", Field::Text),
    ("Topic", Field::Text),
    ("Key", Field::Text),
    ("Server", Field::Text),
    ("AddedByRequestId", Field::Text),
    ("Picture", Field::Text),
    ("Status", Field::Text),
    ("Color", Field::Text),
    ("ProfileSent", Field::Text),
    ("VerifiedSafetyNumber", Field::Text),
    ("KeyPinnedAt", Field::Int64OrNull),
];
const TOAST: &[(&str, Field)] = &[
    ("Id", Field::Uint32),
    ("App", Field::Text),
    ("UtcTicks", Field::Int64),
];
const REMINDER: &[(&str, Field)] = &[
    ("Id", Field::Text),
    ("Text", Field::Text),
    ("Due", Field::Time),
];
const QUEUED: &[(&str, Field)] = &[
    ("Id", Field::Text),
    ("FriendKey", Field::Text),
    ("FriendName", Field::Text),
    ("Paths", Field::Texts),
    ("Text", Field::Bool),
    ("QueuedUtc", Field::Time),
    ("AskedUtc", Field::TimeOrNull),
    ("NotedUtc", Field::TimeOrNull),
];
const INVITE: &[(&str, Field)] = &[
    ("Code", Field::Text),
    ("Proof", Field::Text),
    ("Expires", Field::Int64),
];
const REQUEST: &[(&str, Field)] = &[
    ("RequestId", Field::Text),
    ("Card", Field::Card),
    ("Sent", Field::Int64),
    ("ByInvite", Field::Bool),
];

/// The type table of 5.2.
fn ty(name: &str) -> Option<Ty> {
    Some(match name {
        "Language" | "QuietFrom" | "QuietUntil" | "NoteText" | "SearchEngine" | "HotKeyCombo"
        | "Design" | "AccentColor" | "ClockStyle" | "ClockColor" => Ty::Text,
        "Monitor" | "Ai" | "AiPath" | "WeatherPlace" | "Relay" | "GifSearchKey" | "ProfileName"
        | "ProfileStatus" | "ProfileColor" | "ProfilePicture" | "FriendsTopic" | "FriendsKey"
        | "FriendsServer" | "DeviceId" | "SettingsLockHash" => Ty::TextOrNull,
        "MutedApps" | "QuietVips" | "Shelf" | "HomeSections" | "HomeHidden" | "HomeSwapped"
        | "HomeTools" | "HomeHiddenTools" | "QuickReactions" | "RecentGifs" | "BlockedKeys"
        | "FriendsSeen" => Ty::Texts,
        "BounceLevel" | "ExpandedWidth" | "CollapsedScale" | "ExpandedScale" => Ty::Double,
        "NotchPosition" | "WeatherLatitude" | "WeatherLongitude" => Ty::DoubleOrNull,
        "WinterFeatures" => Ty::Int32,
        "FriendsSince" | "FriendsRelaySince" => Ty::Int64OrNull,
        "FriendsSeenTimes" => Ty::Int64s,
        "WinterSleighSeen" => Ty::DateOrNull,
        "VerityFedAt" => Ty::TimeOrNull,
        "ReadToasts" => Ty::Objects(TOAST),
        "ReminderList" => Ty::Objects(REMINDER),
        "SendQueue" => Ty::Objects(QUEUED),
        "Friends" => Ty::Objects(CARD),
        "FriendInvites" => Ty::Objects(INVITE),
        "PendingFriendRequests" | "IncomingFriendRequests" => Ty::Objects(REQUEST),
        "Scale" => Ty::DoubleOrNull,
        _ if f1_names().iter().any(|n| n == name) => Ty::Bool,
        _ => return None,
    })
}

fn whole(n: &Node) -> Option<i128> {
    match n.value {
        Value::Number if !n.raw.contains(['.', 'e', 'E']) => n.raw.parse().ok(),
        _ => None,
    }
}

fn is_time(n: &Node) -> bool {
    matches!(&n.value, Value::Text(Ok(t)) if Time::read_date_time(t, &|_| 0).is_some())
}

fn is_date(n: &Node) -> bool {
    let Value::Text(Ok(t)) = &n.value else {
        return false;
    };
    let b = t.as_bytes();
    b.len() == 10
        && b[4] == b'-'
        && b[7] == b'-'
        && b.iter()
            .enumerate()
            .all(|(i, c)| i == 4 || i == 7 || c.is_ascii_digit())
        && Time::read_date_time(&format!("{t}T00:00:00"), &|_| 0).is_some()
}

fn list_ok(n: &Node, item: impl Fn(&Node) -> bool) -> bool {
    match &n.value {
        Value::Null => true,
        Value::List(items) => items.iter().all(item),
        _ => false,
    }
}

fn field_ok(f: Field, n: &Node) -> bool {
    let null = n.value == Value::Null;
    match f {
        Field::Text => null || matches!(n.value, Value::Text(Ok(_))),
        Field::Uint32 => whole(n).is_some_and(|v| (0..=u32::MAX as i128).contains(&v)),
        Field::Int64 => whole(n).is_some_and(|v| i64::try_from(v).is_ok()),
        Field::Int64OrNull => null || whole(n).is_some_and(|v| i64::try_from(v).is_ok()),
        Field::Bool => matches!(n.value, Value::Bool(_)),
        Field::Time => is_time(n),
        Field::TimeOrNull => null || is_time(n),
        Field::Texts => list_ok(n, |i| matches!(i.value, Value::Null | Value::Text(Ok(_)))),
        Field::Card => null || object_ok(CARD, n),
    }
}

fn object_ok(fields: &[(&str, Field)], n: &Node) -> bool {
    let Value::Object(members) = &n.value else {
        return false;
    };
    members.iter().all(|(name, v)| {
        let Ok(name) = name else { return false };
        fields
            .iter()
            .find(|(f, _)| f == name)
            .is_none_or(|(_, f)| field_ok(*f, v))
    })
}

fn member_ok(t: Ty, n: &Node) -> bool {
    let null = n.value == Value::Null;
    match t {
        Ty::Text => matches!(n.value, Value::Text(Ok(_))),
        Ty::TextOrNull => null || matches!(n.value, Value::Text(Ok(_))),
        Ty::Texts => list_ok(n, |i| matches!(i.value, Value::Null | Value::Text(Ok(_)))),
        Ty::Double => n.value == Value::Number,
        Ty::DoubleOrNull => null || n.value == Value::Number,
        Ty::Int32 => whole(n).is_some_and(|v| i32::try_from(v).is_ok()),
        Ty::Int64OrNull => null || whole(n).is_some_and(|v| i64::try_from(v).is_ok()),
        Ty::Int64s => list_ok(n, |i| whole(i).is_some_and(|v| i64::try_from(v).is_ok())),
        Ty::DateOrNull => null || is_date(n),
        Ty::TimeOrNull => null || is_time(n),
        Ty::Objects(fields) => list_ok(n, |i| i.value == Value::Null || object_ok(fields, i)),
        Ty::Bool => matches!(n.value, Value::Bool(_)),
    }
}

/// A read `settings.json`.
#[derive(Debug)]
pub struct Read {
    pub doc: Doc,
    /// Members of a wrong type that take their default and keep their raw text (S3, step 6).
    pub defaulted: Vec<String>,
}

/// S3, steps 5 and 6: `Damaged` for a file that is not one object, or for a wrong type inside a critical member.
pub fn read(bytes: &[u8]) -> Result<Read, Damaged> {
    let doc = Doc::parse(bytes)?;
    let mut defaulted = Vec::new();
    for name in doc.names() {
        let (Some(t), Some(n)) = (ty(name), doc.get(name)) else {
            continue;
        };
        if !member_ok(t, n) {
            if CRITICAL.contains(&name) {
                return Err(Damaged);
            }
            defaulted.push(name.to_owned());
        }
    }
    Ok(Read { doc, defaulted })
}

/// 5.5: the sizes `Scale` gives to `CollapsedScale` and `ExpandedScale` where they are not in the file (null counts
/// as 1; a wrong type or an infinite number gives nothing).
pub fn scale_fill(doc: &Doc) -> (Option<f64>, Option<f64>) {
    let scale = match doc.get("Scale") {
        Some(n) if n.value == Value::Null => Some(1.0),
        Some(n) if n.value == Value::Number => n.raw.parse::<f64>().ok().filter(|v| v.is_finite()),
        _ => None,
    };
    let fill = |name| scale.filter(|_| doc.get(name).is_none());
    (fill("CollapsedScale"), fill("ExpandedScale"))
}

/// S5, step 1 for `settings.json`: every F1 member is written (a missing one with `changes` or its F1 default, before
/// the next F1 member the file has), `Scale` never, unknown members stay, `Holm3` last when given.
pub fn render(doc: &Doc, changes: &[(&str, String)], holm3: Option<&str>) -> String {
    let names = f1_names();
    let order: Vec<&str> = names.iter().map(String::as_str).collect();
    let mut all: Vec<(&str, String)> = changes.to_vec();
    for n in &order {
        if doc.get(n).is_none() && !changes.iter().any(|(c, _)| c == n) {
            all.push((n, f1_default(n).unwrap_or_default()));
        }
    }
    let holm3 = holm3.map(|v| {
        let mut s = String::new();
        holm_base::json::write_str(&mut s, v, holm_base::json::Encoder::Default);
        s
    });
    doc.render(
        &all,
        &order,
        &["Scale"],
        holm3.as_deref().map(|r| ("Holm3", r)),
    )
}

/// S3, step 8: `ExpandedWidth` 420 to 820; 0, negative or not a number gives 520; infinity the nearer end.
pub fn safe_width(v: f64) -> f64 {
    if v.is_nan() || v <= 0.0 {
        520.0
    } else {
        v.clamp(420.0, 820.0)
    }
}

/// S3, step 8: `CollapsedScale` and `ExpandedScale` 0.7 to 1.5.
pub fn safe_scale(v: f64) -> f64 {
    if v.is_nan() { 1.0 } else { v.clamp(0.7, 1.5) }
}

/// S3, step 8: `BounceLevel` 0 to 1.5.
pub fn safe_bounce(v: f64) -> f64 {
    if v.is_nan() { 1.0 } else { v.clamp(0.0, 1.5) }
}

/// S3, step 8: `NotchPosition` 0 to 1, else centred.
pub fn safe_position(v: Option<f64>) -> f64 {
    v.filter(|p| (0.0..=1.0).contains(p)).unwrap_or(0.5)
}

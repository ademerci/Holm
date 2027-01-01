//! The five sections (`formats-account.md` 5): reading with raw texts, writing with the relaxed encoder.

use crate::{member, members, relaxed, relaxed_opt};
use holm_base::json::{Node, Source, TextFault, Value, parse};
use holm_base::{base64, text};

/// Kind of a synced setting (5.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Switch,
    Number,
    Text,
    /// `Ai`: text or `null`.
    TextOrNull,
    Texts,
}

use Kind::*;

/// The 76 names of 5.1 in order, with kind and 2.10.1 default as relaxed JSON.
pub const SETTINGS: [(&str, Kind, &str); 76] = [
    ("Animations", Switch, "true"),
    ("Bounce", Switch, "true"),
    ("BounceLevel", Number, "1"),
    ("ReactiveEqualizer", Switch, "true"),
    ("Lyrics", Switch, "false"),
    ("MiniIdle", Switch, "false"),
    ("Draggable", Switch, "false"),
    ("HideOverBrowsers", Switch, "false"),
    ("MediaControls", Switch, "true"),
    ("CheckForUpdatesAutomatically", Switch, "true"),
    ("Ai", TextOrNull, "\"claude\""),
    ("Messages", Switch, "true"),
    ("MutedApps", Texts, "[]"),
    ("QuietHours", Switch, "false"),
    ("QuietFrom", Text, "\"22:00\""),
    ("QuietUntil", Text, "\"07:00\""),
    ("QuietVips", Texts, "[]"),
    ("Downloads", Switch, "true"),
    ("Vpn", Switch, "true"),
    ("Privacy", Switch, "true"),
    ("Calls", Switch, "true"),
    ("PauseForCalls", Switch, "true"),
    ("Screenshots", Switch, "true"),
    ("ScreenshotText", Switch, "true"),
    ("SleepTimer", Switch, "true"),
    ("Notes", Switch, "true"),
    ("Reminders", Switch, "true"),
    ("Calculator", Switch, "true"),
    ("CalculatorKeypad", Switch, "false"),
    ("CalculatorScientific", Switch, "false"),
    ("WebSearch", Switch, "true"),
    ("SearchEngine", Text, "\"google\""),
    ("ClipboardHistory", Switch, "true"),
    ("AppVolume", Switch, "true"),
    ("ClearPasswords", Switch, "true"),
    ("ColorPicker", Switch, "true"),
    ("Focumon", Switch, "true"),
    ("Totp", Switch, "true"),
    ("CapsLock", Switch, "true"),
    ("AllNotifications", Switch, "false"),
    ("TeamsPopups", Switch, "true"),
    ("SpotifyPopups", Switch, "false"),
    ("ClosedNotchMessages", Switch, "true"),
    ("NotchOnlyPopups", Switch, "false"),
    ("Dictation", Switch, "false"),
    ("HotKey", Switch, "true"),
    ("DiskWarning", Switch, "true"),
    ("UsbDrives", Switch, "true"),
    ("Connectivity", Switch, "true"),
    ("Weather", Switch, "true"),
    ("SkyColors", Switch, "true"),
    ("InstrumentLook", Switch, "false"),
    ("AiUsage", Switch, "true"),
    ("AiRings", Switch, "true"),
    ("ClockShowSeconds", Switch, "true"),
    ("ClockShowDate", Switch, "true"),
    ("ClockShowMedia", Switch, "true"),
    ("ClockStyle", Text, "\"light\""),
    ("ClockColor", Text, "\"white\""),
    ("WeatherAutoLocation", Switch, "true"),
    ("Beam", Switch, "true"),
    ("AchievementPopups", Switch, "true"),
    ("ShareActivity", Switch, "true"),
    ("ChatPopups", Switch, "true"),
    (
        "QuickReactions",
        Texts,
        "[\"❤️\",\"\\uD83D\\uDE02\",\"\\uD83D\\uDE2E\",\"\\uD83D\\uDE22\",\"\\uD83D\\uDE21\",\"\\uD83D\\uDC4D\"]",
    ),
    ("Waves", Switch, "true"),
    ("SendFolders", Switch, "true"),
    ("BeamText", Switch, "true"),
    ("SendLater", Switch, "true"),
    ("HomeSections", Texts, "[]"),
    ("HomeHidden", Texts, "[]"),
    ("HomeSwapped", Texts, "[]"),
    ("HomeTools", Texts, "[]"),
    ("HomeHiddenTools", Texts, "[]"),
    ("ShowVerity", Switch, "false"),
    ("VerityInClosedNotch", Switch, "false"),
];

/// The `settings.json` member name of an account name (ACC-011): `Messages` and `Beam` differ.
pub fn file_name(account: &str) -> &str {
    match account {
        "Messages" => "TeamsMessages",
        "Beam" => "AirDrop",
        n => n,
    }
}

/// The account name of a `settings.json` name; `None` outside the 76 (W4).
pub fn account_name(file: &str) -> Option<&'static str> {
    let n = match file {
        "TeamsMessages" => "Messages",
        "AirDrop" => "Beam",
        "Messages" | "Beam" => return None,
        n => n,
    };
    SETTINGS.iter().find(|s| s.0 == n).map(|s| s.0)
}

/// Kind of a synced name.
pub fn kind_of(name: &str) -> Option<Kind> {
    SETTINGS.iter().find(|s| s.0 == name).map(|s| s.1)
}

/// Does a value read in the kind of its setting (5.1, M1.3)?
pub fn reads_as(kind: Kind, n: &Node) -> bool {
    let text_ok = |n: &Node| matches!(n.value, Value::Text(Ok(_)));
    match kind {
        Switch => matches!(n.value, Value::Bool(_)),
        Number => n.value == Value::Number && n.raw.parse::<f64>().is_ok_and(f64::is_finite),
        Text => text_ok(n),
        TextOrNull => n.value == Value::Null || text_ok(n),
        Texts => matches!(&n.value, Value::List(l) if l.iter().all(text_ok)),
    }
}

/// How a section read ended (`account-sync.md` *Events*, `Fetched`).
#[derive(Clone, Debug, PartialEq)]
pub enum Read<T> {
    /// No document, no `data`, or the plain JSON `null` (J-N).
    Missing,
    Opened(T),
    Unreadable,
}

fn has_bad_utf8(n: &Node) -> bool {
    match &n.value {
        Value::Text(Err(TextFault::BadUtf8)) => true,
        Value::List(l) => l.iter().any(has_bad_utf8),
        Value::Object(m) => m
            .iter()
            .any(|(k, v)| *k == Err(TextFault::BadUtf8) || has_bad_utf8(v)),
        _ => false,
    }
}

/// Plain bytes to a root node: `Ok(None)` for `null`, `Err` for unreadable (BOM, not JSON, bad UTF-8).
#[allow(clippy::result_unit_err)]
pub fn plain_root(bytes: &[u8]) -> Result<Option<Node>, ()> {
    if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
        return Err(());
    }
    let n = parse(bytes, Source::Network).map_err(|_| ())?;
    if has_bad_utf8(&n) {
        return Err(());
    }
    Ok((n.value != Value::Null).then_some(n))
}

fn read_with<T>(bytes: &[u8], f: impl FnOnce(&Node) -> Option<T>) -> Read<T> {
    match plain_root(bytes) {
        Err(()) => Read::Unreadable,
        Ok(None) => Read::Missing,
        Ok(Some(n)) => f(&n).map_or(Read::Unreadable, Read::Opened),
    }
}

/// An optional object member: missing gives `Some(None)`; `null` or another kind gives `None` (unreadable).
fn obj<'a>(m: &[(&str, &'a Node)], name: &str) -> Option<Option<Vec<(&'a str, &'a Node)>>> {
    match member(m, name) {
        None => Some(None),
        Some(n) => members(n).map(Some),
    }
}

fn long(n: &Node) -> Option<i64> {
    (n.value == Value::Number)
        .then(|| n.raw.parse().ok())
        .flatten()
}

/// A text or `null` member; missing is `None` inside; another kind refuses.
fn opt_text(m: &[(&str, &Node)], name: &str) -> Option<Option<String>> {
    match member(m, name).map(|n| &n.value) {
        None | Some(Value::Null) => Some(None),
        Some(Value::Text(Ok(s))) => Some(Some(s.clone())),
        Some(Value::Text(Err(_))) => Some(None),
        _ => None,
    }
}

// ---------------------------------------------------------------- settings (5.1)

/// A read settings section: names in the order read, raw value texts and stamps.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Settings {
    pub values: Vec<(String, String)>,
    pub stamps: Vec<(String, i64)>,
}

impl Settings {
    pub fn value(&self, name: &str) -> Option<&str> {
        self.values
            .iter()
            .find(|v| v.0 == name)
            .map(|v| v.1.as_str())
    }
    /// Missing stamp = 0.
    pub fn stamp(&self, name: &str) -> i64 {
        self.stamps.iter().find(|v| v.0 == name).map_or(0, |v| v.1)
    }
}

pub fn read_settings(bytes: &[u8]) -> Read<Settings> {
    read_with(bytes, |n| {
        let m = members(n)?;
        let mut s = Settings::default();
        for (k, v) in obj(&m, "Values")?.unwrap_or_default() {
            s.values.retain(|e| e.0 != k);
            s.values.push((k.into(), v.raw.clone()));
        }
        for (k, v) in obj(&m, "Stamps")?.unwrap_or_default() {
            let t = long(v)?;
            s.stamps.retain(|e| e.0 != k);
            s.stamps.push((k.into(), t));
        }
        Some(s)
    })
}

/// Writes a settings section: `Values` and `Stamps` with the raw texts given, in the given order.
pub fn write_settings(entries: &[(String, String, i64)]) -> String {
    let v: Vec<String> = entries
        .iter()
        .map(|(n, r, _)| format!("{}:{r}", relaxed(n)))
        .collect();
    let s: Vec<String> = entries
        .iter()
        .map(|(n, _, t)| format!("{}:{t}", relaxed(n)))
        .collect();
    format!(
        "{{\"Values\":{{{}}},\"Stamps\":{{{}}}}}",
        v.join(","),
        s.join(",")
    )
}

/// G2: the section with every default and stamp 0.
pub fn default_settings() -> String {
    write_settings(&SETTINGS.map(|(n, _, d)| (n.to_owned(), d.to_owned(), 0)))
}

// ---------------------------------------------------------------- achievements (5.2)

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Trophies {
    pub counters: Vec<(String, i64)>,
    pub unlocked: Vec<(String, i64)>,
    /// The text as read, usable or not (M3).
    pub streak_day: Option<String>,
}

pub fn read_trophies(bytes: &[u8]) -> Read<Trophies> {
    read_with(bytes, |n| {
        let m = members(n)?;
        let pairs = |name| -> Option<Vec<(String, i64)>> {
            let mut out: Vec<(String, i64)> = Vec::new();
            for (k, v) in obj(&m, name)?.unwrap_or_default() {
                let t = long(v)?;
                out.retain(|e| e.0 != k);
                out.push((k.into(), t));
            }
            Some(out)
        };
        let streak_day = match member(&m, "StreakDay").map(|n| &n.value) {
            None | Some(Value::Null) => None,
            Some(Value::Text(Ok(s))) => Some(s.clone()),
            _ => return None,
        };
        Some(Trophies {
            counters: pairs("Counters")?,
            unlocked: pairs("Unlocked")?,
            streak_day,
        })
    })
}

pub fn write_trophies(t: &Trophies) -> String {
    let pairs = |p: &[(String, i64)]| {
        p.iter()
            .map(|(k, v)| format!("{}:{v}", relaxed(k)))
            .collect::<Vec<_>>()
            .join(",")
    };
    format!(
        "{{\"Counters\":{{{}}},\"Unlocked\":{{{}}},\"StreakDay\":{}}}",
        pairs(&t.counters),
        pairs(&t.unlocked),
        relaxed_opt(t.streak_day.as_deref())
    )
}

/// A Gregorian `yyyy-MM-dd`.
pub fn is_day(s: &str) -> bool {
    let b = s.as_bytes();
    if b.len() != 10 || b[4] != b'-' || b[7] != b'-' {
        return false;
    }
    let digits = |r: std::ops::Range<usize>| {
        b[r.clone()]
            .iter()
            .all(u8::is_ascii_digit)
            .then(|| s[r].parse::<u32>().ok())
            .flatten()
    };
    let (Some(y), Some(m), Some(d)) = (digits(0..4), digits(5..7), digits(8..10)) else {
        return false;
    };
    let leap = (y % 4 == 0 && y % 100 != 0) || y % 400 == 0;
    let days = [
        31,
        if leap { 29 } else { 28 },
        31,
        30,
        31,
        30,
        31,
        31,
        30,
        31,
        30,
        31,
    ];
    y >= 1 && (1..=12).contains(&m) && d >= 1 && d <= days[m as usize - 1]
}

// ---------------------------------------------------------------- profile (5.3, 5.6)

/// The four texts of a profile, exactly as they stand.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Profile {
    pub name: Option<String>,
    pub status: Option<String>,
    pub color: Option<String>,
    pub picture: Option<String>,
}

impl Profile {
    /// The profile hash of 5.3: 64 capital hex digits.
    pub fn hash(&self) -> String {
        let t = |s: &Option<String>| s.clone().unwrap_or_default();
        let joined = format!(
            "{}\n{}\n{}\n{}",
            t(&self.name),
            t(&self.status),
            t(&self.color),
            t(&self.picture)
        );
        holm_crypto::sha256(&[joined.as_bytes()])
            .iter()
            .map(|b| format!("{b:02X}"))
            .collect()
    }
    /// Cleaned by the reading rules of 5.3 (a part that fails is `None`).
    pub fn cleaned(&self) -> Profile {
        Profile {
            name: self.name.as_deref().and_then(|s| text::clean_line(s, 40)),
            status: self.status.as_deref().and_then(|s| text::clean_line(s, 60)),
            color: self.color.as_deref().and_then(color),
            picture: self.picture.as_deref().and_then(picture),
        }
    }
    /// All four members null or empty (M2 exception).
    pub fn is_empty(&self) -> bool {
        [&self.name, &self.status, &self.color, &self.picture]
            .iter()
            .all(|s| s.as_deref().unwrap_or("").is_empty())
    }
}

/// A profile section as received, with its stamp.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProfileSection {
    pub profile: Profile,
    pub stamp: i64,
}

pub fn read_profile(bytes: &[u8]) -> Read<ProfileSection> {
    read_with(bytes, |n| {
        let m = members(n)?;
        let stamp = match member(&m, "Stamp") {
            None => 0,
            Some(n) => long(n)?,
        };
        Some(ProfileSection {
            profile: Profile {
                name: opt_text(&m, "Name")?,
                status: opt_text(&m, "Status")?,
                color: opt_text(&m, "Color")?,
                picture: opt_text(&m, "Picture")?,
            },
            stamp,
        })
    })
}

pub fn write_profile(p: &Profile, stamp: i64) -> String {
    format!(
        "{{\"Name\":{},\"Status\":{},\"Color\":{},\"Picture\":{},\"Stamp\":{stamp}}}",
        relaxed_opt(p.name.as_deref()),
        relaxed_opt(p.status.as_deref()),
        relaxed_opt(p.color.as_deref()),
        relaxed_opt(p.picture.as_deref())
    )
}

/// 5.3 `Color`: `#` and six hex digits, then ASCII upper case.
pub fn color(s: &str) -> Option<String> {
    let b = s.as_bytes();
    (b.len() == 7 && b[0] == b'#' && b[1..].iter().all(u8::is_ascii_hexdigit))
        .then(|| s.to_ascii_uppercase())
}

/// 5.6: the picture check; the trimmed text as received, or `None`.
pub fn picture(s: &str) -> Option<String> {
    let t = s.trim();
    if t.is_empty() || text::length(t) > 131_072 {
        return None;
    }
    let b = base64::decode(t)?;
    if b.is_empty() || b.len() > 65_536 {
        return None;
    }
    let (w, h) = picture_size(&b)?;
    ((1..=512).contains(&w) && (1..=512).contains(&h)).then(|| t.to_owned())
}

fn picture_size(b: &[u8]) -> Option<(u32, u32)> {
    let be32 = |i: usize| u32::from_be_bytes(b[i..i + 4].try_into().unwrap());
    let le16 = |i: usize| u16::from_le_bytes([b[i], b[i + 1]]) as u32;
    let le24 = |i: usize| b[i] as u32 | (b[i + 1] as u32) << 8 | (b[i + 2] as u32) << 16;
    if b.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]) {
        return (b.len() >= 24 && &b[12..16] == b"IHDR").then(|| (be32(16), be32(20)));
    }
    if b.starts_with(&[0xFF, 0xD8, 0xFF]) {
        return (b.len() >= 4).then(|| jpeg(b)).flatten();
    }
    if b.starts_with(b"GIF87a") || b.starts_with(b"GIF89a") {
        return (b.len() >= 10).then(|| (le16(6), le16(8)));
    }
    if b.len() >= 16 && b.starts_with(b"RIFF") && &b[8..12] == b"WEBP" {
        return match &b[12..16] {
            b"VP8 " if b.len() >= 30 && b[23..26] == [0x9D, 0x01, 0x2A] => {
                Some((le16(26) & 0x3FFF, le16(28) & 0x3FFF))
            }
            b"VP8L" if b.len() >= 25 && b[20] == 0x2F => {
                let v = u32::from_le_bytes(b[21..25].try_into().unwrap());
                Some(((v & 0x3FFF) + 1, ((v >> 14) & 0x3FFF) + 1))
            }
            b"VP8X" if b.len() >= 30 && u32::from_le_bytes(b[16..20].try_into().unwrap()) >= 10 => {
                Some((le24(24) + 1, le24(27) + 1))
            }
            _ => None,
        };
    }
    None
}

/// The JPEG walk of 5.6.
fn jpeg(b: &[u8]) -> Option<(u32, u32)> {
    let mut i = 2;
    while b.len() - i >= 2 {
        if b[i] != 0xFF {
            return None;
        }
        while i < b.len() && b[i] == 0xFF {
            i += 1;
        }
        let m = *b.get(i)?;
        i += 1;
        match m {
            0xD8 | 0x01 | 0xD0..=0xD7 => continue,
            0xD9 | 0xDA => return None,
            _ => {}
        }
        if i + 2 > b.len() {
            return None;
        }
        let len = u16::from_be_bytes([b[i], b[i + 1]]) as usize;
        if len < 2 || i + len > b.len() {
            return None;
        }
        if matches!(m, 0xC0..=0xC3 | 0xC5..=0xC7 | 0xC9..=0xCB | 0xCD..=0xCF) {
            if len < 7 {
                return None;
            }
            let h = u16::from_be_bytes([b[i + 3], b[i + 4]]) as u32;
            let w = u16::from_be_bytes([b[i + 5], b[i + 6]]) as u32;
            return Some((w, h));
        }
        i += len;
    }
    None
}

// ---------------------------------------------------------------- friends (5.4)

/// One friend entry of the account, after the checks of 5.4.
#[derive(Clone, Debug, PartialEq)]
pub enum Entry {
    /// Passed checks 1 and 2.
    Friend(FriendEntry),
    /// Failed check 1 or 2: kept with its raw text.
    Skipped(String),
}

/// A checked entry: cleaned values, and the raw text of each member as read (for rewriting, 5.4 *Bytes*).
#[derive(Clone, Debug, PartialEq)]
pub struct FriendEntry {
    pub key: String,
    pub topic: String,
    pub name: String,
    pub server: Option<String>,
    pub picture: Option<String>,
    pub status: Option<String>,
    pub color: Option<String>,
    pub added: i64,
    /// The whole entry's raw text.
    pub raw: String,
    /// Raw text per member name, for the members the entry has.
    pub raws: Vec<(String, String)>,
}

impl FriendEntry {
    pub fn raw_of(&self, name: &str) -> Option<&str> {
        self.raws.iter().find(|r| r.0 == name).map(|r| r.1.as_str())
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Friends {
    pub entries: Vec<Entry>,
    /// Canonical key (or as written) → time, the later of duplicates; order read.
    pub removed: Vec<(String, i64)>,
}

/// The canonical key text, or `None` (check 1).
pub fn canonical_key(s: &str) -> Option<String> {
    holm_crypto::KeyText::parse(s.trim())
        .ok()
        .map(|k| k.as_str().to_owned())
}

/// Check 2 for a friend's topic.
pub fn topic_ok(s: &str) -> bool {
    let t = s.trim();
    (1..=64).contains(&t.len())
        && t.bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-')
}

/// Check 4: a relay read from the account. `check` is the server check of `formats-identity.md` 6.4.
pub fn friend_server(s: Option<&str>, check: &dyn Fn(&str) -> bool) -> Option<String> {
    let t = s?.trim().trim_end_matches('/');
    (!t.is_empty() && check(t)).then(|| t.to_owned())
}

pub fn read_friends(bytes: &[u8], check: &dyn Fn(&str) -> bool) -> Read<Friends> {
    read_with(bytes, |n| {
        let m = members(n)?;
        let mut out = Friends::default();
        let list = match member(&m, "Friends") {
            None => Vec::new(),
            Some(Node {
                value: Value::List(l),
                ..
            }) => l.iter().collect(),
            Some(_) => return None,
        };
        for e in list {
            let em = members(e)?;
            let (key, topic) = (opt_text(&em, "Key")?, opt_text(&em, "Topic")?);
            let (name, server) = (opt_text(&em, "Name")?, opt_text(&em, "Server")?);
            let (pic, status, col) = (
                opt_text(&em, "Picture")?,
                opt_text(&em, "Status")?,
                opt_text(&em, "Color")?,
            );
            let added = match member(&em, "Added") {
                None => 0,
                Some(n) if n.value == Value::Null => return None,
                Some(n) => long(n)?,
            };
            let key = key.as_deref().and_then(canonical_key);
            let topic = topic.filter(|t| topic_ok(t));
            let (Some(key), Some(topic)) = (key, topic) else {
                out.entries.push(Entry::Skipped(e.raw.clone()));
                continue;
            };
            let f = FriendEntry {
                key: key.clone(),
                topic: topic.trim().to_owned(),
                name: name
                    .as_deref()
                    .and_then(|s| text::clean_line(s, 40))
                    .unwrap_or_else(|| "Friend".into()),
                server: friend_server(server.as_deref(), check),
                picture: pic.as_deref().and_then(picture),
                status: status.as_deref().and_then(|s| text::clean_line(s, 60)),
                color: col.as_deref().and_then(color),
                added,
                raw: e.raw.clone(),
                raws: em
                    .iter()
                    .map(|(k, v)| ((*k).to_owned(), v.raw.clone()))
                    .collect(),
            };
            // Duplicates: one friend, at the first one's place (5.4).
            let first = out.entries.iter_mut().find_map(|x| match x {
                Entry::Friend(g) if g.key == key => Some(g),
                _ => None,
            });
            match first {
                None => out.entries.push(Entry::Friend(f)),
                Some(g) => {
                    g.added = g.added.max(f.added);
                    for (mine, theirs, name) in [
                        (&mut g.picture, f.picture, "Picture"),
                        (&mut g.status, f.status, "Status"),
                        (&mut g.color, f.color, "Color"),
                    ] {
                        if mine.is_none() && theirs.is_some() {
                            *mine = theirs;
                            let raw = f.raws.iter().find(|r| r.0 == name).cloned();
                            g.raws.retain(|r| r.0 != name);
                            g.raws.extend(raw);
                        }
                    }
                    g.raw.clear(); // merged: rewritten, never its raw text
                }
            }
        }
        for (k, v) in obj(&m, "Removed")?.unwrap_or_default() {
            let t = long(v)?;
            let k = canonical_key(k).unwrap_or_else(|| k.to_owned());
            match out.removed.iter_mut().find(|e| e.0 == k) {
                Some(e) => e.1 = e.1.max(t),
                None => out.removed.push((k, t)),
            }
        }
        Some(out)
    })
}

// ---------------------------------------------------------------- identity (5.5)

/// A readable identity section.
pub struct IdentitySection {
    pub identity: holm_crypto::Identity,
    /// The relay as received (after the judgement of 5.5: `None` when refused).
    pub server: Option<String>,
    /// The received relay was refused (unsafe, blocked or local).
    pub server_refused: bool,
    pub stamp: i64,
}

impl IdentitySection {
    pub fn fingerprint(&self) -> String {
        fingerprint(&self.identity)
    }
}

/// `Topic|SPKI` (5.5).
pub fn fingerprint(id: &holm_crypto::Identity) -> String {
    format!("{}|{}", id.inbox(), id.public_text().as_str())
}

/// The relay of an identity taken from the account (5.5, CRY-026): `(kept, refused)`.
pub fn identity_server(s: Option<&str>, check: &dyn Fn(&str) -> bool) -> (Option<String>, bool) {
    match s {
        None => (None, false),
        Some(t) if t.trim().is_empty() => (Some(t.to_owned()), false),
        Some(t) if check(t.trim().trim_end_matches('/')) => (Some(t.to_owned()), false),
        Some(_) => (None, true),
    }
}

pub fn read_identity(bytes: &[u8], check: &dyn Fn(&str) -> bool) -> Read<IdentitySection> {
    read_with(bytes, |n| {
        let m = members(n)?;
        let topic = opt_text(&m, "Topic")?.unwrap_or_default();
        let key = opt_text(&m, "Key")?.unwrap_or_default();
        let (server, server_refused) = identity_server(opt_text(&m, "Server")?.as_deref(), check);
        let stamp = match member(&m, "Stamp") {
            None => 0,
            Some(n) => long(n)?,
        };
        let der = base64::decode(&key).filter(|b| !b.is_empty())?;
        let identity = holm_crypto::Identity::from_pkcs8(&der, &topic).ok()?;
        Some(IdentitySection {
            identity,
            server,
            server_refused,
            stamp,
        })
    })
}

/// The identity section JSON (wiped buffer: it holds the private key).
pub fn write_identity(
    id: &holm_crypto::Identity,
    server: Option<&str>,
    stamp: i64,
) -> holm_base::Zeroizing<String> {
    let key = holm_base::Zeroizing::new(base64::encode(id.to_pkcs8().expose()));
    holm_base::Zeroizing::new(format!(
        "{{\"Topic\":{},\"Server\":{},\"Key\":{},\"Stamp\":{stamp}}}",
        relaxed(id.inbox()),
        relaxed_opt(server),
        relaxed(&key)
    ))
}

/// Compare a raw value with another by value.
pub fn same_value(a: &str, b: &str) -> bool {
    match (crate::canon_text(a), crate::canon_text(b)) {
        (Some(x), Some(y)) => x == y,
        _ => a == b,
    }
}

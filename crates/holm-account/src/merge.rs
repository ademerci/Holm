//! The pure merge of `account-sync.md` M0 to M4 and the identity decision I2. No clock, no disk, no network:
//! everything comes in as values, `now` in Unix ms.

use crate::file::{State, get, put};
use crate::section::{
    self, Entry, FriendEntry, Friends, Kind, Profile, ProfileSection, Read, SETTINGS, Settings,
    Trophies,
};
use crate::{YEAR_MS, canon_text, relaxed, relaxed_opt};
use holm_base::text::cmp_utf16;
use std::cmp::Ordering;

/// One synced setting as this computer holds it (M1.1): the relaxed JSON of the current value, keyed by the account
/// name.
#[derive(Clone, Debug, PartialEq)]
pub struct LocalSetting {
    pub name: String,
    pub text: String,
    /// Defaulted on read (M1.5).
    pub defaulted: bool,
    /// Held by the unanswered settings question (M1.8).
    pub held: bool,
}

/// A friend here (`settings.json` `Friends`), the texts exactly as stored.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LocalFriend {
    pub key: String,
    pub topic: String,
    pub name: String,
    pub server: Option<String>,
    pub picture: Option<String>,
    pub status: Option<String>,
    pub color: Option<String>,
}

/// Everything the merge reads here (conflict 4): borrowed parts of `Loaded`, the trophies copy, `SyncStamps`.
#[derive(Clone, Debug, Default)]
pub struct Local {
    pub settings: Vec<LocalSetting>,
    pub profile: Profile,
    pub friends: Vec<LocalFriend>,
    /// Blocked canonical keys (`friends.md` B2).
    pub blocked: Vec<String>,
    pub trophies: Trophies,
    /// `holm3.json` `SyncStamps`.
    pub stamps: Vec<(String, i64)>,
}

/// What was read (S3) for the four merged sections.
#[derive(Clone, Debug)]
pub struct Remote {
    pub settings: Read<Settings>,
    pub profile: Read<ProfileSection>,
    pub friends: Read<Friends>,
    pub trophies: Read<Trophies>,
}

/// Switches of the round.
#[derive(Clone, Debug, Default)]
pub struct Round {
    pub now: i64,
    /// The day after today by the local calendar, `yyyy-MM-dd` (M3).
    pub tomorrow: String,
    /// M4.8: the question is open or I2 says the friends wait.
    pub skip_friends: bool,
}

/// Values to apply here (M6) and facts to send (S5).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Outcome {
    /// Account name and new relaxed value of each setting a winning remote changed.
    pub settings_changed: Vec<(String, String)>,
    /// The cleaned remote profile when it won.
    pub profile: Option<Profile>,
    /// The merged friends list when M4 changed it here.
    pub friends: Option<Vec<LocalFriend>>,
    pub added: Vec<String>,
    pub removed: Vec<String>,
    pub updated: Vec<String>,
    /// M3's values for `TrophiesSynced`.
    pub trophies: Trophies,
    /// Sections to write with their plain JSON, in the order of S7.
    pub writes: Vec<(&'static str, String)>,
    pub state: State,
    /// `SyncStamps` entries read by this round per section, pruned when the section needs no write or is written.
    pub read_stamps: Vec<(&'static str, String, i64)>,
    /// M1.8: a held setting kept the settings from being complete.
    pub held: bool,
}

fn stamp_of(l: &Local, key: &str) -> Option<i64> {
    get(&l.stamps, key).copied()
}

/// M0: a `SyncStamps` entry for a change heard at `now`: `max(now, current + 1)`.
pub fn stamp_change(stamps: &mut Vec<(String, i64)>, state: &State, key: &str, now: i64) {
    let recorded = if let Some(n) = key.strip_prefix("setting:") {
        get(&state.settings_stamps, n).copied()
    } else if key == "profile" {
        Some(state.profile_stamp)
    } else if let Some(k) = key.strip_prefix("friend-added:") {
        get(&state.friends_added, k).copied()
    } else if let Some(k) = key.strip_prefix("friend-removed:") {
        get(&state.friends_removed, k).copied()
    } else {
        None
    };
    let current = get(stamps, key).copied().into_iter().chain(recorded).max();
    put(stamps, key, current.map_or(now, |c| now.max(c + 1)));
}

fn same(a: &str, b: &str) -> bool {
    section::same_value(a, b)
}

/// The relaxed form of a raw value (W2: what this computer writes of a value it holds).
fn relaxed_form(raw: &str) -> String {
    canon_text(raw).unwrap_or_else(|| raw.to_owned())
}

pub fn merge(local: &Local, state: &State, remote: &Remote, round: &Round) -> Outcome {
    let mut out = Outcome {
        state: state.clone(),
        ..Outcome::default()
    };
    merge_settings(local, state, &remote.settings, round, &mut out);
    merge_profile(local, state, &remote.profile, round, &mut out);
    merge_trophies(local, &remote.trophies, round, &mut out);
    if !round.skip_friends {
        merge_friends(local, state, &remote.friends, round, &mut out);
    }
    let order = crate::SECTIONS;
    out.writes
        .sort_by_key(|w| order.iter().position(|s| *s == w.0));
    out
}

// ---------------------------------------------------------------- M1

fn merge_settings(l: &Local, st: &State, r: &Read<Settings>, round: &Round, out: &mut Outcome) {
    let remote = match r {
        Read::Unreadable => return, // state carried over, nothing written
        Read::Missing => None,
        Read::Opened(s) => Some(s),
    };
    let mut merged: Vec<(String, String, i64)> = Vec::new();
    let mut write = remote.is_none();
    let mut skip_section = false;
    for (name, kind, default) in SETTINGS {
        let ls = l.settings.iter().find(|s| s.name == name);
        let text = ls.map_or(default.to_owned(), |s| s.text.clone());
        let key = format!("setting:{name}");
        let rv = remote.and_then(|s| s.value(name).map(|v| (v.to_owned(), s.stamp(name))));
        if ls.is_some_and(|s| s.held) {
            match &rv {
                Some((v, t)) => merged.push((name.into(), v.clone(), *t)),
                None => skip_section = true,
            }
            out.held = true;
            continue;
        }
        if let Some(t) = stamp_of(l, &key) {
            out.read_stamps.push(("settings", key.clone(), t));
        }
        // M0
        let defaulted = ls.is_some_and(|s| s.defaulted);
        let recorded = get(&st.settings_values, name);
        let rec_stamp = get(&st.settings_stamps, name).copied().unwrap_or(0);
        let (changed, lstamp) = match recorded {
            None => (false, 0),
            _ if defaulted => (false, 0),
            Some(v) if same(v, &text) => (false, rec_stamp),
            Some(_) => (
                true,
                stamp_of(l, &key).unwrap_or(round.now).max(rec_stamp + 1),
            ),
        };
        let remote_wins = |rv: &(String, i64)| {
            rv.1 > lstamp
                || (rv.1 == lstamp && (lstamp == 0 || cmp_utf16(&rv.0, &text) == Ordering::Greater))
        };
        let reads = |raw: &str| {
            holm_base::json::parse(raw.as_bytes(), holm_base::json::Source::Network)
                .is_ok_and(|n| section::reads_as(kind, &n))
        };
        let (m_raw, m_stamp, local_after);
        if name == "Ai" && text == "\"custom\"" {
            // M1.4: a local custom is never written.
            (m_raw, m_stamp) = rv.clone().unwrap_or(("\"custom\"".into(), 0));
            local_after = text.clone();
        } else if let Some(rv) = rv
            .as_ref()
            .filter(|rv| !reads(&rv.0) || (kind == Kind::TextOrNull && same(&rv.0, "\"custom\"")))
        {
            // M1.3 and M1.4: kept in the account unless a local change wins.
            if changed && !remote_wins(rv) {
                (m_raw, m_stamp) = (text.clone(), lstamp);
            } else {
                (m_raw, m_stamp) = rv.clone();
            }
            local_after = text.clone();
        } else if let Some(rv) = rv.as_ref().filter(|rv| remote_wins(rv)) {
            (m_raw, m_stamp) = rv.clone();
            let applied = relaxed_form(&rv.0);
            if !same(&rv.0, &text) {
                out.settings_changed.push((name.into(), applied.clone()));
            }
            local_after = applied;
        } else {
            (m_raw, m_stamp) = (text.clone(), lstamp);
            local_after = text.clone();
        }
        match &rv {
            None => write = true,
            Some((v, t)) if !same(v, &m_raw) || m_stamp > *t => write = true,
            _ => {}
        }
        put(&mut out.state.settings_values, name, local_after);
        put(&mut out.state.settings_stamps, name, m_stamp);
        merged.push((name.into(), m_raw, m_stamp));
    }
    if skip_section || !write {
        return;
    }
    // Order: the account's names first (W1), new names last in the order of 5.1.
    let pos = |n: &str| {
        remote
            .and_then(|s| s.values.iter().position(|v| v.0 == n))
            .unwrap_or(usize::MAX)
    };
    merged.sort_by_key(|m| pos(&m.0)); // stable: 5.1 order among the new ones
    out.writes
        .push(("settings", section::write_settings(&merged)));
}

// ---------------------------------------------------------------- M2

fn merge_profile(
    l: &Local,
    st: &State,
    r: &Read<ProfileSection>,
    round: &Round,
    out: &mut Outcome,
) {
    let remote = match r {
        Read::Unreadable => return,
        Read::Missing => None,
        Read::Opened(p) => Some(p),
    };
    let lhash = l.profile.hash();
    if let Some(t) = stamp_of(l, "profile") {
        out.read_stamps.push(("profile", "profile".into(), t));
    }
    let first = st.profile_hash.is_none();
    let lstamp = match &st.profile_hash {
        None => 0,
        Some(h) if *h == lhash => st.profile_stamp,
        Some(_) => stamp_of(l, "profile")
            .unwrap_or(round.now)
            .max(st.profile_stamp + 1),
    };
    let local_wins = |stamp: i64, out: &mut Outcome| {
        out.writes
            .push(("profile", section::write_profile(&l.profile, stamp)));
        out.state.profile_hash = Some(lhash.clone());
        out.state.profile_stamp = stamp;
    };
    let Some(rp) = remote else {
        return local_wins(lstamp, out);
    };
    let cleaned = rp.profile.cleaned();
    if cleaned.hash() == lhash {
        out.state.profile_hash = Some(lhash);
        out.state.profile_stamp = rp.stamp;
        return;
    }
    if first && rp.profile.is_empty() {
        return local_wins(rp.stamp + 1, out);
    }
    let rwins =
        rp.stamp > lstamp || (rp.stamp == lstamp && (lstamp == 0 || rp.profile.hash() > lhash));
    if rwins {
        out.state.profile_hash = Some(cleaned.hash());
        out.state.profile_stamp = rp.stamp;
        out.profile = Some(cleaned);
    } else {
        local_wins(lstamp, out);
    }
}

// ---------------------------------------------------------------- M3

fn usable_day(d: &Option<String>, tomorrow: &str) -> Option<String> {
    d.clone()
        .filter(|d| section::is_day(d) && d.as_str() <= tomorrow)
}

fn merge_trophies(l: &Local, r: &Read<Trophies>, round: &Round, out: &mut Outcome) {
    let mine = &l.trophies;
    let remote = match r {
        Read::Unreadable => {
            out.trophies = mine.clone();
            return;
        }
        Read::Missing => None,
        Read::Opened(t) => Some(t),
    };
    let empty = Trophies::default();
    let theirs = remote.unwrap_or(&empty);
    let join = |a: &[(String, i64)], b: &[(String, i64)], pick: fn(i64, i64) -> i64| {
        let mut m: Vec<(String, i64)> = a.to_vec(); // account order first
        for (k, v) in b {
            match m.iter_mut().find(|e| e.0 == *k) {
                Some(e) => e.1 = pick(e.1, *v),
                None => m.push((k.clone(), *v)),
            }
        }
        m
    };
    let day_local = usable_day(&mine.streak_day, &round.tomorrow);
    let day_remote = usable_day(&theirs.streak_day, &round.tomorrow);
    let merged_day = day_local.clone().max(day_remote);
    let mut section_out = Trophies {
        counters: join(&theirs.counters, &mine.counters, i64::max),
        unlocked: join(&theirs.unlocked, &mine.unlocked, i64::min),
        streak_day: merged_day.clone(),
    };
    // Values for here, in this computer's order.
    out.trophies = Trophies {
        counters: join(&mine.counters, &theirs.counters, i64::max),
        unlocked: join(&mine.unlocked, &theirs.unlocked, i64::min),
        streak_day: merged_day.clone().or(mine.streak_day.clone()),
    };
    // An unusable remote day later by text order is written back unchanged.
    if theirs.streak_day.as_deref() > merged_day.as_deref() {
        section_out.streak_day = theirs.streak_day.clone();
    }
    let by_value = |a: &[(String, i64)], b: &[(String, i64)]| {
        a.len() == b.len() && a.iter().all(|(k, v)| get(b, k) == Some(v))
    };
    let differs = remote.is_none()
        || !by_value(&section_out.counters, &theirs.counters)
        || !by_value(&section_out.unlocked, &theirs.unlocked)
        || section_out.streak_day != theirs.streak_day;
    if differs {
        out.writes
            .push(("achievements", section::write_trophies(&section_out)));
    }
}

// ---------------------------------------------------------------- M4

fn merge_friends(l: &Local, st: &State, r: &Read<Friends>, round: &Round, out: &mut Outcome) {
    let remote = match r {
        Read::Unreadable => return,
        Read::Missing => None,
        Read::Opened(f) => Some(f),
    };
    let empty = Friends::default();
    let acc = remote.unwrap_or(&empty);
    let acc_entry = |k: &str| {
        acc.entries.iter().find_map(|e| match e {
            Entry::Friend(f) if f.key == k => Some(f),
            _ => None,
        })
    };
    let acc_added = |k: &str| acc_entry(k).map(|f| f.added);
    let acc_removed = |k: &str| get(&acc.removed, k).copied();
    // Local friends with their canonical key; those without one take no part.
    let here: Vec<(Option<String>, &LocalFriend)> = l
        .friends
        .iter()
        .map(|f| (section::canonical_key(&f.key), f))
        .collect();
    let present = |k: &str| here.iter().any(|(c, _)| c.as_deref() == Some(k));
    let known = |k: &str| st.friends_known.iter().any(|x| x == k);

    // Every key that takes part.
    let mut keys: Vec<String> = Vec::new();
    let mut add_key = |k: &str| {
        if !keys.iter().any(|x| x == k) {
            keys.push(k.to_owned());
        }
    };
    for (c, _) in &here {
        if let Some(c) = c {
            add_key(c);
        }
    }
    for k in &st.friends_known {
        add_key(k);
    }
    for e in &acc.entries {
        if let Entry::Friend(f) = e {
            add_key(&f.key);
        }
    }
    for (k, _) in st
        .friends_added
        .iter()
        .chain(&st.friends_removed)
        .chain(&acc.removed)
    {
        add_key(k);
    }

    struct Times {
        added: i64,
        removed: Option<i64>,
    }
    let mut times: Vec<(String, Times)> = Vec::new();
    for k in &keys {
        let later = |a: Option<i64>, b: Option<i64>| a.into_iter().chain(b).max();
        let mut added_l = get(&st.friends_added, k).copied();
        let mut removed_l = get(&st.friends_removed, k).copied();
        // M4.1: local changes since the last sync.
        if present(k) && !known(k) {
            let sa = stamp_of(l, &format!("friend-added:{k}"));
            let base = later(get(&st.friends_removed, k).copied(), acc_removed(k))
                .map_or(i64::MIN, |t| t + 1);
            added_l = Some(sa.unwrap_or(round.now).max(base));
            if let Some(t) = sa {
                out.read_stamps
                    .push(("friends", format!("friend-added:{k}"), t));
            }
        } else if known(k) && !present(k) {
            let sr = stamp_of(l, &format!("friend-removed:{k}"));
            let base =
                later(get(&st.friends_added, k).copied(), acc_added(k)).map_or(i64::MIN, |t| t + 1);
            removed_l = Some(sr.unwrap_or(round.now).max(base));
            if let Some(t) = sr {
                out.read_stamps
                    .push(("friends", format!("friend-removed:{k}"), t));
            }
        }
        let added = later(added_l, acc_added(k)).unwrap_or(0);
        let removed = later(removed_l, acc_removed(k));
        times.push((k.clone(), Times { added, removed }));
    }
    let t_of = |k: &str| &times.iter().find(|t| t.0 == k).unwrap().1;
    let counts = |k: &str| {
        let t = t_of(k);
        t.removed.is_none_or(|r| t.added > r)
    };
    let blocked = |k: &str| l.blocked.iter().any(|b| b == k);

    // M4.4: the list here.
    let mut list: Vec<LocalFriend> = Vec::new();
    let mut counting: Vec<String> = Vec::new();
    for (c, f) in &here {
        match c {
            None => list.push((*f).clone()),
            Some(k) if counts(k) => {
                let mut f = (*f).clone();
                let marked = stamp_of(l, &format!("friend-card:{k}")).is_some();
                if let (false, Some(a)) = (marked, acc_entry(k)) {
                    let before = f.clone();
                    f.picture = f.picture.or(a.picture.clone());
                    f.status = f.status.or(a.status.clone());
                    f.color = f.color.or(a.color.clone());
                    if f != before {
                        out.updated.push(k.clone());
                    }
                }
                list.push(f);
                counting.push(k.clone());
            }
            Some(k) => out.removed.push(k.clone()),
        }
    }
    for e in &acc.entries {
        if let Entry::Friend(a) = e
            && counts(&a.key)
            && !blocked(&a.key)
            && !counting.contains(&a.key)
        {
            list.push(LocalFriend {
                key: a.key.clone(),
                topic: a.topic.clone(),
                name: a.name.clone(),
                server: a.server.clone(),
                picture: a.picture.clone(),
                status: a.status.clone(),
                color: a.color.clone(),
            });
            counting.push(a.key.clone());
            out.added.push(a.key.clone());
        }
    }
    for k in &counting {
        if let Some(t) = stamp_of(l, &format!("friend-card:{k}")) {
            out.read_stamps
                .push(("friends", format!("friend-card:{k}"), t));
        }
    }
    if !out.added.is_empty() || !out.removed.is_empty() || !out.updated.is_empty() {
        out.friends = Some(list.clone());
    }

    // M4.6: is the section different by value?
    let acc_counting: Vec<&str> = acc
        .entries
        .iter()
        .filter_map(|e| match e {
            Entry::Friend(f) if get(&acc.removed, &f.key).is_none_or(|r| f.added > *r) => {
                Some(f.key.as_str())
            }
            _ => None,
        })
        .collect();
    let cutoff = round.now - YEAR_MS;
    let removed_out: Vec<(String, i64)> = {
        let mut order: Vec<String> = acc.removed.iter().map(|r| r.0.clone()).collect();
        for k in st
            .friends_removed
            .iter()
            .map(|r| &r.0)
            .chain(&st.friends_known)
        {
            if !order.contains(k) {
                order.push(k.clone());
            }
        }
        for k in &keys {
            if !order.contains(k) {
                order.push(k.clone());
            }
        }
        order
            .into_iter()
            .filter(|k| !counting.contains(k))
            .filter_map(|k| {
                let r = keys
                    .contains(&k)
                    .then(|| t_of(&k).removed)
                    .flatten()
                    .or_else(|| acc_removed(&k))?;
                (r > cutoff).then_some((k, r))
            })
            .collect()
    };
    let mut differs = remote.is_none();
    differs |= counting.len() != acc_counting.len()
        || counting.iter().any(|k| !acc_counting.contains(&k.as_str()));
    for k in &counting {
        if let Some(a) = acc_entry(k)
            && a.added != t_of(k).added
        {
            differs = true;
        }
        if stamp_of(l, &format!("friend-card:{k}")).is_some() {
            let f = list
                .iter()
                .find(|f| section::canonical_key(&f.key).as_deref() == Some(k))
                .unwrap();
            let a = acc_entry(k);
            if a.is_none_or(|a| {
                (a.name.as_str(), &a.server, &a.picture, &a.status, &a.color)
                    != (f.name.as_str(), &f.server, &f.picture, &f.status, &f.color)
            }) {
                differs = true;
            }
        }
    }
    let acc_removed_live: Vec<&(String, i64)> = acc
        .removed
        .iter()
        .filter(|(k, t)| *t > cutoff && !acc_counting.contains(&k.as_str()))
        .collect();
    if removed_out.len() != acc_removed_live.len()
        || removed_out
            .iter()
            .any(|(k, t)| get(&acc.removed, k) != Some(t))
    {
        differs = true;
    }

    // State (carried over when not merged: this function is not reached then).
    out.state.friends_known = counting.clone();
    out.state.friends_added = keys
        .iter()
        .filter(|k| counting.contains(k))
        .map(|k| (k.clone(), t_of(k).added))
        .collect();
    out.state.friends_removed = removed_out.clone();

    if !differs {
        return;
    }
    // Bytes (5.4): the account's entries in its order, then new friends in local order.
    let mut entries: Vec<String> = Vec::new();
    let mut written: Vec<String> = Vec::new();
    for e in &acc.entries {
        match e {
            Entry::Skipped(raw) => entries.push(raw.clone()),
            Entry::Friend(a) if counting.contains(&a.key) || blocked(&a.key) => {
                let marked = stamp_of(l, &format!("friend-card:{}", a.key)).is_some();
                let f = list
                    .iter()
                    .find(|f| section::canonical_key(&f.key).as_deref() == Some(&a.key));
                let added = if blocked(&a.key) && !counting.contains(&a.key) {
                    a.added
                } else {
                    t_of(&a.key).added
                };
                entries.push(entry_bytes(Some(a), f.filter(|_| marked), added));
                written.push(a.key.clone());
            }
            Entry::Friend(_) => {}
        }
    }
    for f in &list {
        if let Some(k) = section::canonical_key(&f.key)
            && counting.contains(&k)
            && !written.contains(&k)
        {
            entries.push(entry_bytes(None, Some(f), t_of(&k).added));
        }
    }
    let removed: Vec<String> = removed_out
        .iter()
        .map(|(k, t)| format!("{}:{t}", relaxed(k)))
        .collect();
    out.writes.push((
        "friends",
        format!(
            "{{\"Friends\":[{}],\"Removed\":{{{}}}}}",
            entries.join(","),
            removed.join(",")
        ),
    ));
}

/// One written entry (5.4 *Bytes*): `card` is this computer's friend when its values go in.
fn entry_bytes(acc: Option<&FriendEntry>, card: Option<&LocalFriend>, added: i64) -> String {
    if let (Some(a), None) = (acc, card)
        && a.added == added
        && !a.raw.is_empty()
    {
        return a.raw.clone();
    }
    let keep = |name: &str, default: &str| -> String {
        acc.and_then(|a| a.raw_of(name))
            .unwrap_or(default)
            .to_owned()
    };
    let (name, topic, key, server, picture, status, color) = match card {
        Some(f) => (
            relaxed(&f.name),
            acc.map_or(relaxed(&f.topic), |_| keep("Topic", "\"\"")),
            acc.map_or(relaxed(&f.key), |_| keep("Key", "\"\"")),
            relaxed_opt(f.server.as_deref()),
            relaxed_opt(f.picture.as_deref()),
            relaxed_opt(f.status.as_deref()),
            relaxed_opt(f.color.as_deref()),
        ),
        None => (
            keep("Name", "\"\""),
            keep("Topic", "\"\""),
            keep("Key", "\"\""),
            keep("Server", "null"),
            keep("Picture", "null"),
            keep("Status", "null"),
            keep("Color", "null"),
        ),
    };
    format!(
        "{{\"Name\":{name},\"Topic\":{topic},\"Key\":{key},\"Server\":{server},\"Picture\":{picture},\"Status\":{status},\"Color\":{color},\"Added\":{added}}}"
    )
}

// ---------------------------------------------------------------- I2

/// The identity here (`Friends::IdentityState`, reduced to what I2 reads).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LocalIdentity {
    None,
    Waiting,
    Loaded {
        fingerprint: String,
        server_refused: bool,
    },
    /// `inbox` when known; `blocks` for `KeyFileRefused` and `SettingsUnreadable`.
    Unopenable {
        inbox: Option<String>,
        blocks: bool,
    },
}

/// The account's identity section as read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RemoteIdentity {
    Missing,
    /// Unreadable, or refused by `crypto.md` A.6.
    Unreadable,
    Opened {
        fingerprint: String,
        inbox: String,
        server_refused: bool,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CodeAnswer {
    Keep,
    Account,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Question {
    None,
    Open,
    Answered(CodeAnswer),
}

/// What I2 decides.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decision {
    /// Nothing taken or uploaded; friends merge (step 1 to 3).
    Nothing,
    Upload,
    Take,
    /// Nothing; the friends wait (Waiting, blocked, step 9).
    Wait,
    /// Step 10: ask; the friends wait.
    Ask,
}

impl Decision {
    /// M4.8: do the friends wait this round?
    pub fn friends_wait(self) -> bool {
        matches!(self, Decision::Wait | Decision::Ask | Decision::Take)
    }
}

/// I2 with the step that decided (0 for `Waiting`). Steps 2 to 7 and 9 make an open question moot.
pub fn decide(
    local: &LocalIdentity,
    remote: &RemoteIdentity,
    state_fingerprint: Option<&str>,
    has_friends: bool,
    question: Question,
) -> (Decision, u8) {
    use Decision::*;
    let blocked = matches!(local, LocalIdentity::Unopenable { blocks: true, .. });
    if *local == LocalIdentity::Waiting {
        return (Wait, 0);
    }
    let (rfp, rinbox, rrefused) = match remote {
        RemoteIdentity::Unreadable => return (Nothing, 1),
        RemoteIdentity::Missing => {
            return match local {
                _ if blocked => (Wait, 2),
                LocalIdentity::Loaded { .. } => (Upload, 2),
                _ => (Nothing, 2),
            };
        }
        RemoteIdentity::Opened {
            fingerprint,
            inbox,
            server_refused,
        } => (fingerprint, inbox, *server_refused),
    };
    if let LocalIdentity::Loaded {
        fingerprint,
        server_refused,
    } = local
        && fingerprint == rfp
    {
        return (
            if rrefused && !server_refused {
                Upload
            } else {
                Nothing
            },
            3,
        );
    }
    if blocked {
        return (Wait, 3);
    }
    if matches!(local, LocalIdentity::Unopenable { inbox: Some(i), .. } if i == rinbox) {
        return (Take, 4);
    }
    if *local == LocalIdentity::None {
        return (Take, 5);
    }
    if let LocalIdentity::Loaded { fingerprint, .. } = local
        && state_fingerprint == Some(fingerprint.as_str())
    {
        return (Take, 6);
    }
    if !has_friends {
        return (Take, 7);
    }
    match (question, local) {
        (Question::Answered(CodeAnswer::Account), _) => return (Take, 8),
        (Question::Answered(CodeAnswer::Keep), LocalIdentity::Loaded { .. }) => return (Upload, 8),
        _ => {}
    }
    if matches!(local, LocalIdentity::Unopenable { .. }) {
        return (Wait, 9);
    }
    (Ask, 10)
}

/// I2: does the decision clear an open question?
pub fn clears_question(step: u8) -> bool {
    matches!(step, 2..=7 | 9)
}

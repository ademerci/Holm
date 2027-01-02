//! Pure parts of `hub.md` H32, H33, H38 and S8.6.

use super::*;

const DAY: i64 = 86_400_000;

fn at(day: i64, hour: i64) -> Use {
    Use::at(day * DAY + hour * 3_600_000, 0)
}

#[test]
fn table_has_22_with_unique_ids() {
    let mut ids: Vec<_> = TABLE.iter().map(|d| d.id).collect();
    ids.sort();
    ids.dedup();
    assert_eq!(ids.len(), 22);
}

/// H32: streak 6 with yesterday, today gives `streak-7`; night owl at 02:30, not at 04:00; a missed day restarts.
#[test]
fn h32_streak_and_night() {
    let today = 20_000;
    let mut t = Trophies {
        counters: vec![("streak".into(), 6)],
        unlocked: vec![],
        streak_day: Some(day_text(today - 1)),
    };
    assert!(t.used(at(today, 12)));
    assert_eq!(t.unlock(1), vec!["streak-7"]);
    assert!(!t.used(at(today, 13)), "same day counts once");
    assert!(!t.used(at(today, 4)));
    assert_eq!(t.counter("night"), 0);
    t.used(at(today, 2));
    assert_eq!(t.counter("night"), 1);
    assert_eq!(t.unlock(2), vec!["night-owl"]);
    t.used(at(today + 2, 12));
    assert_eq!(t.counter("streak"), 1, "missed day");
    // A clock set back: StreakDay later than today starts at 1.
    t.used(at(today, 12));
    assert_eq!(t.counter("streak"), 1);
    // An unreadable day (2.10.1's other calendar) is a broken streak, nothing else.
    let mut u = Trophies {
        streak_day: Some("2569-12-21".into()),
        ..Default::default()
    };
    u.used(at(today, 12));
    assert_eq!(u.counter("streak"), 1);
}

/// H32: 5 friends, one removed: `friends-5` stays; one jump unlocks several.
#[test]
fn h32_unlock_stays_and_jumps() {
    let mut t = Trophies::default();
    t.apply(&Fact::FriendsCount { n: 5, quiet: false });
    assert_eq!(t.unlock(7), vec!["friend-1", "friends-5"]);
    t.apply(&Fact::FriendsCount { n: 4, quiet: false });
    assert!(t.unlock(8).is_empty());
    assert_eq!(t.unlocked_at("friends-5"), Some(7));
    assert_eq!(t.count(), 2);
}

#[test]
fn counting_rules() {
    let mut t = Trophies::default();
    t.apply(&Fact::Counted("notes".into(), 3));
    t.apply(&Fact::Counted("notes".into(), 1));
    assert_eq!(t.counter("notes"), 1, "notes: set 1");
    t.apply(&Fact::Counted("verity".into(), 1));
    t.apply(&Fact::Counted("verity".into(), 1));
    assert_eq!(t.counter("verity"), 1, "verity at most 1");
    t.apply(&Fact::Sent { files: 2, mib: 0 });
    t.apply(&Fact::Sent { files: 1, mib: 700 });
    assert_eq!((t.counter("files-sent"), t.counter("mb-sent")), (3, 700));
    assert!(!t.apply(&Fact::Counted("unknown".into(), 1)));
}

/// H33: facts before `Loaded` are counted after it; a quiet value first, then the loud one.
#[test]
fn h33_waiting() {
    let mut w = Waiting::default();
    w.fact(&Fact::MessageCounted);
    w.fact(&Fact::FriendsCount { n: 1, quiet: true });
    w.fact(&Fact::FriendsCount { n: 5, quiet: false });
    let mut t = Trophies::default();
    let mut got = Vec::new();
    w.replay(&mut t, 9, false, |id, loud| got.push((id, loud)));
    assert_eq!(
        got,
        vec![("chat-1", true), ("friend-1", false), ("friends-5", true)]
    );
}

/// H38: a merged value never lowers a count not yet saved; earlier unlock and later day win.
#[test]
fn h38_merge() {
    let mut t = Trophies {
        counters: vec![("messages".into(), 50)],
        unlocked: vec![("chat-1".into(), 100)],
        streak_day: Some("2026-12-27".into()),
    };
    t.merge(&Trophies {
        counters: vec![("messages".into(), 20), ("songs".into(), 3)],
        unlocked: vec![("chat-1".into(), 50)],
        streak_day: Some("2026-12-28".into()),
    });
    assert_eq!(t.counter("messages"), 50);
    assert_eq!(t.counter("songs"), 3);
    assert_eq!(t.unlocked_at("chat-1"), Some(50));
    assert_eq!(t.streak_day.as_deref(), Some("2026-12-28"));
}

/// S8.6: unlocked newest first, then by value / goal, ties in table order; unknown ids kept but not counted.
#[test]
fn page_order() {
    let t = Trophies {
        counters: vec![
            ("songs".into(), 50),
            ("files-sent".into(), 20),
            ("friends".into(), 1),
        ],
        unlocked: vec![
            ("friend-1".into(), 5),
            ("old-one".into(), 9),
            ("beam-1".into(), 7),
        ],
        streak_day: None,
    };
    let order: Vec<_> = tiles(&t).iter().map(|x| x.def.id).collect();
    assert_eq!(&order[..4], &["beam-1", "friend-1", "beam-25", "songs-100"]);
    assert_eq!(t.count(), 2);
}

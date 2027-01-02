//! `transfer.md` *Tests*: "Waiting send table: every cell, with a restart between steps" as event lists on fake time.

use holm_base::json::{Source, parse};
use holm_base::time::{Time, Zone};
use holm_social::beam::{Later, Out, Row, TryEnd, answer_here};
use holm_wire::transfer::{WaitingSend, read_queue, write_queue};
use std::collections::HashSet;

const S: i64 = 10_000_000;
const MIN: i64 = 60 * S;
const HOUR: i64 = 60 * MIN;
const T0: i64 = 638_000_000_000_000_000;
const A: &str = "0123456789abcdef0123456789abcdef";
const B: &str = "fedcba9876543210fedcba9876543210";

fn entry(id: &str, key: &str, at: i64) -> WaitingSend {
    WaitingSend {
        id: id.into(),
        friend_key: key.into(),
        friend_name: "Lena".into(),
        paths: vec!["C:/x/photo.jpg".into()],
        text: false,
        queued: Time {
            ticks: at,
            zone: Zone::Utc,
        },
        asked: Some(Time {
            ticks: at,
            zone: Zone::Utc,
        }),
        noted: None,
    }
}

/// A fresh Desk with one waiting entry, start clean-up done.
fn desk(on: bool) -> Later {
    let mut l = Later::new(vec![entry(A, "k1", T0)], HashSet::new(), on);
    l.tidy_done(&[]);
    l
}

/// Restart: the queue goes through `settings.json`, `Declined` through `holm3.json`; memory state is lost.
fn restart(l: &Later) -> Later {
    let json = write_queue(&l.queue);
    let n = parse(json.as_bytes(), Source::File).unwrap();
    let (q, changed) = read_queue(&n, &|_| 0, &mut || unreachable!()).unwrap();
    assert!(!changed);
    assert_eq!(q, l.queue, "the queue survives a restart unchanged");
    let mut r = Later::new(q, l.declined.clone(), l.on);
    r.tidy_done(&[]);
    r
}

fn due(l: &mut Later) {
    l.friend_heard("k1");
    assert_eq!(l.row(A), Some(Row::Due));
}

fn running(l: &mut Later) {
    due(l);
    assert!(l.tick(T0 + 10 * S, true).contains(&Out::Start(A.into())));
    assert_eq!(l.row(A), Some(Row::Running));
}

fn declined(l: &mut Later) {
    running(l);
    assert!(
        l.try_ended(TryEnd::No)
            .contains(&Out::MarkDeclined(A.into(), true))
    );
    assert_eq!(l.row(A), Some(Row::Declined));
}

fn gone(out: &[Out]) -> bool {
    out.contains(&Out::DropLater(A.into())) && out.contains(&Out::Save)
}

#[test]
fn waiting_row() {
    let l = desk(true);
    assert_eq!(l.row(A), Some(Row::Waiting));
    assert_eq!(
        l.lines(A).unwrap(),
        (
            "For Lena: photo.jpg".into(),
            "Goes when their Holm is back".into()
        )
    );
    // Restart: Waiting.
    let mut l = restart(&l);
    assert_eq!(l.row(A), Some(Row::Waiting));
    // FriendHeard: Due.
    due(&mut l);
    // Don't send: removed.
    let mut l = desk(true);
    assert!(gone(&l.dont_send(A)));
    assert_eq!(l.row(A), None);
    // Friend removed.
    let mut l = desk(true);
    let out = l.friend_removed("k1");
    assert!(gone(&out) && out.contains(&Out::Say("Not sent: Lena is no longer a friend".into())));
    // 7 days.
    let mut l = desk(true);
    assert!(l.expire(T0 + 7 * 24 * HOUR - S).is_empty());
    let out = l.expire(T0 + 7 * 24 * HOUR);
    assert!(gone(&out) && out.contains(&Out::Say("Couldn't reach Lena within a week".into())));
    // Off: Paused; on: Waiting again.
    let mut l = desk(true);
    l.set_on(false);
    assert_eq!(l.row(A), Some(Row::Paused));
    l.set_on(true);
    assert_eq!(l.row(A), Some(Row::Waiting));
}

#[test]
fn asking_and_notes() {
    let mut l = desk(true);
    // Note about 5 s after queueing, then every 6 hours.
    assert!(l.tick(T0 + 4 * S, true).is_empty());
    let out = l.tick(T0 + 5 * S, true);
    assert!(out.contains(&Out::TellWaiting("k1".into())));
    assert!(!out.iter().any(|o| matches!(o, Out::AskFriend(_))));
    // Ping 15 minutes after AskedUtc in the first 2 hours.
    assert!(l.tick(T0 + 15 * MIN - S, true).is_empty());
    assert_eq!(
        l.tick(T0 + 15 * MIN, true),
        vec![Out::AskFriend("k1".into()), Out::Save]
    );
    // After a restart the stamps hold.
    let mut l = restart(&l);
    assert!(l.tick(T0 + 30 * MIN - S, true).is_empty());
    assert!(
        l.tick(T0 + 30 * MIN, true)
            .contains(&Out::AskFriend("k1".into()))
    );
    // After 2 hours: hourly.
    let mut l = desk(true);
    l.tick(T0 + 5 * S, true);
    l.tick(T0 + 2 * HOUR, true);
    assert!(
        !l.tick(T0 + 2 * HOUR + 15 * MIN, true)
            .contains(&Out::AskFriend("k1".into()))
    );
    assert!(
        l.tick(T0 + 3 * HOUR, true)
            .contains(&Out::AskFriend("k1".into()))
    );
    // After a restart an overdue ping goes at once.
    let mut l = restart(&l);
    assert!(
        l.tick(T0 + 9 * HOUR, true)
            .contains(&Out::AskFriend("k1".into()))
    );
    // Declined and paused entries ask and note nothing.
    let mut l = desk(true);
    declined(&mut l);
    assert!(l.tick(T0 + 5 * HOUR, true).is_empty());
    let mut l = desk(false);
    assert!(l.tick(T0 + 5 * HOUR, true).is_empty());
}

#[test]
fn due_row() {
    // FriendHeard: stays.
    let mut l = desk(true);
    due(&mut l);
    l.friend_heard("k1");
    assert_eq!(l.row(A), Some(Row::Due));
    // No start before TidyDone.
    let mut l = Later::new(vec![entry(A, "k1", T0)], HashSet::new(), true);
    l.friend_heard("k1");
    assert!(!l.tick(T0 + MIN, true).contains(&Out::Start(A.into())));
    l.tidy_done(&[("C:/x/photo.jpg".into(), "D:/y/photo.jpg".into())]);
    assert_eq!(l.queue[0].paths, vec!["D:/y/photo.jpg".to_string()]);
    assert!(l.tick(T0 + MIN, true).contains(&Out::Start(A.into())));
    // Slot taken: again 30 s later.
    let mut l = desk(true);
    due(&mut l);
    assert!(!l.tick(T0 + 10 * S, false).contains(&Out::Start(A.into())));
    assert!(!l.tick(T0 + 39 * S, true).contains(&Out::Start(A.into())));
    assert!(l.tick(T0 + 40 * S, true).contains(&Out::Start(A.into())));
    // Don't send, friend removed, 7 days: removed.
    let mut l = desk(true);
    due(&mut l);
    assert!(gone(&l.dont_send(A)));
    let mut l = desk(true);
    due(&mut l);
    assert!(gone(&l.friend_removed("k1")));
    let mut l = desk(true);
    due(&mut l);
    assert!(gone(&l.expire(T0 + 8 * 24 * HOUR)));
    // Off: Paused, not started.
    let mut l = desk(true);
    due(&mut l);
    l.set_on(false);
    assert_eq!(l.row(A), Some(Row::Paused));
    assert!(l.tick(T0 + MIN, true).is_empty());
    l.set_on(true);
    assert_eq!(l.row(A), Some(Row::Waiting));
    // Restart: Waiting.
    let mut l = desk(true);
    due(&mut l);
    assert_eq!(restart(&l).row(A), Some(Row::Waiting));
}

#[test]
fn running_row() {
    // Sent: removed.
    let mut l = desk(true);
    running(&mut l);
    assert!(gone(&l.try_ended(TryEnd::Sent)));
    // No: Declined, saved, survives a restart, never tried by itself again.
    let mut l = desk(true);
    declined(&mut l);
    let mut l = restart(&l);
    assert_eq!(l.row(A), Some(Row::Declined));
    assert_eq!(l.lines(A).unwrap().1, "Lena declined");
    l.friend_heard("k1");
    assert!(!l.tick(T0 + HOUR, true).contains(&Out::Start(A.into())));
    // Failed or cancelled: Waiting; the next try waits for the next FriendHeard.
    let mut l = desk(true);
    running(&mut l);
    assert!(l.try_ended(TryEnd::Failed).is_empty());
    assert_eq!(l.row(A), Some(Row::Waiting));
    assert!(!l.tick(T0 + HOUR, true).contains(&Out::Start(A.into())));
    // All files gone.
    let mut l = desk(true);
    running(&mut l);
    let out = l.try_ended(TryEnd::AllGone);
    assert!(gone(&out) && out.contains(&Out::Say("Not sent to Lena: the files are gone".into())));
    // Don't send and friend removed cancel the try.
    let mut l = desk(true);
    running(&mut l);
    let out = l.dont_send(A);
    assert!(out.contains(&Out::CancelTry(A.into())) && gone(&out));
    let mut l = desk(true);
    running(&mut l);
    let out = l.friend_removed("k1");
    assert!(out.contains(&Out::CancelTry(A.into())) && gone(&out));
    // 7 days: runs to its end, then removed.
    let mut l = desk(true);
    running(&mut l);
    assert!(l.expire(T0 + 8 * 24 * HOUR).is_empty());
    assert_eq!(l.row(A), Some(Row::Running));
    assert!(gone(&l.try_ended(TryEnd::Failed)));
    // Off: runs to its end, then Paused.
    let mut l = desk(true);
    running(&mut l);
    l.set_on(false);
    assert_eq!(l.row(A), Some(Row::Running));
    l.try_ended(TryEnd::Failed);
    assert_eq!(l.row(A), Some(Row::Paused));
    // Restart: Waiting (the try did not finish).
    let mut l = desk(true);
    running(&mut l);
    assert_eq!(restart(&l).row(A), Some(Row::Waiting));
}

#[test]
fn declined_row() {
    // FriendHeard: nothing.
    let mut l = desk(true);
    declined(&mut l);
    l.friend_heard("k1");
    assert_eq!(l.row(A), Some(Row::Declined));
    // Try again: Due, mark cleared, starts at once.
    assert_eq!(l.try_again(A), vec![Out::MarkDeclined(A.into(), false)]);
    assert_eq!(l.row(A), Some(Row::Due));
    assert!(l.tick(T0 + 11 * S, true).contains(&Out::Start(A.into())));
    // Don't send, friend removed, 7 days.
    for f in [
        |l: &mut Later| l.dont_send(A),
        |l: &mut Later| l.friend_removed("k1"),
        |l: &mut Later| l.expire(T0 + 8 * 24 * HOUR),
    ] {
        let mut l = desk(true);
        declined(&mut l);
        assert!(gone(&f(&mut l)));
        assert!(!l.declined.contains(A), "the mark goes with the entry");
    }
    // Off: Paused, mark kept; on: Declined again.
    let mut l = desk(true);
    declined(&mut l);
    l.set_on(false);
    assert_eq!(l.row(A), Some(Row::Paused));
    assert_eq!(l.lines(A).unwrap().1, "Paused (Send later is off)");
    l.set_on(true);
    assert_eq!(l.row(A), Some(Row::Declined));
}

#[test]
fn paused_row() {
    let mut l = desk(false);
    l.friend_heard("k1");
    assert_eq!(l.row(A), Some(Row::Paused));
    assert!(l.tick(T0 + HOUR, true).is_empty());
    let mut l = restart(&l);
    assert_eq!(l.row(A), Some(Row::Paused));
    assert!(gone(&l.dont_send(A)));
    let mut l = desk(false);
    assert!(gone(&l.friend_removed("k1")));
    let mut l = desk(false);
    assert!(gone(&l.expire(T0 + 8 * 24 * HOUR)));
}

#[test]
fn one_at_a_time_30_s_apart_across_friends() {
    let mut l = Later::new(
        vec![entry(A, "k1", T0), entry(B, "k2", T0)],
        HashSet::new(),
        true,
    );
    l.tidy_done(&[]);
    l.friend_heard("k1");
    l.friend_heard("k2");
    assert!(l.tick(T0 + 10 * S, true).contains(&Out::Start(A.into())));
    assert!(
        !l.tick(T0 + 20 * S, true).contains(&Out::Start(B.into())),
        "one at a time"
    );
    l.try_ended(TryEnd::Sent);
    assert!(
        !l.tick(T0 + 39 * S, true).contains(&Out::Start(B.into())),
        "30 s apart"
    );
    assert!(l.tick(T0 + 40 * S, true).contains(&Out::Start(B.into())));
}

#[test]
fn row_names() {
    let mut e = entry(A, "k1", T0);
    e.paths = vec!["a".into(), "b".into()];
    let mut t = entry(B, "k1", T0);
    t.text = true;
    let l = Later::new(vec![e, t], HashSet::new(), true);
    assert_eq!(l.lines(A).unwrap().0, "For Lena: 2 files");
    assert_eq!(l.lines(B).unwrap().0, "For Lena: a text");
}

#[test]
fn here_answers() {
    assert!(answer_here(true, true, true, 29, T0, None));
    assert!(!answer_here(true, true, true, 30, T0, None));
    assert!(answer_here(true, true, false, 24 * 3600 - 1, T0, None));
    assert!(!answer_here(true, true, false, 25 * 3600, T0, None));
    assert!(
        !answer_here(true, false, true, 1, T0, None),
        "strangers get nothing"
    );
    assert!(
        !answer_here(false, true, true, 1, T0, None),
        "Beam off gets nothing"
    );
    assert!(!answer_here(true, true, true, 1, T0, Some(T0 - 9 * S)));
    assert!(answer_here(true, true, true, 1, T0, Some(T0 - 10 * S)));
}

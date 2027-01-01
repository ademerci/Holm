//! Tests of `tools.md` *Tests*, rows TLA-024 to TLA-027 and TLA-032 (the reminder part).

use super::*;
use crate::common::{DAY, days_from_civil};

/// Tuesday 27 October 2026, 13:05 UTC.
fn now() -> i64 {
    days_from_civil(2026, 10, 27) * DAY + 13 * HOUR + 5 * MINUTE
}

fn utc(_: i64) -> i32 {
    0
}

/// Europe/Zurich: summer time from the last Sunday of March to the last Sunday of October, 01:00 UTC.
fn zurich(wall: i64) -> i32 {
    let year = crate::common::civil_from_days(wall.div_euclid(DAY)).0;
    let sunday = |m: i64| {
        let end = days_from_civil(year, m, 31);
        let wd = (end + 3).rem_euclid(7); // 0 Monday
        end - (wd + 1) % 7
    };
    let start = sunday(3) * DAY + HOUR;
    let end = sunday(10) * DAY + HOUR;
    if (start..end).contains(&wall) {
        120
    } else {
        60
    }
}

fn ok(input: &str) -> (i64, String) {
    match parse(input, now(), &utc) {
        Parsed::Ok { due, text } => (due, text.unwrap_or_else(|| "Reminder".into())),
        p => panic!("{input:?}: {p:?}"),
    }
}

fn at(day: i64, h: i64, m: i64) -> i64 {
    days_from_civil(2026, 10, day) * DAY + h * HOUR + m * MINUTE
}

#[test]
fn relative_times() {
    for (i, min, text) in [
        ("20 min Wäsche", 20, "Wäsche"),
        ("in 20 min laundry", 20, "Laundry"),
        ("20m tea", 20, "Tea"),
        ("1 h 30 min call Lena", 90, "Call Lena"),
        ("1h30m stretch", 90, "Stretch"),
        ("2 Stunden Parkuhr", 120, "Parkuhr"),
        ("1,5 Stunden lernen", 90, "Lernen"),
        ("Pizza in 12 Minuten", 12, "Pizza"),
        ("45 minutes", 45, "Reminder"),
        (
            "in 20 min call tomorrow's guests",
            20,
            "Call tomorrow's guests",
        ),
    ] {
        assert_eq!(ok(i), (now() + min * MINUTE, text.to_owned()), "{i}");
    }
}

#[test]
fn clock_times() {
    for (i, due, text) in [
        ("14:30 Zahnarzt", at(27, 14, 30), "Zahnarzt"),
        ("dentist at 14.30", at(27, 14, 30), "Dentist"),
        ("um 17 Uhr Sport", at(27, 17, 0), "Sport"),
        ("9 Uhr Arzt", at(28, 9, 0), "Arzt"),
        (
            "2:30pm pick up the kids",
            at(27, 14, 30),
            "Pick up the kids",
        ),
        ("9am standup", at(28, 9, 0), "Standup"),
        ("12am backup", at(28, 0, 0), "Backup"),
        ("tomorrow 8:15 train", at(28, 8, 15), "Train"),
        ("morgen 7 Uhr Joggen", at(28, 7, 0), "Joggen"),
        ("übermorgen 10:00 Termin", at(29, 10, 0), "Termin"),
        ("tomorrow 08:15 walk 20 min", at(28, 8, 15), "Walk 20 min"),
        (
            "14:30 tomorrow's guests",
            at(27, 14, 30),
            "Tomorrow's guests",
        ),
        ("13:04 just passed", at(28, 13, 4), "Just passed"),
        ("13:05 exactly now", at(28, 13, 5), "Exactly now"),
        ("milk 2.50", at(28, 2, 50), "Milk"),
        ("tomorrow dentist 14:30", at(27, 14, 30), "Tomorrow dentist"),
        ("12pm lunch", at(28, 12, 0), "Lunch"),
        ("TODAY 14:30 call", at(27, 14, 30), "Call"),
    ] {
        assert_eq!(ok(i), (due, text.to_owned()), "{i}");
    }
}

#[test]
fn refusals_with_their_reason() {
    for (i, why) in [
        ("", Parsed::Empty),
        ("   ", Parsed::Empty),
        ("laundry", Parsed::NoTime),
        ("buy 3 apples", Parsed::NoTime),
        ("25:00 nope", Parsed::NoSuchTime),
        ("today 09:00 dentist", Parsed::Passed),
        ("13pm nope", Parsed::NoSuchTime),
        ("0 min nothing", Parsed::NoSuchTime),
        ("30 days holiday", Parsed::NoTime),
        ("200 h too far", Parsed::TooFar),
        ("99999999999999999 hours laundry", Parsed::TooFar),
        ("100 h 100 h too far in total", Parsed::TooFar),
        ("١٤:٣٠ dentist", Parsed::NoSuchTime),
        ("milk 2.99", Parsed::NoSuchTime),
        ("14:30, dentist", Parsed::NoTime),
    ] {
        assert_eq!(parse(i, now(), &utc), why, "{i:?}");
    }
    assert_eq!(
        parse(&format!("20 min {}", "a".repeat(200)), now(), &utc),
        Parsed::NoTime
    );
}

#[test]
fn zurich_clock_changes() {
    for start in [
        days_from_civil(2026, 3, 29) * DAY + 45 * MINUTE,
        days_from_civil(2026, 10, 24) * DAY + 23 * HOUR + 45 * MINUTE,
    ] {
        assert_eq!(
            parse("2 h laundry", start, &zurich),
            Parsed::Ok {
                due: start + 2 * HOUR,
                text: Some("Laundry".into())
            }
        );
    }
    // 29 March 2026, 00:30 UTC is 01:30 in Zurich; 02:30 local is skipped.
    let before = days_from_civil(2026, 3, 29) * DAY + 30 * MINUTE;
    assert_eq!(parse("02:30 x", before, &zurich), Parsed::Skipped);
    // 25 October 2026 02:30 local comes twice: the first one still ahead (00:30 UTC).
    let night = days_from_civil(2026, 10, 24) * DAY + 23 * HOUR;
    let d = days_from_civil(2026, 10, 25) * DAY;
    assert_eq!(
        parse("02:30 x", night, &zurich),
        Parsed::Ok {
            due: d + 30 * MINUTE,
            text: Some("X".into())
        }
    );
    assert_eq!(
        parse("02:30 x", d + 45 * MINUTE, &zurich),
        Parsed::Ok {
            due: d + HOUR + 30 * MINUTE,
            text: Some("X".into())
        }
    );
}

#[test]
fn when_table() {
    let got: Vec<When> = [20, 59, 85, 1200, 4320]
        .iter()
        .map(|m| when(now() + m * MINUTE, now(), &utc))
        .collect();
    assert_eq!(
        got,
        [
            When::InMinutes(20),
            When::InMinutes(59),
            When::Today(14, 30),
            When::Tomorrow(9, 5),
            When::Weekday(4, 13, 5)
        ]
    );
    assert_eq!(
        when(now() + 59 * MINUTE + 30_000, now(), &utc),
        When::InMinutes(60)
    );
    assert_eq!(when(now() + 60 * MINUTE, now(), &utc), When::Today(14, 5));
    assert_eq!(when(now() + 7 * DAY, now(), &utc), When::Weekday(1, 13, 5));
    assert_eq!(when(at(27, 9, 0), now(), &utc), When::Today(9, 0));
    assert_eq!(when(at(26, 9, 0), now(), &utc), When::Weekday(0, 9, 0));
    assert_eq!(when(now() + 1, now(), &utc), When::InMinutes(1));
}

fn r(n: u8, due: i64) -> Reminder {
    Reminder {
        id: [n; 16],
        text: format!("r{n}"),
        due,
    }
}

#[test]
fn sort_ring_and_answer() {
    let mut list = vec![r(3, 50), r(2, 10), r(1, 50)];
    sort(&mut list);
    assert_eq!(list.iter().map(|x| x.id[0]).collect::<Vec<_>>(), [2, 1, 3]);
    // Three due while off ring together, earliest first; rung ones do not ring again.
    let mut rung = HashSet::new();
    let due: Vec<u8> = due_now(&list, &rung, 60).iter().map(|x| x.id[0]).collect();
    assert_eq!(due, [2, 1, 3]);
    rung.extend(list.iter().map(|x| x.id));
    assert!(due_now(&list, &rung, 60).is_empty());
    assert_eq!(next_due(&list, &rung), None);
    // "+10 min" on the second repeats the second.
    assert!(snooze(&mut list, &[1; 16], [9; 16], 100));
    assert_eq!(
        list.last().map(|x| (x.text.as_str(), x.due)),
        Some(("r1", 100 + SNOOZE))
    );
    assert_eq!(list.len(), 3);
    assert_eq!(id_text(&[0xab; 16]), "ab".repeat(16));
}

#[test]
fn idle_item() {
    let n = now();
    assert_eq!(idle(true, &[r(1, n + 13 * HOUR)], 3, n), Idle::Shelf(3));
    assert_eq!(
        idle(true, &[r(1, n + 5 * HOUR)], 3, n),
        Idle::Bell(n + 5 * HOUR)
    );
    assert_eq!(
        idle(true, &[r(1, n + 12 * HOUR)], 0, n),
        Idle::Bell(n + 12 * HOUR)
    );
    assert_eq!(idle(true, &[r(1, n - HOUR)], 0, n), Idle::Bell(n - HOUR));
    assert_eq!(idle(false, &[r(1, n - HOUR)], 0, n), Idle::Nothing);
    assert_eq!(idle(true, &[], 0, n), Idle::Nothing);
    // The today card: the overdue one first.
    let list = [r(1, n + DAY), r(2, n - HOUR)];
    assert_eq!(next(&list).map(|x| x.id[0]), Some(2));
}

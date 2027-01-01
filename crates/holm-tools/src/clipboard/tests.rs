//! Tests of `tools.md` *Tests*, rows TLA-016 to TLA-020 and TLA-035 (the pure parts).

use super::*;

fn texts(h: &History) -> Vec<&str> {
    h.entries
        .iter()
        .map(|e| match &e.content {
            Content::Text(t) => t.as_str(),
            Content::Picture(p) => p.file.as_str(),
        })
        .collect()
}

fn pic(file: &str, d: u8) -> Picture {
    Picture {
        file: file.into(),
        width: 800,
        height: 600,
        digest: [d; 32],
    }
}

#[test]
fn twenty_one_copies_and_one_two_one() {
    let mut h = History::default();
    for i in 0..21 {
        h.record_text(i, &format!("t{i}"), 0, None);
    }
    assert_eq!(h.entries.len(), 20);
    assert_eq!(texts(&h)[0], "t20");
    assert_eq!(texts(&h)[19], "t1");

    let mut h = History::default();
    for (seq, t) in [(1, "one"), (2, "two"), (3, "one")] {
        h.record_text(seq, t, seq as i64, None);
    }
    assert_eq!(texts(&h), ["one", "two"]);
    assert_eq!(
        (h.entries[0].seq, h.entries[0].earlier.clone()),
        (3, vec![1])
    );
    // Blank and too long are left out.
    h.record_text(4, " \n\t", 0, None);
    h.record_text(5, &"x".repeat(MAX_TEXT + 1), 0, None);
    assert_eq!(h.entries.len(), 2);
}

#[test]
fn pictures_once_and_the_oldest_file_goes() {
    let mut h = History::default();
    assert!(h.record_picture(1, pic("a.png", 1), 0).is_empty());
    assert_eq!(h.record_picture(2, pic("b.png", 1), 0), ["a.png"]);
    assert_eq!(texts(&h), ["b.png"]);
    // A late picture lands at the place its number gives.
    h.record_text(5, "later", 0, None);
    h.record_picture(3, pic("c.png", 2), 0);
    assert_eq!(texts(&h), ["later", "c.png", "b.png"]);
    for i in 10..27 {
        h.record_text(i, &format!("t{i}"), 0, None);
    }
    assert_eq!(h.record_text(30, "x", 0, None), ["b.png"]);
    assert!(!picture_fits(8000, 5001) && picture_fits(8000, 5000));
}

#[test]
fn marks() {
    assert_eq!(
        classify(&["x-kde-passwordManagerHint", "text/plain"], None),
        Mark::Private
    );
    assert_eq!(
        classify(
            &[
                "ExcludeClipboardContentFromMonitorProcessing",
                "Clipboard Viewer Ignore"
            ],
            None
        ),
        Mark::Private
    );
    assert_eq!(classify(&["Clipboard Viewer Ignore"], None), Mark::Skip);
    let c = ["CanIncludeInClipboardHistory"];
    assert_eq!(classify(&c, Some(&[0, 0, 0, 0])), Mark::Skip);
    assert_eq!(classify(&c, Some(&[1, 0, 0, 0])), Mark::Ordinary);
    assert_eq!(classify(&c, Some(&[0, 0, 0, 0, 7])), Mark::Skip);
    assert_eq!(classify(&c, Some(&[1])), Mark::Skip);
    assert_eq!(classify(&c, None), Mark::Skip);
    assert_eq!(classify(&["Text"], None), Mark::Ordinary);
    // Exact names, letter case included.
    assert_eq!(
        classify(&["x-kde-passwordmanagerhint"], None),
        Mark::Ordinary
    );
}

#[test]
fn wipe_table() {
    use WipeEvent as E;
    let (w, d) = Wipe::Idle.on(E::Check(1, Mark::Private));
    assert_eq!((w, d), (Wipe::Waiting(1), WipeDo::Arm));
    // A second password at 20 s restarts the wait.
    assert_eq!(
        w.on(E::Check(2, Mark::Private)),
        (Wipe::Waiting(2), WipeDo::Arm)
    );
    // Another copy at 10 s cancels.
    assert_eq!(
        w.on(E::Check(2, Mark::Ordinary)),
        (Wipe::Idle, WipeDo::Disarm)
    );
    assert_eq!(w.on(E::Check(2, Mark::Skip)), (Wipe::Idle, WipeDo::Disarm));
    let (c, d) = w.on(E::Fired);
    assert_eq!((c, d), (Wipe::Clearing(1), WipeDo::Clear(1)));
    assert_eq!(c.on(E::Cleared), (Wipe::Idle, WipeDo::Cleared));
    assert_eq!(c.on(E::Moved), (Wipe::Idle, WipeDo::Nothing));
    assert_eq!(c.on(E::Busy), (Wipe::Idle, WipeDo::Failed));
    // Our own clear's notice before `Cleared` leaves the answer to decide.
    assert_eq!(c.on(E::Check(2, Mark::Ordinary)), (c, WipeDo::Nothing));
    // Quit after 5 s clears.
    assert_eq!(w.on(E::Ending), (Wipe::Idle, WipeDo::Clear(1)));
    assert_eq!(w.on(E::SwitchOff), (Wipe::Idle, WipeDo::Disarm));
    assert_eq!(Wipe::Idle.on(E::Cleared), (Wipe::Idle, WipeDo::Nothing));
}

#[test]
fn copy_again_and_lost_own_notice() {
    let mut h = History::default();
    for (s, t) in [(1, "a"), (2, "b"), (3, "c")] {
        h.record_text(s, t, 0, None);
    }
    let last = h.entries[2].id;
    h.put_back(last, 4, 9);
    assert_eq!(texts(&h), ["a", "c", "b"]);
    // Our own notice with seq 4 is not recorded; a real copy with 5 is, even if 4 never came.
    assert!(h.record_text(4, "a", 0, Some(4)).is_empty());
    assert_eq!(texts(&h), ["a", "c", "b"]);
    h.record_text(5, "d", 0, Some(4));
    assert_eq!(texts(&h), ["d", "a", "c", "b"]);
}

#[test]
fn ages_and_previews() {
    let s = 1000;
    let got: Vec<Age> = [0, 59, 60, 3599, 3600, 90_000]
        .iter()
        .map(|x| age(x * s))
        .collect();
    assert_eq!(
        got,
        [
            Age::Now,
            Age::Now,
            Age::Minutes(1),
            Age::Minutes(59),
            Age::Hours(1),
            Age::Days(1)
        ]
    );
    assert_eq!(
        preview("  line one\n\n  line two\t\tend  ", PREVIEW),
        "line one line two end"
    );
    assert_eq!(preview("abcdefghij", 5), "abcde…");
    assert_eq!(preview("abcd efghij", 5), "abcd…");
    assert_eq!(preview("abc  defghij", 5), "abc d…");
    assert_eq!(preview("hello", 5), "hello");
    let t = format!("{}😀 more", "a".repeat(89));
    assert_eq!(preview(&t, PREVIEW), format!("{}…", "a".repeat(89)));
}

#[test]
fn lifetime_and_watch() {
    let mut h = History::default();
    h.record_text(1, "a", 0, None);
    h.record_picture(2, pic("p.png", 3), 0);
    assert_eq!(h.clear(), ["p.png"]);
    assert!(h.entries.is_empty());
    assert!(watched(false, false, true, false, false));
    assert!(!watched(false, false, false, false, false));
}

#[test]
fn setup_key_taken() {
    let mut h = History::default();
    h.record_text(7, "JBSWY3DPEHPK3PXP", 0, None);
    h.record_text(8, "other", 0, None);
    h.record_text(9, "JBSWY3DPEHPK3PXP", 0, None);
    let (clears, files) = h.key_taken(7);
    assert_eq!((clears, files), (vec![7, 9], vec![]));
    assert_eq!(texts(&h), ["other"]);
    assert_eq!(h.key_taken(42).0, [42]);
}

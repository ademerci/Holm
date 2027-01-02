//! `notch-cards.md` *Tests*: the `Pick` rows.

use crate::cards::*;

fn base() -> PickInput {
    PickInput::default()
}

/// OVL-007: every rank, each set alone over everything below it.
#[test]
fn table_over_all_fourteen_ranks() {
    type Set = fn(&mut PickInput);
    let rows: [(Set, State); 14] = [
        (|i| i.open = true, State::Expanded),
        (|i| i.sharing = true, State::Share),
        (|i| i.card = Some(false), State::Task),
        (|i| i.phone_view = true, State::Phone),
        (|i| i.volume_live = true, State::Volume),
        (|i| i.slot = SlotShows::Message, State::Message),
        (|i| i.dictation = true, State::Dictation),
        (|i| i.call = true, State::Call),
        (|i| i.download_started = Some(i.now), State::Download),
        (|i| i.media_playing = true, State::Media),
        (|i| i.timer = true, State::Timer),
        (|i| i.focumon_live = true, State::Focumon),
        (|i| i.unread = 1, State::Badge),
        (|_| {}, State::Idle),
    ];
    for k in 0..rows.len() {
        let mut i = base();
        i.now = 10_000;
        for (set, _) in &rows[k..] {
            set(&mut i);
        }
        assert_eq!(rank(&i), rows[k].1, "rank R{}", k + 1);
    }
    // R3: a card's line wins over the card; R6 a plain peek.
    let mut i = base();
    i.card = Some(false);
    i.slot = SlotShows::Peek { of_card: true };
    assert_eq!(rank(&i), State::Peek);
    i.slot = SlotShows::Peek { of_card: false };
    assert_eq!(rank(&i), State::Task);
    let mut i = base();
    i.slot = SlotShows::Peek { of_card: false };
    i.call = true;
    assert_eq!(rank(&i), State::Peek);
    let mut i = base();
    i.picking = true;
    assert_eq!(rank(&i), State::Share);
}

#[test]
fn timer_inside_media_and_call_over_music() {
    let mut i = base();
    i.media_playing = true;
    i.timer = true;
    assert_eq!(rank(&i), State::Media);
    i.call = true;
    assert_eq!(rank(&i), State::Call);
}

#[test]
fn download_over_media_only_four_seconds() {
    let mut i = base();
    i.media_playing = true;
    i.download_started = Some(1_000);
    i.now = 4_999;
    assert_eq!(rank(&i), State::Download);
    i.now = 5_000;
    assert_eq!(rank(&i), State::Media);
    i.media_playing = false;
    assert_eq!(rank(&i), State::Download);
}

#[test]
fn closed_notch_messages_off_keeps_update_badge() {
    let mut i = base();
    i.unread = 3;
    i.closed_notch_messages = false;
    assert_eq!(rank(&i), State::Idle);
    i.update_available = true;
    assert_eq!(rank(&i), State::Badge);
}

/// OVL-008: 170 x 30 with one unread; the size table.
#[test]
fn sizes() {
    let mut i = base();
    i.unread = 1;
    let p = pick(&i);
    assert_eq!(
        (p.size.w, p.size.h, p.size.r, p.size.ear),
        (170.0, 30.0, 15.0, 10.0)
    );
    i.instrument = true;
    assert_eq!(pick(&i).size.w, 110.0);
    let mut i = base();
    i.card = Some(true);
    assert_eq!((pick(&i).size.w, pick(&i).size.h), (490.0, 60.0));
    i.card = Some(false);
    assert_eq!(pick(&i).size.w, 420.0);
    let mut i = base();
    i.sharing = true;
    assert_eq!(pick(&i).size.h, 206.0);
    i.share_height = Some(120.2);
    let p = pick(&i);
    assert_eq!((p.size.w, p.size.h, p.size.r), (400.0, 127.0, 28.0));
    let mut i = base();
    i.open = true;
    i.expanded_width = 600.0;
    i.open_height = Some(300.0);
    let p = pick(&i);
    assert_eq!((p.size.w, p.size.h, p.size.r), (600.0, 318.0, 32.0));
    let mut i = base();
    i.media_playing = true;
    i.badge_logos = 4;
    assert_eq!(pick(&i).size.w, 262.0);
    i.closed_notch_messages = false;
    assert_eq!(pick(&i).size.w, 220.0);
}

/// OVL-009: the microphone ends the slim bar.
#[test]
fn slim_idle_and_dot() {
    let mut i = base();
    i.mini_idle = true;
    let p = pick(&i);
    assert!(p.slim);
    assert_eq!(
        (p.size.w, p.size.h, p.size.r, p.size.ear),
        (96.0, 6.0, 3.0, 0.0)
    );
    i.mic_in_use = true;
    let p = pick(&i);
    assert!(!p.slim);
    assert_eq!((p.size.w, p.size.h), (150.0, 30.0));
    i.privacy = false;
    assert!(pick(&i).slim);
}

/// OVL-010: slim over a maximized browser for the calm states only.
#[test]
fn slim_over_browsers() {
    let mut i = base();
    i.hide_over_browsers = true;
    i.maximized_browser_here = true;
    for set in [
        (|i: &mut PickInput| i.media_playing = true) as fn(&mut PickInput),
        |i| i.timer = true,
        |i| i.focumon_live = true,
        |i| i.unread = 1,
        |_| {},
    ] {
        let mut j = i.clone();
        set(&mut j);
        assert!(pick(&j).slim);
    }
    for set in [
        (|i: &mut PickInput| i.call = true) as fn(&mut PickInput),
        |i| i.dictation = true,
        |i| i.download_started = Some(0),
        |i| i.slot = SlotShows::Message,
        |i| i.card = Some(false),
        |i| i.open = true,
    ] {
        let mut j = i.clone();
        set(&mut j);
        assert!(!pick(&j).slim);
    }
    i.maximized_browser_here = false;
    assert!(!pick(&i).slim);
}

/// OVL-028: 246 px with two rings; Verity only in Idle and Media without timer.
#[test]
fn additions() {
    let mut i = base();
    i.rings = 2;
    assert_eq!(pick(&i).size.w, 246.0);
    i.hidden_fullscreen = true;
    assert_eq!(pick(&i).size.w, 150.0);
    let mut i = base();
    i.rings = 1;
    i.verity = true;
    assert_eq!(pick(&i).size.w, 222.0);
    i.media_playing = true;
    assert_eq!(pick(&i).size.w, 292.0);
    i.timer = true;
    assert_eq!(pick(&i).size.w, 268.0);
    i.phone_view = true;
    assert_eq!(pick(&i).size.w, 420.0);
    let mut i = base();
    i.rings = 2;
    i.mini_idle = true;
    assert_eq!(pick(&i).size.w, 96.0);
}

/// OVL-036: a card at collapsed scale, the open notch at expanded scale; hover growth.
#[test]
fn scale_and_hover() {
    let mut i = base();
    i.collapsed_scale = 0.85;
    i.expanded_scale = 1.3;
    i.card = Some(false);
    assert_eq!(pick(&i).size.scale, 0.85);
    i.open = true;
    assert_eq!(pick(&i).size.scale, 1.3);
    let mut i = base();
    i.hover_growth = true;
    let p = pick(&i);
    assert_eq!((p.size.w, p.size.h, p.size.r), (158.0, 32.0, 16.0));
    assert!((p.size.scale - 1.03).abs() < 1e-6);
    i.mini_idle = true;
    let p = pick(&i);
    assert!(p.slim);
    assert_eq!((p.size.w, p.size.h, p.size.ear), (104.0, 8.0, 0.0));
}

#[test]
fn queue_kinds() {
    let q: Vec<_> = CardKind::ALL.iter().filter(|k| k.queues()).collect();
    assert_eq!(q.len(), 10);
    assert!(!CardKind::Call.queues());
}

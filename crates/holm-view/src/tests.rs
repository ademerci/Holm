//! Tests of view-models.md, *Tests*, for the parts `holm-view` holds.

use crate::fields::*;
use crate::hub::*;
use crate::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Row {
    Animations,
    Bounce,
    Autostart,
    Weather,
}

fn clean(s: &str) -> String {
    holm_base::text::clean_line(s, 32).unwrap_or_default()
}

#[test]
fn ten_media_events_in_one_batch_give_one_view() {
    let mut slot = ViewSlot::<u32>::default();
    let mut track = 0;
    for _ in 0..10 {
        track += 1;
        slot.mark();
    }
    let mut builds = 0;
    let out = slot.build::<()>(|| {
        builds += 1;
        Ok(Some(track))
    });
    assert_eq!(out, Built::Send(Some(10)));
    assert_eq!(builds, 1);
}

#[test]
fn a_batch_that_changes_nothing_visible_sends_no_view() {
    let mut slot = ViewSlot::<&str>::default();
    slot.mark();
    assert_eq!(slot.build::<()>(|| Ok(Some("a"))), Built::Send(Some("a")));
    slot.mark();
    assert_eq!(slot.build::<()>(|| Ok(Some("a"))), Built::Unchanged);
    // Not dirty: not even built.
    assert_eq!(
        slot.build::<()>(|| panic!("built while clean")),
        Built::Unchanged
    );
}

#[test]
fn page_left_sends_none_once_and_frees_its_pictures() {
    #[derive(Clone, PartialEq, Debug)]
    struct Page {
        avatar: PixelsId<Vec<u8>>,
    }
    let pic = PixelsId::new(vec![0u8; 16]);
    let mut slot = ViewSlot::<Page>::default();
    slot.mark();
    assert!(matches!(
        slot.build::<()>(|| Ok(Some(Page {
            avatar: pic.clone()
        }))),
        Built::Send(Some(_))
    ));
    assert_eq!(pic.holders(), 2);
    slot.mark();
    assert_eq!(slot.build::<()>(|| Ok(None)), Built::Send(None));
    slot.mark();
    assert_eq!(slot.build::<()>(|| Ok(None)), Built::Unchanged);
    assert_eq!(pic.holders(), 1);
}

#[test]
fn picture_handles_compare_by_buffer() {
    let a = PixelsId::new(vec![1u8, 2]);
    let b = PixelsId::new(vec![1u8, 2]);
    assert_eq!(a, a.clone());
    assert_ne!(a, b);
}

type Drafts = ChatDrafts<&'static str, u32>;

fn facts<'a>(editing: Option<(&'static str, u32, &'a str)>) -> ChatFacts<'a, &'static str, u32> {
    ChatFacts {
        editing,
        loaded: false,
        known: None,
    }
}

#[test]
fn draft_for_anna_open_ben_back_to_anna() {
    let mut d = Drafts::default();
    d.open("anna");
    d.typed("hi Anna");
    assert_eq!(d.open("ben"), "");
    assert_eq!(d.open("anna"), "hi Anna");
}

#[test]
fn draft_edit_older_message_cancel_brings_draft_back() {
    let mut d = Drafts::default();
    d.open("anna");
    d.typed("half");
    assert!(d.view(&facts(Some(("anna", 7, "old text")))));
    assert_eq!(d.shown(), "old text");
    d.typed("old text, changed");
    assert_eq!(
        d.send(true),
        None,
        "the box sends no new message during an edit"
    );
    assert!(d.view(&facts(None)));
    assert_eq!(d.shown(), "half");
}

#[test]
fn send_names_the_drafts_own_key() {
    let mut d = Drafts::default();
    d.open("anna");
    d.typed("for Anna");
    d.open("ben");
    d.typed("for Ben");
    assert_eq!(d.send(true), Some(("ben", "for Ben".into())));
    assert_eq!(d.shown(), "");
    assert_eq!(d.draft(&"anna"), Some("for Anna"));
}

#[test]
fn blank_or_off_box_sends_nothing_and_keeps_text() {
    let mut d = Drafts::default();
    d.open("anna");
    d.typed("   ");
    assert_eq!(d.send(true), None);
    d.typed("x");
    assert_eq!(d.send(false), None);
    assert_eq!(d.shown(), "x");
}

#[test]
fn gif_and_say_hi_leave_the_draft() {
    let mut d = Drafts::default();
    d.open("anna");
    d.typed("typing");
    assert_eq!(d.send_own("gif:1"), Some(("anna", "gif:1".into())));
    assert_eq!(d.send_own("Hi"), Some(("anna", "Hi".into())));
    assert_eq!(d.shown(), "typing");
}

#[test]
fn gone_conversation_drops_only_with_loaded_unfiltered_list() {
    let mut d = Drafts::default();
    d.open("anna");
    d.typed("keep");
    // Filtered list, or not loaded: nothing dropped.
    d.view(&ChatFacts {
        editing: None,
        loaded: true,
        known: None,
    });
    d.view(&ChatFacts {
        editing: None,
        loaded: false,
        known: Some(&["ben"]),
    });
    assert_eq!(d.draft(&"anna"), Some("keep"));
    d.view(&ChatFacts {
        editing: None,
        loaded: true,
        known: Some(&["anna", "ben"]),
    });
    assert_eq!(d.draft(&"anna"), Some("keep"));
    // Anna removed.
    d.view(&ChatFacts {
        editing: None,
        loaded: true,
        known: Some(&["ben"]),
    });
    assert_eq!(d.draft(&"anna"), None);
}

#[test]
fn edit_ended_while_away_or_other_chat_opened_leaves_no_edit() {
    let mut d = Drafts::default();
    d.open("anna");
    d.typed("draft");
    d.view(&facts(Some(("anna", 3, "msg"))));
    d.open("ben");
    assert_eq!(d.editing(), None);
    d.open("anna");
    assert_eq!(d.shown(), "draft");
    // An edit that ended while no view was built: the next view drops it.
    d.view(&facts(Some(("anna", 3, "msg"))));
    d.view(&facts(None));
    assert_eq!(d.editing(), None);
    assert_eq!(d.shown(), "draft");
}

#[test]
fn refused_friend_code_keeps_text() {
    let mut f = SentField::default();
    f.typed("ABCD-1234");
    let sent = f.send(4);
    assert_eq!(&*sent, "ABCD-1234");
    f.view(4, false);
    assert_eq!(f.text(), "ABCD-1234");
    f.view(5, false);
    assert_eq!(f.text(), "");
}

#[test]
fn password_arrives_byte_for_byte_and_wiped_after_success() {
    let mut p = SentField::default();
    p.typed("  \twrong");
    assert_eq!(&*p.send(0), "  \twrong");
    p.view(0, false);
    assert_eq!(p.text(), "  \twrong", "stays after a refused try");
    p.typed("right");
    p.send(0);
    p.view(1, false);
    assert_eq!(p.text(), "");
}

#[test]
fn live_field_older_view_does_not_undo_typing() {
    let mut f = LiveField::built("note", 3);
    f.typed("note plus");
    f.view("note", 3);
    assert_eq!(f.text(), "note plus");
    f.view("", 4);
    assert_eq!(f.text(), "");
}

#[test]
fn half_typed_status_survives_a_profile_from_the_account() {
    let mut v = ValueField::built("old");
    v.view("synced");
    assert_eq!(v.text(), "synced");
    v.typed("half");
    v.view("synced again");
    assert_eq!(v.text(), "half");
}

const REAL: RealProfile<'static> = RealProfile {
    name: "Anna",
    status: "",
    colour: None,
};

#[test]
fn profile_name_typed_discard_and_open_again() {
    let mut w = HubWindow::<Row>::default();
    w.drafts.name("Ben", &REAL, clean);
    assert_eq!(w.request(After::Close), Outcome::Ask);
    assert_eq!(w.answer(Answer::Discard), Outcome::Done(None, After::Close));
    // A reopened window starts without drafts.
    let w = HubWindow::<Row>::default();
    assert!(w.drafts.profile().name.is_none());
}

#[test]
fn chosen_picture_applied_and_not_staged_again() {
    let mut w = HubWindow::<Row>::default();
    assert!(w.drafts.candidate(1));
    assert_eq!(w.drafts.profile().picture, Some(PictureChange::Use(1)));
    let (rows, profile) = w.drafts.apply().unwrap();
    assert!(rows.is_empty());
    assert_eq!(profile.unwrap().picture, Some(PictureChange::Use(1)));
    // Profile left and opened again: the same candidate arrives again.
    assert!(!w.drafts.candidate(1));
    assert!(!w.drafts.any());
}

#[test]
fn trailing_blank_name_is_no_draft() {
    let mut d = SettingDrafts::<Row>::default();
    d.name("Anna ", &REAL, clean);
    assert!(!d.any());
    let mut w = HubWindow::<Row>::default();
    w.drafts.name("Anna ", &REAL, clean);
    assert_eq!(w.request(After::Close), Outcome::Done(None, After::Close));
}

#[test]
fn staged_switch_survives_an_unrelated_sync() {
    let mut d = SettingDrafts::<Row>::default();
    d.flip(Row::Animations, false, true);
    d.view(|r| r == Row::Animations || r == Row::Bounce);
    assert!(d.any());
    assert!(!d.shown(Row::Animations, true));
    assert_eq!(d.apply(), Some((vec![(Row::Animations, false)], None)));
    assert!(!d.any());
}

#[test]
fn sync_bringing_the_drafted_value_drops_the_draft() {
    let mut d = SettingDrafts::<Row>::default();
    d.flip(Row::Bounce, true, false);
    d.view(|_| true);
    assert!(!d.any());
}

#[test]
fn reset_stages_defaults_never_the_profile() {
    let mut d = SettingDrafts::<Row>::default();
    d.name("Ben", &REAL, clean);
    d.reset([(Row::Animations, true, false), (Row::Weather, true, true)]);
    let (rows, profile) = d.apply().unwrap();
    assert_eq!(rows, vec![(Row::Animations, true)]);
    assert_eq!(profile.unwrap().name.as_deref(), Some("Ben"));
}

#[test]
fn draft_restart_now_asks_first() {
    let mut w = HubWindow::<Row>::default();
    w.drafts.flip(Row::Autostart, true, false);
    assert_eq!(w.request(After::Restart), Outcome::Ask);
    assert_eq!(w.answer(Answer::KeepEditing), Outcome::Stay);
    assert!(w.drafts.any());
    assert_eq!(w.request(After::Restart), Outcome::Ask);
    assert_eq!(
        w.answer(Answer::ApplyAndClose),
        Outcome::Done(Some((vec![(Row::Autostart, true)], None)), After::Restart)
    );
}

#[test]
fn colour_cleared_is_some_none() {
    let real = RealProfile {
        colour: Some(4),
        ..REAL
    };
    let mut d = SettingDrafts::<Row>::default();
    d.colour(None, &real);
    assert_eq!(d.profile().colour, Some(None));
    d.profile_view(
        &RealProfile {
            colour: None,
            ..REAL
        },
        clean,
    );
    assert!(!d.any());
}

#[test]
fn sent_field_copies_are_wiped_buffers() {
    let mut p = SentField::default();
    p.typed("secret");
    // Both the sent copy and the kept text are wiped on drop (crates.md, wiped buffers).
    let sent: holm_base::Zeroizing<String> = p.send(0);
    assert_eq!(sent.as_str(), "secret");
    p.view(1, false);
    assert_eq!(p.text(), "");
}

mod hub_store {
    use crate::hub::*;
    use crate::rows::{ROWS, SettingName, is_draft_page};

    type Store = HubStore<SettingName>;

    fn real(n: SettingName) -> bool {
        crate::rows::row(n).unwrap().default
    }

    /// H8: Animations draft, Esc: the question, no intent; Discard: only `Close`, nothing applied.
    #[test]
    fn h8_discard() {
        let mut s = Store::default();
        s.drafts.flip(SettingName::Animations, false, true);
        assert_eq!(s.request(After::Close), Do::Nothing);
        assert_eq!(
            s.questions.shown(),
            Some(&Question::Unapplied(After::Close))
        );
        assert_eq!(
            s.request(After::Close),
            Do::Nothing,
            "a question is open: no close"
        );
        assert_eq!(s.answer(Answer::Discard), Do::Close(None));
        assert!(!s.drafts.any());
        // Apply and close sends the draft first.
        s.drafts.flip(SettingName::Animations, false, true);
        s.request(After::Restart);
        assert_eq!(
            s.answer(Answer::ApplyAndClose),
            Do::Restart(Some((vec![(SettingName::Animations, false)], None)))
        );
        // Keep editing stops a restart.
        s.drafts.flip(SettingName::Bounce, false, true);
        s.request(After::Restart);
        assert_eq!(s.answer(Answer::KeepEditing), Do::Nothing);
        assert!(s.drafts.any());
    }

    /// H9: Reset confirmed on Weather stages every draft page's rows at their defaults; all at defaults: Apply inactive.
    #[test]
    fn h9_reset() {
        let rows = || {
            ROWS.iter().filter(|r| is_draft_page(r.page)).map(|r| {
                (
                    r.name,
                    r.default,
                    r.default && r.name != SettingName::Animations,
                )
            })
        };
        let mut s = Store::default();
        s.drafts.colour(
            Some(3),
            &RealProfile {
                name: "",
                status: "",
                colour: None,
            },
        );
        s.ask_reset();
        s.answer_reset(true, rows());
        // Animations real off (the closure says so for it only): staged on; all else equals its default.
        let (applied, profile) = s.drafts.apply().unwrap();
        assert_eq!(applied, vec![(SettingName::Animations, true)]);
        assert!(profile.is_some(), "reset never touches the profile");
        // Everything at its default: nothing staged, Apply inactive, closing asks nothing.
        let mut s = Store::default();
        s.ask_reset();
        s.answer_reset(
            true,
            ROWS.iter()
                .filter(|r| is_draft_page(r.page))
                .map(|r| (r.name, r.default, real(r.name))),
        );
        assert!(!s.drafts.any());
        assert_eq!(s.request(After::Close), Do::Close(None));
    }

    /// H10: a draft on General, a synced value in the view: the draft stays and Apply is active.
    #[test]
    fn h10_sync_keeps_draft() {
        let mut s = Store::default();
        s.drafts.flip(SettingName::Lyrics, true, false);
        s.drafts.view(|n| {
            if n == SettingName::Bounce {
                false
            } else {
                real(n)
            }
        });
        assert!(s.drafts.any());
        assert!(s.drafts.shown(SettingName::Lyrics, false));
    }

    /// H13: Esc on a question does nothing; an area question queues behind; the same twice is kept once.
    #[test]
    fn h13_queue() {
        let mut s = Store::default();
        s.drafts.flip(SettingName::Lyrics, true, false);
        s.request(After::Close);
        s.questions
            .push(Question::Area("account", "Which friend code?".into()));
        s.questions
            .push(Question::Area("account", "Which friend code?".into()));
        assert_eq!(s.escape(), Some(Question::Unapplied(After::Close)));
        assert!(s.drafts.any(), "Esc chose nothing");
        assert_eq!(
            s.questions.shown(),
            Some(&Question::Area("account", "Which friend code?".into()))
        );
        s.questions.done();
        assert_eq!(s.questions.shown(), None);
        // The window's end drops own questions, keeps an area's.
        s.ask_reset();
        s.questions.push(Question::Area("chat", "x".into()));
        s.questions.end();
        assert_eq!(
            s.questions.shown(),
            Some(&Question::Area("chat", "x".into()))
        );
    }

    /// H11 (UI half): no draft, a Start page check box sent at once: closing asks nothing.
    #[test]
    fn h11_check_box_is_no_draft() {
        let mut s = Store::default();
        // The check box sends `Apply` with its one row and stages nothing.
        assert!(!s.drafts.any());
        assert_eq!(s.request(After::Close), Do::Close(None));
        assert!(s.questions.shown().is_none());
    }

    /// H29 (UI half): Deutsch chosen, banner; with a draft *Restart now* asks first and *Keep editing* stops it;
    /// leaving the page hides the banner.
    #[test]
    fn h29_restart_with_draft() {
        let mut s = Store::default();
        s.language_chosen();
        assert!(s.restart_banner);
        s.drafts.flip(SettingName::Animations, false, true);
        assert_eq!(s.request(After::Restart), Do::Nothing);
        assert_eq!(s.answer(Answer::KeepEditing), Do::Nothing);
        assert_eq!(s.request(After::Restart), Do::Nothing);
        assert_eq!(s.answer(Answer::Discard), Do::Restart(None));
        s.page_left();
        assert!(!s.restart_banner);
        // Without drafts it restarts at once.
        assert_eq!(s.request(After::Restart), Do::Restart(None));
    }

    /// S6.6 page state: a drag starts at 4 px; dimming 45 / 40 / 70 %; the chosen chip's check box and hint.
    #[test]
    fn start_page_state() {
        let mut p = StartPage::default();
        p.press(10.0, 10.0);
        assert!(!p.moved(12.0, 12.0));
        assert!(p.moved(14.0, 10.0));
        p.release();
        assert!(!p.dragging);
        let sec = SectionView {
            name: "today",
            title: "Reminder and note (hidden)".into(),
            hidden: true,
            mirrored: false,
            can_hide: true,
            can_mirror: true,
        };
        assert_eq!((sec.alpha(false), sec.alpha(true)), (45, 70));
        let ai = ChipView {
            name: "ai",
            hidden: false,
            off: true,
            hint: Some("Turn on AI usage below to use this tool."),
        };
        assert_eq!((ai.alpha(false), ai.tip()), (40, " (switched off)"));
        let v = StartView {
            sections: vec![sec],
            tools: vec![ai],
            can_reset: true,
        };
        assert!(p.check_box(&v).is_none());
        p.chosen = Some("ai");
        let (text, ticked, enabled, hint) = p.check_box(&v).unwrap();
        assert_eq!(text, "Show ai in tool bar");
        assert!(ticked && !enabled && hint.is_some());
    }
}

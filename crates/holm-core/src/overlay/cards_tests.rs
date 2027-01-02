//! `notch-cards.md` *Tests*: core event lists with a fake clock.

use super::cards::*;
use crate::common::{Refusal, Verdict};
use holm_view::cards::*;
use std::collections::BTreeMap;

struct H {
    c: Cards,
    now: u64,
    timers: BTreeMap<Timer, (u64, Option<u64>)>,
    log: Vec<Out>,
    last: Option<NotchView>,
}

impl H {
    fn new() -> Self {
        Self::with(Settings::default())
    }
    fn with(s: Settings) -> Self {
        let mut h = H {
            c: Cards::default(),
            now: 0,
            timers: BTreeMap::new(),
            log: Vec::new(),
            last: None,
        };
        h.ev(In::Settings(s));
        h.ev(In::Started);
        h.log.clear();
        h
    }
    fn ev(&mut self, i: In) {
        self.c.handle(self.now, 600, i);
        self.c.settle();
        for o in std::mem::take(&mut self.c.out) {
            match &o {
                Out::Arm(t, at) => {
                    self.timers.insert(*t, (*at, None));
                }
                Out::Every(t, p) => {
                    self.timers.insert(*t, (self.now + p, Some(*p)));
                }
                Out::Disarm(t) => {
                    self.timers.remove(t);
                }
                Out::View(v) => self.last = Some((**v).clone()),
                _ => {}
            }
            self.log.push(o);
        }
    }
    /// Moves the clock to `t`, firing every due timer on the way.
    fn at(&mut self, t: u64) {
        loop {
            let next = self
                .timers
                .iter()
                .filter(|(k, (at, _))| *at <= t && **k != Timer::Refresh)
                .min_by_key(|(_, (at, _))| *at)
                .map(|(k, v)| (*k, *v));
            let Some((k, (at, every))) = next else { break };
            self.now = at;
            match every {
                Some(p) => {
                    self.timers.insert(k, (at + p, Some(p)));
                }
                None => {
                    self.timers.remove(&k);
                }
            }
            self.ev(In::Timer(k));
        }
        self.now = t;
    }
    fn state(&self) -> State {
        self.view().state
    }
    fn view(&self) -> NotchView {
        self.last.clone().unwrap()
    }
    fn open(&self) -> bool {
        self.c.is_open_now()
    }
    fn has(&self, o: &Out) -> bool {
        self.log.contains(o)
    }
    fn take(&mut self) -> Vec<Out> {
        std::mem::take(&mut self.log)
    }
}

fn card(kind: CardKind, id: u64) -> CardReq {
    CardReq {
        kind,
        id,
        look: CardLook {
            icon: CardIcon::Symbol('x'),
            icon_colour: LookColour::Accent,
            title: "t".into(),
            line: "l".into(),
            progress: None,
            picture_clickable: false,
            picture_tip: None,
        },
        buttons: vec![CardButton {
            id: 0,
            text: "Close".into(),
            stays: false,
            off: false,
        }],
        auto_hide: None,
        waits: false,
        running: false,
        line: None,
    }
}
fn waiting(kind: CardKind, id: u64) -> CardReq {
    CardReq {
        waits: true,
        ..card(kind, id)
    }
}
fn peek(kind: PopoutKind) -> PopoutReq {
    PopoutReq {
        kind,
        look: PopLook::Peek(PeekLook::text("p")),
        length: None,
        sender: None,
    }
}
fn message() -> PopoutReq {
    PopoutReq {
        kind: PopoutKind::Message,
        look: PopLook::Message(MessageLook {
            logo: Logo::ChatSign,
            title: "Lena".into(),
            text: "hi".into(),
        }),
        length: None,
        sender: Some(crate::common::Sender {
            app: Some("WhatsApp".into()),
            title: "Lena".into(),
        }),
    }
}

/// OVL-007: message 5 s then call.
#[test]
fn message_then_call() {
    let mut h = H::new();
    h.ev(In::Source(Source::Call(Some(Call {
        logo: "x".into(),
        title: "Max".into(),
        started: 0,
        muted: false,
    }))));
    assert_eq!(h.state(), State::Call);
    h.ev(In::Popout(message()));
    assert!(h.has(&Out::PopoutShown(PopoutKind::Message, true)));
    assert_eq!(h.state(), State::Message);
    h.at(4_999);
    assert_eq!(h.state(), State::Message);
    h.at(5_000);
    assert_eq!(h.state(), State::Call);
}

/// OVL-023: message 5 s then Badge.
#[test]
fn message_then_badge() {
    let mut h = H::new();
    h.ev(In::Source(Source::Unread {
        count: 1,
        logos: 1,
        senders: vec!["Lena".into()],
    }));
    h.ev(In::Popout(message()));
    h.at(5_000);
    assert_eq!(h.state(), State::Badge);
    assert_eq!(h.view().size.w, 170.0);
}

/// OVL-009: the microphone ends the slim bar, with its dot.
#[test]
fn mic_ends_slim() {
    let mut h = H::with(Settings {
        mini_idle: true,
        ..Settings::default()
    });
    assert_eq!(h.view().size.w, 96.0);
    h.ev(In::Source(Source::MicInUse(true)));
    let v = h.view();
    assert_eq!((v.size.w, v.size.h), (150.0, 30.0));
    assert_eq!(v.dots, (true, false));
}

/// OVL-010: a maximized browser on the notch's display makes the player slim; elsewhere it does not.
#[test]
fn browser_slim() {
    let mut h = H::with(Settings {
        hide_over_browsers: true,
        ..Settings::default()
    });
    h.ev(In::Source(Source::MediaPlaying(true)));
    let fw = |p: &str, on: bool| In::FrontWindow {
        fullscreen: false,
        program: Some(p.into()),
        maximized: true,
        on_notch_display: on,
    };
    h.ev(fw("firefox", true));
    assert_eq!(h.view().size.w, 96.0);
    h.ev(fw("Code", true));
    assert_eq!(h.view().size.w, 220.0);
    h.ev(fw("chrome.exe", false));
    assert_eq!(h.view().size.w, 220.0);
}

#[test]
fn browser_names() {
    for p in [
        "chrome",
        "CHROME",
        "msedge.exe",
        "Google Chrome",
        "chromium-browse",
        "zen",
        "Safari",
    ] {
        assert!(is_browser(p), "{p}");
    }
    for p in ["chromedriver", "code", "", "edge"] {
        assert!(!is_browser(p), "{p}");
    }
}

/// OVL-011: open calculator, fullscreen on and off, open again shows home.
#[test]
fn fullscreen_then_home() {
    let mut h = H::new();
    h.ev(In::Clicked {
        left: true,
        target: None,
    });
    h.ev(In::ToolButton(ToolId::Calculator));
    assert_eq!(h.c.page(), Page::Tool(ToolId::Calculator));
    h.ev(In::FrontWindow {
        fullscreen: true,
        program: None,
        maximized: false,
        on_notch_display: true,
    });
    assert!(h.has(&Out::Closed(Way::Fullscreen)));
    assert!(h.has(&Out::Visibility(Vis::HiddenFullscreen)));
    assert!(h.log.iter().any(|o| matches!(o, Out::Shape(_, false, _))));
    h.ev(In::FrontWindow {
        fullscreen: false,
        program: None,
        maximized: false,
        on_notch_display: true,
    });
    h.ev(In::Clicked {
        left: true,
        target: None,
    });
    assert_eq!(h.c.page(), Page::Home);
}

/// OVL-012: crossing under 140 ms does not open; a card blocks hover.
#[test]
fn hover() {
    let mut h = H::new();
    h.ev(In::PointerEntered { on_ring: false });
    assert!(
        h.log
            .iter()
            .any(|o| matches!(o, Out::Shape(s, true, true) if s.w == 158.0))
    );
    h.at(100);
    h.ev(In::PointerLeft);
    h.at(1_000);
    assert!(!h.open());
    h.ev(In::PointerEntered { on_ring: true });
    h.at(1_140);
    assert!(h.open());
    assert_eq!(h.c.page(), Page::Tool(ToolId::Ai));
    let mut h = H::new();
    h.ev(In::Card(card(CardKind::Screenshot, 1)));
    h.ev(In::PointerEntered { on_ring: false });
    h.at(500);
    assert!(!h.open());
}

/// OVL-013: a click opens at once.
#[test]
fn click_opens() {
    let mut h = H::new();
    h.ev(In::Clicked {
        left: true,
        target: None,
    });
    assert!(h.open());
    assert!(h.has(&Out::NotchOpened));
    assert_eq!(h.state(), State::Expanded);
}

/// OVL-014: the calculator closes 300 ms after leaving, then home; a dragged slider holds it.
#[test]
fn leave_closes() {
    let mut h = H::new();
    h.ev(In::PointerEntered { on_ring: false });
    h.ev(In::Clicked {
        left: true,
        target: None,
    });
    h.ev(In::ToolButton(ToolId::Calculator));
    h.ev(In::Source(Source::SliderDragged(true)));
    h.ev(In::PointerLeft);
    h.at(1_000);
    assert!(h.open());
    h.ev(In::Source(Source::SliderDragged(false)));
    h.at(1_300);
    assert!(!h.open());
    assert!(h.has(&Out::Closed(Way::Leave)));
    assert_eq!(h.c.page(), Page::Home);
    // A row removed under the pointer: a leave within 250 ms is ignored.
    h.ev(In::PointerEntered { on_ring: false });
    h.ev(In::Clicked {
        left: true,
        target: None,
    });
    h.ev(In::RowRemovedUnderPointer);
    h.ev(In::PointerLeft);
    h.at(2_000);
    assert!(h.open());
}

/// OVL-015: stays closed after Chats until the pointer moves 3 px.
#[test]
fn stays_closed_after_chats() {
    let mut h = H::new();
    h.ev(In::PointerEntered { on_ring: false });
    h.ev(In::PointerMoved { x: 10.0, y: 5.0 });
    h.ev(In::Clicked {
        left: true,
        target: None,
    });
    h.ev(In::ToolButton(ToolId::Chats));
    assert!(h.has(&Out::OpenWindow(holm_view::PageKey::Chat)));
    assert!(h.has(&Out::Closed(Way::Opened)));
    h.ev(In::PointerLeft);
    h.ev(In::PointerEntered { on_ring: false });
    h.ev(In::PointerMoved { x: 11.0, y: 6.0 });
    h.at(500);
    assert!(!h.open());
    h.ev(In::PointerMoved { x: 20.0, y: 5.0 });
    h.ev(In::PointerLeft);
    h.ev(In::PointerEntered { on_ring: false });
    h.at(1_000);
    assert!(h.open());
}

/// OVL-015: `CloseNotch { stay_closed: true }` on the closed notch keeps the point.
#[test]
fn close_notch_on_closed_keeps_point() {
    let mut h = H::new();
    h.ev(In::PointerEntered { on_ring: false });
    h.ev(In::PointerMoved { x: 1.0, y: 1.0 });
    h.ev(In::MenuOpened);
    h.ev(In::CloseNotch { stay_closed: true });
    h.ev(In::MenuClosed);
    h.ev(In::PointerLeft);
    h.ev(In::PointerEntered { on_ring: false });
    h.at(1_000);
    assert!(!h.open());
}

/// OVL-022: a peek while open is dropped, also after closing.
#[test]
fn peek_while_open_dropped() {
    let mut h = H::new();
    h.ev(In::Clicked {
        left: true,
        target: None,
    });
    h.ev(In::Popout(peek(PopoutKind::Status)));
    assert!(h.has(&Out::PopoutRefused(
        PopoutKind::Status,
        Refusal::Silenced(Verdict::Show)
    )));
    h.ev(In::Escape);
    assert_eq!(h.state(), State::Idle);
}

/// OVL-025: two changes, the bar goes 1.6 s after the second.
#[test]
fn volume() {
    let mut h = H::new();
    h.ev(In::VolumeChanged {
        level: 0.5,
        muted: false,
    });
    h.at(1_000);
    h.ev(In::VolumeChanged {
        level: 0.6,
        muted: false,
    });
    h.at(2_599);
    assert_eq!(h.state(), State::Volume);
    h.at(2_600);
    assert_eq!(h.state(), State::Idle);
}

/// OVL-046: volume with the status line hidden shows inside the open notch.
#[test]
fn volume_inline() {
    let mut h = H::with(Settings {
        home_hidden: vec![SectionId::Status],
        ..Settings::default()
    });
    h.ev(In::Clicked {
        left: true,
        target: None,
    });
    h.ev(In::VolumeChanged {
        level: 0.3,
        muted: true,
    });
    assert_eq!(h.view().volume_inline, Some((0.3, true)));
    let mut h = H::new();
    h.ev(In::Clicked {
        left: true,
        target: None,
    });
    h.ev(In::VolumeChanged {
        level: 0.3,
        muted: true,
    });
    assert_eq!(h.view().volume_inline, None);
}

/// OVL-024: the pointer on a card re-arms its auto-hide; a waiting request survives a timer done.
#[test]
fn card_auto_hide_and_pointer() {
    let mut h = H::new();
    h.ev(In::Card(card(CardKind::Screenshot, 1)));
    assert!(h.has(&Out::CardShown(CardKind::Screenshot, 1, true)));
    assert_eq!(h.state(), State::Task);
    h.ev(In::PointerEntered { on_ring: false });
    h.at(5_000);
    assert!(!h.has(&Out::CardTimedOut(CardKind::Screenshot, 1)));
    h.ev(In::PointerLeft);
    h.at(10_000);
    assert!(h.has(&Out::CardTimedOut(CardKind::Screenshot, 1)));
    assert_eq!(h.state(), State::Idle);

    let mut h = H::new();
    h.ev(In::Card(waiting(CardKind::FileOffer, 7)));
    let mut t = card(CardKind::TimerDone, 2);
    t.line = Some((PeekLook::text("Timer done · 5 min"), 8_000));
    h.ev(In::Card(t));
    assert!(h.has(&Out::CardRefused(CardKind::TimerDone, 2, Refusal::Busy)));
    assert_eq!(h.state(), State::Peek);
    h.at(8_000);
    assert_eq!(h.state(), State::Task);
    assert_eq!(h.view().card.unwrap().id, 7);
}

/// 4.5: buttons, `stays`, picture, `StoreOffer`, the screenshot card's empty spot.
#[test]
fn buttons() {
    let mut h = H::new();
    let mut c = waiting(CardKind::Screenshot, 1);
    c.buttons = vec![
        CardButton {
            id: 3,
            text: "Copy text".into(),
            stays: true,
            off: false,
        },
        CardButton {
            id: 4,
            text: "x".into(),
            stays: false,
            off: true,
        },
    ];
    h.ev(In::Card(c));
    h.ev(In::CardButton(4));
    assert!(!h.log.iter().any(|o| matches!(o, Out::CardAnswered(..))));
    h.ev(In::CardButton(3));
    assert!(h.has(&Out::CardAnswered(
        CardKind::Screenshot,
        1,
        Answer::Button(3)
    )));
    assert_eq!(h.state(), State::Task);
    h.ev(In::Clicked {
        left: true,
        target: None,
    });
    assert!(h.has(&Out::CardDismissed(CardKind::Screenshot, 1)));
    assert!(!h.open());

    let mut h = H::new();
    let mut s = waiting(CardKind::StoreOffer, 1);
    s.buttons = vec![
        CardButton {
            id: 0,
            text: "Use it".into(),
            stays: false,
            off: false,
        },
        CardButton {
            id: 1,
            text: "Start new".into(),
            stays: false,
            off: false,
        },
    ];
    h.ev(In::Card(s));
    h.at(120_000);
    assert_eq!(h.state(), State::Task);
    h.ev(In::CardButton(1));
    assert!(h.has(&Out::StoreAnswer(false)));
    assert!(!h.log.iter().any(|o| matches!(o, Out::CardAnswered(..))));
    assert_eq!(h.state(), State::Idle);
}

/// 4.1, 4.2, 4.7: update in place keeps the card; queued cards show oldest first; `CardDone` plus a new request in
/// one turn gives the new one the slot.
#[test]
fn queue_and_update_in_place() {
    let mut h = H::new();
    h.ev(In::Card(waiting(CardKind::FileOffer, 1)));
    h.take();
    let mut upd = waiting(CardKind::FileOffer, 1);
    upd.look.title = "new".into();
    h.ev(In::Card(upd));
    assert!(
        !h.log
            .iter()
            .any(|o| matches!(o, Out::CardShown(..) | Out::CardTimedOut(..)))
    );
    assert_eq!(h.view().card.unwrap().look.title, "new");
    h.ev(In::Card(waiting(CardKind::DiskWarning, 2)));
    h.ev(In::Card(waiting(CardKind::SaveFailed, 3)));
    h.ev(In::Card(card(CardKind::CopyOffer, 4)));
    assert!(h.has(&Out::CardRefused(CardKind::CopyOffer, 4, Refusal::Busy)));
    h.ev(In::CardDone(CardKind::FileOffer, 1));
    assert_eq!(h.view().card.unwrap().id, 2);
    h.ev(In::CardDone(CardKind::DiskWarning, 2));
    assert_eq!(h.view().card.unwrap().id, 3);
    // Same turn: CardDone then a new request of the same area gets the slot before the queue.
    h.ev(In::Card(waiting(CardKind::Reminder, 9)));
    h.c.handle(h.now, 600, In::CardDone(CardKind::SaveFailed, 3));
    h.c.handle(h.now, 600, In::Card(card(CardKind::CallInfo, 5)));
    h.ev(In::Resumed);
    assert_eq!(h.view().card.unwrap().kind, CardKind::CallInfo);
}

/// Each row of the busy table.
#[test]
fn busy_table_rows() {
    use CardKind::*;
    for (k, want) in [
        (Reminder, "queued"),
        (FriendRequest, "queued"),
        (PhoneQuestion, "queued"),
        (DiskWarning, "queued"),
        (FirstStart, "queued"),
        (AiConsent, "queued"),
        (Achievement, "timedout"),
        (DownloadDone, "refused"),
        (Usb, "refused"),
        (CopyOffer, "refused"),
        (Screenshot, "refused"),
    ] {
        let mut h = H::new();
        h.ev(In::Card(waiting(Transfer, 1)));
        h.take();
        let mut r = card(k, 2);
        r.line = Some((PeekLook::text("line"), 4_000));
        h.ev(In::Card(r));
        let got = if h.has(&Out::CardRefused(k, 2, Refusal::Busy)) {
            "refused"
        } else if h.has(&Out::CardTimedOut(k, 2)) {
            "timedout"
        } else {
            "queued"
        };
        assert_eq!(got, want, "{k:?}");
        assert_eq!(h.state(), State::Peek, "{k:?} line");
        h.ev(In::CardDone(Transfer, 1));
        h.at(4_000);
        let shown = h.view().card.map(|c| c.kind);
        assert_eq!(shown == Some(k), want == "queued", "{k:?} drained");
    }
}

/// A card with an auto-hide is replaced by another kind; `Usb` never replaces another card.
#[test]
fn replace_rules() {
    let mut h = H::new();
    h.ev(In::Card(card(CardKind::Screenshot, 1)));
    h.ev(In::Card(card(CardKind::CopyOffer, 2)));
    assert!(h.has(&Out::CardTimedOut(CardKind::Screenshot, 1)));
    assert_eq!(h.view().card.unwrap().kind, CardKind::CopyOffer);
    h.ev(In::Card(card(CardKind::Usb, 3)));
    assert!(h.has(&Out::CardRefused(CardKind::Usb, 3, Refusal::Busy)));
    // A call takes the slot; a waiting card goes to the head of the queue.
    let mut h = H::new();
    h.ev(In::Card(waiting(CardKind::FriendRequest, 1)));
    h.ev(In::Card(waiting(CardKind::DiskWarning, 2)));
    h.ev(In::Card(waiting(CardKind::Call, 3)));
    assert_eq!(h.view().card.unwrap().kind, CardKind::Call);
    h.ev(In::CardDone(CardKind::Call, 3));
    assert_eq!(h.view().card.unwrap().kind, CardKind::FriendRequest);
}

/// A new card closes the open notch (W10); a `Message` card is refused while open.
#[test]
fn card_closes_open_notch() {
    let mut h = H::new();
    h.ev(In::Clicked {
        left: true,
        target: None,
    });
    h.ev(In::Card(card(CardKind::Message, 1)));
    assert!(h.has(&Out::CardRefused(CardKind::Message, 1, Refusal::Busy)));
    assert!(h.open());
    h.ev(In::Card(card(CardKind::Screenshot, 2)));
    assert!(h.has(&Out::Closed(Way::NewCard)));
    assert_eq!(h.state(), State::Task);
}

/// OVL-026: the drag leaves and the view ends after 250 ms; a further `Over` keeps it.
#[test]
fn share_drag() {
    let mut h = H::new();
    h.ev(In::ShareDrag(ShareDrag::Over { from_shelf: false }));
    assert_eq!(h.state(), State::Share);
    assert!(h.has(&Out::ShareView(true)));
    h.ev(In::ShareDrag(ShareDrag::Left));
    h.at(200);
    h.ev(In::ShareDrag(ShareDrag::Over { from_shelf: false }));
    h.at(3_100);
    assert_eq!(h.state(), State::Share);
    h.ev(In::ShareDrag(ShareDrag::Left));
    h.at(3_450);
    assert_eq!(h.state(), State::Idle);
    assert!(h.has(&Out::ShareViewEnded));
    h.ev(In::ShareDrag(ShareDrag::Over { from_shelf: true }));
    assert_eq!(h.state(), State::Idle);
    // A file offer ends the share view.
    h.ev(In::ShareDrag(ShareDrag::Over { from_shelf: false }));
    h.take();
    h.ev(In::Card(waiting(CardKind::FileOffer, 1)));
    assert!(h.has(&Out::ShareViewEnded));
    assert_eq!(h.state(), State::Task);
}

/// Picking by click: 900 ms after a leave, 12 s after a dialog.
#[test]
fn picking() {
    let mut h = H::new();
    h.ev(In::TargetPicking(Some(true)));
    h.at(11_999);
    assert_eq!(h.state(), State::Share);
    h.at(12_000);
    assert_eq!(h.state(), State::Idle);
    h.ev(In::TargetPicking(Some(false)));
    h.ev(In::PointerEntered { on_ring: false });
    h.at(20_000);
    assert_eq!(h.state(), State::Share);
    h.ev(In::PointerLeft);
    h.at(20_900);
    assert_eq!(h.state(), State::Idle);
}

/// OVL-027: the shortcut does nothing while the QR view shows.
#[test]
fn phone_blocks_shortcut() {
    let mut h = H::new();
    h.ev(In::PhoneLink(true));
    h.ev(In::HotKey);
    assert!(!h.open());
    assert_eq!(h.state(), State::Phone);
    h.ev(In::Card(card(CardKind::Screenshot, 1)));
    assert_eq!(h.state(), State::Task);
}

/// OVL-031: the bar shows while a tool is open; the player replaces today.
#[test]
fn sections() {
    let mut h = H::with(Settings {
        home_hidden: vec![SectionId::Tools],
        home_swapped: vec![SectionId::Main],
        ..Settings::default()
    });
    h.ev(In::Clicked {
        left: true,
        target: None,
    });
    let ids: Vec<_> = h.view().sections.iter().map(|s| s.0).collect();
    assert_eq!(
        ids,
        [
            SectionId::Main,
            SectionId::Today,
            SectionId::Live,
            SectionId::Shelf,
            SectionId::Status
        ]
    );
    assert!(h.view().sections[0].1);
    h.ev(In::ToolButton(ToolId::Notes));
    assert_eq!(h.view().sections[0].0, SectionId::Tools);
    h.ev(In::Source(Source::PlayerShown(true)));
    assert!(!h.view().sections.iter().any(|s| s.0 == SectionId::Today));
}

/// OVL-032: second click returns home with `PageShown(Home)` and no `Closed`; hidden buttons.
#[test]
fn tool_bar() {
    let mut h = H::with(Settings {
        home_hidden_tools: vec![ToolId::Totp],
        can_mixer: false,
        ..Settings::default()
    });
    h.ev(In::Clicked {
        left: true,
        target: None,
    });
    let tools: Vec<_> = h.view().tools.iter().map(|t| t.0).collect();
    assert!(
        !tools.contains(&ToolId::Totp)
            && !tools.contains(&ToolId::Mixer)
            && !tools.contains(&ToolId::Ai)
    );
    h.ev(In::ToolButton(ToolId::Notes));
    assert!(h.view().tools.contains(&(ToolId::Notes, true)));
    h.take();
    h.ev(In::ToolButton(ToolId::Notes));
    assert!(h.has(&Out::PageShown(Page::Home)));
    assert!(!h.log.iter().any(|o| matches!(o, Out::Closed(_))));
    h.ev(In::ToolButton(ToolId::Color));
    assert!(h.has(&Out::Closed(Way::Picker)) && h.has(&Out::StartPicker));
}

/// OVL-035: a pinned clock stays on click outside and leave; the shortcut closes it.
#[test]
fn pinned_clock() {
    let mut h = H::new();
    h.ev(In::HotKey);
    h.ev(In::ClockClicked);
    h.ev(In::PinClicked);
    h.ev(In::ClickOutside);
    h.ev(In::PointerLeft);
    h.at(2_000);
    assert!(h.open());
    h.ev(In::HotKey);
    assert!(!h.open());
    assert_eq!(h.c.page(), Page::Home);
}

/// OVL-037: the menu holds the open notch; closing it with the pointer outside arms the leave.
#[test]
fn menu_holds() {
    let mut h = H::new();
    h.ev(In::PointerEntered { on_ring: false });
    h.ev(In::Clicked {
        left: true,
        target: None,
    });
    h.ev(In::MenuOpened);
    h.ev(In::PointerLeft);
    h.at(2_000);
    assert!(h.open());
    h.ev(In::MenuClosed);
    h.at(2_300);
    assert!(!h.open());
    h.ev(In::ToggleMute);
    assert!(h.has(&Out::SetMute(true)));
    assert_eq!(h.view().quiet_note, Some(QuietNote::Muted));
    assert!(h.view().menu.mute_pop_outs);
}

/// OVL-040: the shortcut twice; a taken shortcut makes the notch visible with hover.
#[test]
fn hidden_by_choice() {
    let mut h = H::with(Settings {
        hide_notch: true,
        ..Settings::default()
    });
    assert!(
        h.has(&Out::Visibility(Vis::HiddenByChoice))
            || h.view().notch == NotchState::HiddenByChoice
    );
    h.ev(In::PointerEntered { on_ring: false });
    h.at(500);
    assert!(!h.open());
    h.ev(In::HotKey);
    assert!(h.open());
    assert!(h.has(&Out::Visibility(Vis::Shown)));
    h.ev(In::PointerLeft);
    h.at(2_000);
    assert!(h.open());
    h.ev(In::HotKey);
    assert!(!h.open());
    assert!(h.has(&Out::Visibility(Vis::HiddenByChoice)));
    h.ev(In::ShortcutTaken(true));
    assert_eq!(h.view().notch, NotchState::Closed);
    h.ev(In::PointerEntered { on_ring: false });
    h.at(3_000);
    assert!(h.open());
}

/// OVL-024, OVL-040: cards that come back.
#[test]
fn cards_come_back() {
    // A transfer question pushed back by CallWait returns on a hidden notch.
    let mut h = H::with(Settings {
        hide_notch: true,
        ..Settings::default()
    });
    h.ev(In::Card(waiting(CardKind::Transfer, 1)));
    assert!(h.has(&Out::Visibility(Vis::Shown)));
    h.ev(In::Card(waiting(CardKind::CallWait, 2)));
    assert_eq!(h.view().card.unwrap().kind, CardKind::CallWait);
    h.ev(In::Card(waiting(CardKind::DiskWarning, 3)));
    h.ev(In::CardDone(CardKind::CallWait, 2));
    assert_eq!(h.view().card.unwrap().kind, CardKind::Transfer);
    h.ev(In::CardDone(CardKind::Transfer, 1));
    assert!(h.view().card.is_none());
    assert_eq!(h.view().notch, NotchState::HiddenByChoice);

    // A RunOutUnseen card stays unseen after fullscreen with HideNotch.
    let mut h = H::with(Settings {
        hide_notch: true,
        ..Settings::default()
    });
    let fs = |on| In::FrontWindow {
        fullscreen: on,
        program: None,
        maximized: false,
        on_notch_display: true,
    };
    h.ev(fs(true));
    h.ev(In::Card(card(CardKind::DownloadDone, 1)));
    h.ev(fs(false));
    assert_eq!(h.state(), State::Idle);
    assert!(!h.has(&Out::CardShown(CardKind::DownloadDone, 1, true)));
    h.at(6_000);
    assert!(h.has(&Out::CardTimedOut(CardKind::DownloadDone, 1)));
}

/// OVL-050: held achievements show when fullscreen ends.
#[test]
fn held_achievements() {
    let mut h = H::new();
    h.ev(In::Clicked {
        left: true,
        target: None,
    });
    h.ev(In::Card(card(CardKind::Achievement, 1)));
    assert!(h.open());
    h.ev(In::FrontWindow {
        fullscreen: true,
        program: None,
        maximized: false,
        on_notch_display: true,
    });
    assert!(h.view().card.is_none());
    h.ev(In::FrontWindow {
        fullscreen: false,
        program: None,
        maximized: false,
        on_notch_display: true,
    });
    assert_eq!(h.view().card.unwrap().kind, CardKind::Achievement);
    assert!(h.has(&Out::CardShown(CardKind::Achievement, 1, true)));
}

/// OVL-050: every way of closing gives home, `Closed` and releases held achievements.
#[test]
fn every_way_closes_the_same() {
    type Step = fn(&mut H);
    let ways: [(Way, Step); 12] = [
        (Way::Leave, |h| {
            h.ev(In::PointerLeft);
            let t = h.now + 300;
            h.at(t);
        }),
        (Way::ClickOutside, |h| h.ev(In::ClickOutside)),
        (Way::Shortcut, |h| h.ev(In::HotKey)),
        (Way::Escape, |h| h.ev(In::Escape)),
        (Way::KeyboardGone, |h| {
            h.ev(In::PointerLeft);
            h.ev(In::KeyboardGone);
        }),
        (Way::Share, |h| {
            h.ev(In::ShareDrag(ShareDrag::Over { from_shelf: false }))
        }),
        (Way::Picking, |h| h.ev(In::TargetPicking(Some(false)))),
        (Way::Opened, |h| h.ev(In::CloseNotch { stay_closed: false })),
        (Way::Phone, |h| h.ev(In::PhoneLink(true))),
        (Way::NewCard, |h| {
            h.ev(In::Card(card(CardKind::Screenshot, 9)))
        }),
        (Way::Picker, |h| h.ev(In::ToolButton(ToolId::Color))),
        (Way::Fullscreen, |h| {
            h.ev(In::FrontWindow {
                fullscreen: true,
                program: None,
                maximized: false,
                on_notch_display: true,
            })
        }),
    ];
    for (way, f) in ways {
        let mut h = H::new();
        h.ev(In::PointerEntered { on_ring: false });
        h.ev(In::Clicked {
            left: true,
            target: None,
        });
        h.ev(In::ClockClicked);
        h.ev(In::Card(card(CardKind::Achievement, 1)));
        h.take();
        f(&mut h);
        assert!(!h.open(), "{way:?}");
        assert!(h.has(&Out::Closed(way)), "{way:?}");
        assert!(h.has(&Out::PageShown(Page::Home)), "{way:?}");
        assert_eq!(h.c.page(), Page::Home, "{way:?}");
    }
}

/// OVL-046: choosing a place replaces the player in main (the view drops today as with the player).
#[test]
fn choosing_place() {
    let mut h = H::new();
    h.ev(In::Source(Source::MediaPlaying(true)));
    h.ev(In::Source(Source::PlayerShown(true)));
    h.ev(In::Source(Source::ChoosingPlace(true)));
    h.ev(In::Clicked {
        left: true,
        target: None,
    });
    assert!(!h.view().sections.iter().any(|s| s.0 == SectionId::Today));
}

/// NTF-010: a muted VIP message is dropped and counted; the USB card still shows.
#[test]
fn muted_message_and_usb() {
    let mut h = H::with(Settings {
        mute_pop_outs: true,
        ..Settings::default()
    });
    h.ev(In::Popout(message()));
    assert!(h.has(&Out::PopoutRefused(
        PopoutKind::Message,
        Refusal::Silenced(Verdict::DropCounted)
    )));
    assert!(!h.has(&Out::MessageHeard));
    h.ev(In::Card(card(CardKind::Usb, 1)));
    assert!(h.has(&Out::CardShown(CardKind::Usb, 1, true)));
}

/// The shortcut pop-out waits while hidden and shows after.
#[test]
fn shortcut_peek_waits() {
    let mut h = H::with(Settings {
        hide_notch: true,
        ..Settings::default()
    });
    h.ev(In::Popout(peek(PopoutKind::Shortcut)));
    assert!(
        !h.log
            .iter()
            .any(|o| matches!(o, Out::PopoutShown(..) | Out::PopoutRefused(..)))
    );
    h.ev(In::ShortcutTaken(true));
    assert!(
        h.has(&Out::PopoutShown(PopoutKind::Shortcut, true)),
        "{:?}",
        h.log
    );
}

/// 3.4: the update offer waits while hovered or a card shows; the update note does not.
#[test]
fn update_offer() {
    let mut h = H::new();
    h.ev(In::Card(card(CardKind::Screenshot, 1)));
    h.ev(In::Popout(peek(PopoutKind::UpdateOffer)));
    assert!(h.has(&Out::PopoutRefused(PopoutKind::UpdateOffer, Refusal::Busy)));
    h.ev(In::Popout(peek(PopoutKind::UpdateNote)));
    assert!(h.has(&Out::PopoutShown(PopoutKind::UpdateNote, true)));
}

/// Started sends visibility, a first shape without animation and `NotchReady`.
#[test]
fn started() {
    let mut c = Cards::default();
    c.handle(0, 0, In::Started);
    assert!(c.out.contains(&Out::Visibility(Vis::Shown)));
    assert!(
        c.out
            .iter()
            .any(|o| matches!(o, Out::Shape(_, false, false)))
    );
    assert_eq!(c.out.last(), Some(&Out::NotchReady));
}

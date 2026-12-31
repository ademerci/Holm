//! The *Tests* of `notifications.md` the core can prove alone: scripted events, fake time, no real system.

use holm_base::msg::{Mono, OpId, Wall};
use holm_core::common::{Now, Seed, SystemEffect, SystemEvent};
use holm_core::notify::*;
use holm_core::{Core, Effect as E, Event as Ev};

const SEED: Seed = Seed([3; 32]);
const T0: i64 = 1_700_000_000_000;

struct T {
    core: Core,
    t: u64,
    view: NotifyView,
    out: Vec<Effect>,
}

fn on() -> Settings {
    Settings {
        messages: true,
        closed_notch_messages: true,
        downloads: true,
        privacy: true,
        caps_lock: true,
        connectivity: true,
        vpn: true,
        usb_drives: true,
        disk_warning: true,
        ..Settings::default()
    }
}

fn toast(id: u32, app: &str, lines: &[&str], ticks_ms: i64) -> SystemToast {
    SystemToast {
        id,
        app_id: app.into(),
        app_name: String::new(),
        lines: lines.iter().map(|s| s.to_string()).collect(),
        ticks: ticks(Wall(ticks_ms)),
    }
}

const SLACK: &str = "com.squirrel.slack.slack";
const WA: &str = "5319275A.WhatsAppDesktop_cv1g1gvanyjgm!App";

impl T {
    fn new(linux: bool, s: Settings) -> Self {
        let mut t = T {
            core: Core::new(),
            t: 0,
            view: NotifyView::default(),
            out: Vec::new(),
        };
        t.send(Event::Os {
            linux,
            decimal: '.',
        });
        t.sys(SystemEvent::Started);
        t.send(Event::Settings(s, Origin::User));
        t
    }
    fn now(&self) -> Now {
        Now {
            mono: Mono(self.t),
            wall: Wall(T0 + self.t as i64),
        }
    }
    fn take(&mut self, all: Vec<E>) -> Vec<Effect> {
        let mut mine = Vec::new();
        for e in all {
            if let E::Notify(x) = e {
                if let Effect::View(v) = &x {
                    self.view = (**v).clone();
                }
                mine.push(x);
            }
        }
        self.out.extend(mine.clone());
        mine
    }
    fn send(&mut self, e: Event) -> Vec<Effect> {
        let n = self.now();
        let r = self.core.handle(Ev::Notify(e), n, SEED);
        self.take(r)
    }
    fn sys(&mut self, e: SystemEvent) -> Vec<Effect> {
        let n = self.now();
        let r = self.core.handle(Ev::System(e), n, SEED);
        self.take(r)
    }
    fn wait(&mut self, ms: u64) -> Vec<Effect> {
        let end = self.t + ms;
        let mut out = Vec::new();
        loop {
            let next = self.core.wake(self.now()).filter(|m| m.0 <= end);
            match next {
                Some(m) => {
                    self.t = self.t.max(m.0);
                    let n = self.now();
                    for k in self.core.take_due(n) {
                        let r = self.core.handle(Ev::Timer(k), n, SEED);
                        out.extend(self.take(r));
                    }
                }
                None => break,
            }
        }
        self.t = end;
        out
    }
    /// The op of the last effect `f` picks.
    fn op(&self, f: impl Fn(&Effect) -> Option<OpId>) -> OpId {
        self.out.iter().rev().find_map(f).expect("no such effect")
    }
    fn read_op(&self) -> OpId {
        self.op(|e| {
            if let Effect::RefreshNotifications(o) = e {
                Some(*o)
            } else {
                None
            }
        })
    }
    fn answer(&mut self, list: Vec<SystemToast>) -> Vec<Effect> {
        let op = self.read_op();
        self.send(Event::Notifications(op, Ok(list)))
    }
}

fn pops(out: &[Effect]) -> Vec<&Popout> {
    out.iter()
        .filter_map(|e| {
            if let Effect::Popout(p) = e {
                Some(p)
            } else {
                None
            }
        })
        .collect()
}
fn cards(out: &[Effect]) -> Vec<&Card> {
    out.iter()
        .filter_map(|e| {
            if let Effect::Card(c) = e {
                Some(c)
            } else {
                None
            }
        })
        .collect()
}

// NTF-002, NTF-003

#[test]
fn ntf_002_slack_pops_out_and_counts() {
    let mut t = T::new(false, on());
    t.answer(vec![]);
    t.t = 10;
    t.send(Event::NotificationsChanged);
    let out = t.answer(vec![toast(
        1,
        SLACK,
        &["Ann", "  hi \n there ", "ignored"],
        T0 + 5,
    )]);
    let p = pops(&out);
    assert_eq!(p.len(), 1);
    assert_eq!(
        (p[0].title.as_str(), p[0].text.as_deref(), p[0].ms),
        ("Ann", Some("hi there"), 5_000)
    );
    assert_eq!(t.view.counts.total.as_deref(), Some("1"));
}

#[test]
fn ntf_002_three_at_once_one_pop_out_and_no_text_shows_the_app() {
    let mut t = T::new(false, on());
    t.answer(vec![]);
    t.send(Event::NotificationsChanged);
    let out = t.answer(vec![
        toast(1, SLACK, &["A", "1"], T0 + 1),
        toast(2, SLACK, &["B", "2"], T0 + 3),
        toast(3, SLACK, &["C", "3"], T0 + 2),
    ]);
    let p = pops(&out);
    assert_eq!(p.len(), 1);
    assert_eq!(p[0].title, "B");
    assert_eq!(t.view.counts.total.as_deref(), Some("3"));
    // The same list read again: no second pop-out, count unchanged.
    t.send(Event::NotificationsChanged);
    let out = t.answer(vec![toast(1, SLACK, &["A", "1"], T0 + 1)]);
    assert!(pops(&out).is_empty());
    assert_eq!(t.view.counts.total.as_deref(), Some("3"));
    // Discord without text.
    t.send(Event::NotificationsChanged);
    let mut d = toast(9, "Discord", &[], T0 + 9);
    d.app_name = "Discord".into();
    let out = t.answer(vec![d]);
    assert_eq!(
        (pops(&out)[0].title.as_str(), pops(&out)[0].text.as_deref()),
        ("Discord", None)
    );
}

#[test]
fn ntf_002_linux_replacement_rules() {
    let mut t = T::new(true, on());
    t.send(Event::Notification(toast(0, "slack", &["A", "x"], T0)));
    t.send(Event::Notification(toast(0, "slack", &["A", "x"], T0 + 1)));
    assert_eq!(
        t.view.counts.total.as_deref(),
        Some("1"),
        "same lines replace"
    );
    t.send(Event::Notification(toast(7, "slack", &["B", "y"], T0 + 2)));
    t.send(Event::Notification(toast(7, "slack", &["B", "z"], T0 + 3)));
    assert_eq!(
        t.view.counts.total.as_deref(),
        Some("2"),
        "same non-zero id replaces"
    );
    t.send(Event::Notification(toast(
        0,
        "slack",
        &["C", "<b>w</b> &amp;"],
        T0 + 4,
    )));
    assert_eq!(t.view.counts.total.as_deref(), Some("3"));
    assert_eq!(t.view.rows[0].text, "w &");
    // At most 60 texts on Linux.
    for i in 0..70 {
        t.send(Event::Notification(toast(
            100 + i,
            "slack",
            &["D", &i.to_string()],
            T0 + 10 + i as i64,
        )));
    }
    assert_eq!(t.view.counts.total.as_deref(), Some("60"));
}

#[test]
fn ntf_002_messages_off_and_on_counts_silently() {
    let mut t = T::new(false, on());
    t.answer(vec![]);
    t.t = 100;
    let mut s = on();
    s.messages = false;
    t.send(Event::Settings(s, Origin::User));
    assert!(t.out.contains(&Effect::Want(Topic::Notifications, false)));
    t.t = 200;
    let out = t.send(Event::Settings(on(), Origin::User));
    assert!(
        out.iter()
            .any(|e| matches!(e, Effect::AskNotificationAccess(_)))
    );
    let out = t.answer(vec![toast(1, SLACK, &["A", "x"], T0 + 150)]);
    assert!(pops(&out).is_empty());
    assert_eq!(t.view.counts.total.as_deref(), Some("1"));
}

#[test]
fn ntf_003_counts_logos_and_switch() {
    let mut t = T::new(false, on());
    t.answer(vec![]);
    t.t = 10;
    t.send(Event::NotificationsChanged);
    t.answer(vec![
        toast(1, WA, &["A", "1"], T0 + 1),
        toast(2, WA, &["A", "2"], T0 + 2),
    ]);
    t.t = 20;
    t.send(Event::NotificationsChanged);
    t.answer(vec![toast(3, SLACK, &["B", "3"], T0 + 3)]);
    assert_eq!(t.view.counts.total.as_deref(), Some("3"));
    assert_eq!(
        t.view.counts.logos,
        vec![
            CountLogo::App(MessengerKey::Slack),
            CountLogo::App(MessengerKey::WhatsApp)
        ]
    );
    t.send(Event::Update {
        available: true,
        installing: false,
    });
    assert_eq!(t.view.counts.total.as_deref(), Some("4"));
    assert_eq!(
        t.view.counts.logos.last(),
        Some(&CountLogo::Update { installing: false })
    );
    t.send(Event::Update {
        available: true,
        installing: true,
    });
    assert_eq!(
        t.view.counts.logos[0],
        CountLogo::Update { installing: true }
    );
    t.send(Event::Update {
        available: false,
        installing: false,
    });
    let mut s = on();
    s.closed_notch_messages = false;
    t.send(Event::Settings(s, Origin::User));
    assert_eq!(t.view.counts, NotifyCounts::default());
    assert_eq!(t.view.rows.len(), 2);
    t.send(Event::Update {
        available: true,
        installing: false,
    });
    assert_eq!(t.view.counts.total.as_deref(), Some("1"));
}

// NTF-004, NTF-005

#[test]
fn ntf_004_open_dismiss_clear_all() {
    let mut t = T::new(false, on());
    t.answer(vec![]);
    t.send(Event::NotificationsChanged);
    t.answer(vec![
        toast(1, SLACK, &["A", "x"], T0 + 1),
        toast(2, WA, &["B", "y"], T0 + 2),
    ]);
    assert_eq!(t.view.rows[0].tooltip, "Open WhatsApp");
    let out = t.send(Event::OpenRow(MessengerKey::Slack));
    assert!(out.contains(&Effect::CloseNotch));
    let op = t.op(|e| {
        if let Effect::Activate(o, a) = e {
            (a == SLACK).then_some(*o)
        } else {
            None
        }
    });
    let out = t.send(Event::OpenFailed(op));
    let op = t.op(|e| {
        if let Effect::Open(o, a) = e {
            (a == "slack:").then_some(*o)
        } else {
            None
        }
    });
    assert!(pops(&out).is_empty());
    let out = t.send(Event::OpenFailed(op));
    assert_eq!(pops(&out)[0].title, "Can't open Slack");
    assert_eq!(t.view.rows.len(), 1);
    let out = t.send(Event::DismissRow(MessengerKey::WhatsApp));
    assert!(!out.contains(&Effect::CloseNotch));
    assert!(
        out.iter()
            .all(|e| !matches!(e, Effect::Open(..) | Effect::Activate(..)))
    );
    assert!(t.view.rows.is_empty());
    t.send(Event::NotificationsChanged);
    t.answer(vec![toast(3, SLACK, &["A", "x"], T0 + 5)]);
    t.send(Event::ClearAll);
    assert!(t.view.rows.is_empty());
    // A browser message opens its web address first.
    t.send(Event::NotificationsChanged);
    t.answer(vec![toast(
        4,
        "MSEdge",
        &["C", "z", "web.whatsapp.com"],
        T0 + 6,
    )]);
    t.send(Event::OpenRow(MessengerKey::WhatsApp));
    assert!(
        t.out
            .iter()
            .any(|e| matches!(e, Effect::Open(_, u) if u == "https://web.whatsapp.com"))
    );
}

#[test]
fn ntf_005_front_window_reads_the_app() {
    let mut t = T::new(false, on());
    t.answer(vec![]);
    t.send(Event::NotificationsChanged);
    t.answer(vec![toast(1, SLACK, &["A", "x"], T0 + 1)]);
    t.send(Event::FrontWindow {
        program: "slack.exe".into(),
        on_notch_display: false,
    });
    assert_eq!(t.view.rows.len(), 1);
    let out = t.send(Event::FrontWindow {
        program: "slack.exe".into(),
        on_notch_display: true,
    });
    assert!(t.view.rows.is_empty());
    assert!(
        out.iter()
            .any(|e| matches!(e, Effect::SaveReadMarks(m) if m.len() == 1))
    );
    // While in front, a new message is read at once.
    t.send(Event::NotificationsChanged);
    let out = t.answer(vec![toast(2, SLACK, &["A", "y"], T0 + 2)]);
    assert!(pops(&out).is_empty());
    assert!(t.view.rows.is_empty());
}

// NTF-006

fn badge(t: &mut T, n: Option<u32>, at: i64) -> Vec<Effect> {
    t.send(Event::Badges(vec![(SLACK.into(), n, Wall(at))]))
}

#[test]
fn ntf_006_badge_table() {
    let mut t = T::new(false, on());
    // First number: counts, no pop-out.
    let out = badge(&mut t, Some(2), 1);
    assert!(pops(&out).is_empty());
    assert!(t.wait(2_000).is_empty());
    assert_eq!(t.view.counts.total.as_deref(), Some("2"));
    assert_eq!(t.view.rows[0].text, "2 unread messages");
    // Rise: the wait pops out.
    badge(&mut t, Some(3), 2);
    let out = t.wait(1_600);
    assert_eq!(pops(&out)[0].text.as_deref(), Some("3 unread messages"));
    // Equal with newer at: one more.
    badge(&mut t, Some(3), 3);
    assert_eq!(t.view.counts.total.as_deref(), Some("4"));
    t.wait(1_600);
    // Same set again: no event.
    badge(&mut t, Some(3), 3);
    assert!(t.wait(2_000).is_empty());
    // Lower: no pop-out, extra gone.
    badge(&mut t, Some(1), 4);
    assert!(pops(&t.wait(2_000)).is_empty());
    assert_eq!(t.view.counts.total.as_deref(), Some("1"));
    // Symbol: nothing.
    badge(&mut t, None, 5);
    assert_eq!(t.view.counts.total.as_deref(), Some("1"));
    // Left the set: read.
    t.send(Event::Badges(vec![]));
    assert_eq!(t.view.counts.total, None);
    // Later numbers count from here.
    badge(&mut t, Some(2), 6);
    assert_eq!(t.view.counts.total.as_deref(), Some("2"));
    // Looking at the app reads it.
    t.send(Event::FrontWindow {
        program: "slack".into(),
        on_notch_display: true,
    });
    assert_eq!(t.view.counts.total, None);
}

#[test]
fn ntf_006_toast_before_badge_one_pop_out() {
    let mut t = T::new(false, on());
    t.answer(vec![]);
    badge(&mut t, Some(1), 1);
    t.t = 5_000;
    t.send(Event::NotificationsChanged);
    let out = t.answer(vec![toast(1, SLACK, &["A", "x"], T0 + 4_900)]);
    assert_eq!(pops(&out).len(), 1);
    t.t += 1_000;
    badge(&mut t, Some(2), 2);
    assert!(pops(&t.wait(3_000)).is_empty());
    assert_eq!(t.view.counts.total.as_deref(), Some("2"));
}

#[test]
fn ntf_006_kept_badge_applies_when_messages_come_on() {
    let mut s = on();
    s.messages = false;
    let mut t = T::new(false, s);
    badge(&mut t, Some(4), 1);
    assert_eq!(t.view.counts.total, None);
    t.send(Event::Settings(on(), Origin::User));
    assert_eq!(t.view.counts.total.as_deref(), Some("4"));
    assert!(pops(&t.wait(2_000)).is_empty());
    t.send(Event::BadgeCounts(false));
    assert_eq!(t.view.counts.total, None);
}

// NTF-007

#[test]
fn ntf_007_old_toasts_count_silently_and_read_marks_keep_them_away() {
    let mut t = T::new(false, on());
    t.t = 1_000;
    let old = vec![
        toast(1, SLACK, &["A", "1"], T0 - 3),
        toast(2, SLACK, &["A", "2"], T0 - 2),
        toast(3, SLACK, &["A", "3"], T0 - 1),
    ];
    let out = t.answer(old.clone());
    assert!(pops(&out).is_empty());
    assert_eq!(t.view.counts.total.as_deref(), Some("3"));
    t.send(Event::DismissRow(MessengerKey::Slack));
    let marks = t
        .out
        .iter()
        .rev()
        .find_map(|e| {
            if let Effect::SaveReadMarks(m) = e {
                Some(m.clone())
            } else {
                None
            }
        })
        .unwrap();
    assert_eq!(marks.len(), 3);
    // Restart with the read marks: nothing comes back.
    let mut s = on();
    s.read_marks = marks;
    let mut t = T::new(false, s);
    t.answer(old);
    assert_eq!(t.view.counts.total, None);
}

// NTF-008, NTF-009

#[test]
fn ntf_008_access_refused_muted_and_sync() {
    let mut t = T::new(false, on());
    let out = t.send(Event::Holm3Loaded(None));
    assert!(
        out.iter()
            .any(|e| matches!(e, Effect::AskNotificationAccess(_)))
    );
    t.answer(vec![toast(1, SLACK, &["A", "x"], T0)]);
    assert_eq!(t.view.counts.total.as_deref(), Some("1"));
    badge(&mut t, Some(1), 1);
    t.send(Event::NotificationsChanged);
    let op = t.read_op();
    t.send(Event::Notifications(op, Err(ReadError::AccessRefused)));
    assert_eq!(
        t.view.rows[0].text, "1 unread message",
        "texts gone, badge stays"
    );
    assert_eq!(
        t.out
            .iter()
            .rev()
            .find_map(|e| if let Effect::MessagesMenu(m) = e {
                m.hint.clone()
            } else {
                None
            })
            .unwrap()
            .text,
        "Allow notification access…"
    );
    // Muted Discord counts nothing.
    let mut s = on();
    s.muted = vec![MessengerKey::Discord];
    t.send(Event::Settings(s.clone(), Origin::Synced));
    t.send(Event::NotificationsChanged);
    t.answer(vec![toast(5, "discord", &["D", "x"], T0 + 1)]);
    assert!(t.view.rows.iter().all(|r| r.app != MessengerKey::Discord));
    // A synced switch never asks or opens a page.
    s.all_notifications = true;
    let out = t.send(Event::Settings(s.clone(), Origin::Synced));
    assert!(
        out.iter()
            .all(|e| !matches!(e, Effect::AskNotificationAccess(_) | Effect::Open(..)))
    );
    // Messages off clears at once.
    s.messages = false;
    t.send(Event::Settings(s, Origin::Synced));
    assert!(t.view.rows.is_empty());
}

#[test]
fn ntf_008_synced_all_notifications_waits_for_a_click() {
    let mut s = on();
    s.messages = false;
    let mut t = T::new(false, s.clone());
    t.send(Event::Holm3Loaded(None));
    s.all_notifications = true;
    let out = t.send(Event::Settings(s.clone(), Origin::Synced));
    assert!(
        out.iter()
            .all(|e| !matches!(e, Effect::AskNotificationAccess(_)))
    );
    let op = t.read_op();
    let out = t.send(Event::Notifications(op, Err(ReadError::AccessRefused)));
    assert!(out.contains(&Effect::SaveAnswer(false)) && out.contains(&Effect::NeedsClick(true)));
    // After a restart the stored wait comes back and nothing is asked.
    let mut t = T::new(false, s.clone());
    let out = t.send(Event::Holm3Loaded(Some(false)));
    assert!(out.contains(&Effect::NeedsClick(true)));
    assert!(
        out.iter()
            .all(|e| !matches!(e, Effect::AskNotificationAccess(_)))
    );
    // The click: a user change asks and ends the wait.
    let mut off = s.clone();
    off.all_notifications = false;
    t.send(Event::Settings(off, Origin::User));
    let out = t.send(Event::Settings(s, Origin::User));
    assert!(
        out.iter()
            .any(|e| matches!(e, Effect::AskNotificationAccess(_)))
    );
}

#[test]
fn ntf_008_linux_hint_and_texts_kept() {
    let mut t = T::new(true, on());
    t.send(Event::Notification(toast(0, "slack", &["A", "x"], T0)));
    t.send(Event::NotifyAccess(false));
    assert_eq!(t.view.rows.len(), 1);
    let m = t.out.iter().rev().find_map(|e| {
        if let Effect::MessagesMenu(m) = e {
            Some(m.clone())
        } else {
            None
        }
    });
    assert!(!m.unwrap().hint.unwrap().clickable);
    t.send(Event::NotifyAccess(true));
    t.send(Event::Notification(toast(0, "slack", &["B", "y"], T0 + 1)));
    assert_eq!(t.view.rows[0].count, "2");
    assert!(
        t.out
            .iter()
            .all(|e| !matches!(e, Effect::RefreshNotifications(_)))
    );
}

#[test]
fn ntf_009_other_apps_pop_out_without_count() {
    let mut s = on();
    s.all_notifications = true;
    let mut t = T::new(false, s.clone());
    t.answer(vec![]);
    t.send(Event::NotificationsChanged);
    let out = t.answer(vec![toast(
        1,
        "Microsoft.Calendar",
        &["Meeting", "10:00", "Room 4"],
        T0 + 1,
    )]);
    let op = out
        .iter()
        .find_map(|e| {
            if let Effect::AppLogo(o, _) = e {
                Some(*o)
            } else {
                None
            }
        })
        .unwrap();
    let out = t.send(Event::Logo(op, None));
    let p = pops(&out)[0];
    assert_eq!(
        (p.kind, p.text.as_deref(), p.logo.clone()),
        (
            PopKind::OtherApp,
            Some("10:00 · Room 4"),
            Some(Logo::ChatSign)
        )
    );
    assert_eq!(t.view.counts.total, None);
    t.send(Event::NotificationsChanged);
    let out = t.answer(vec![toast(2, "Spotify.exe", &["Song", "x"], T0 + 2)]);
    assert!(!out.iter().any(|e| matches!(e, Effect::AppLogo(..))));
    // A local switch that is refused opens the page; a synced one does not.
    s.all_notifications = false;
    t.send(Event::Settings(s.clone(), Origin::User));
    s.all_notifications = true;
    t.send(Event::Settings(s, Origin::User));
    let op = t.op(|e| {
        if let Effect::AskNotificationAccess(o) = e {
            Some(*o)
        } else {
            None
        }
    });
    let out = t.send(Event::NotificationAccess(op, false));
    assert!(
        out.iter()
            .any(|e| matches!(e, Effect::Open(_, p) if p == "ms-settings:privacy-notifications"))
    );
}

// NTF-012, NTF-013

fn facts(size: u64, modified: i64) -> Option<FileFacts> {
    Some(FileFacts {
        size,
        modified: Wall(modified),
        head: Some(b"hello".to_vec()),
        link: false,
        folder: false,
    })
}

fn facts_op(t: &T) -> OpId {
    t.op(|e| {
        if let Effect::ReadFileFacts(o, _) = e {
            Some(*o)
        } else {
            None
        }
    })
}

#[test]
fn ntf_012_chrome_download_to_the_end() {
    let mut t = T::new(false, on());
    assert!(t.out.contains(&Effect::WatchFolder(true)));
    t.send(Event::FolderListing(vec!["/d/old.part".into()]));
    t.send(Event::FileAppeared("/d/old.part".into()));
    assert_eq!(t.view.download, None, "leftover");
    t.send(Event::FileAppeared("/d/Unconfirmed 123.crdownload".into()));
    assert_eq!(t.view.download.as_ref().unwrap().name, "Downloading…");
    t.send(Event::FileFacts(facts_op(&t), vec![facts(1_000_000, T0)]));
    t.send(Event::FileRenamed(
        "/d/Unconfirmed 123.crdownload".into(),
        "/d/video.mp4.crdownload".into(),
    ));
    assert_eq!(t.view.download.as_ref().unwrap().name, "video.mp4");
    t.wait(500);
    t.send(Event::FileFacts(
        facts_op(&t),
        vec![facts(1_000_000 + 1_572_864, T0)],
    ));
    assert_eq!(t.view.download.as_ref().unwrap().info, "2.5 MB · 3 MB/s");
    t.wait(500);
    t.send(Event::FileFacts(facts_op(&t), vec![facts(2_572_864, T0)]));
    let info = t.view.download.as_ref().unwrap().info.clone();
    assert_eq!(info, "2.5 MB · 1.8 MB/s", "smoothed 60/40");
    t.send(Event::FileRenamed(
        "/d/video.mp4.crdownload".into(),
        "/d/video.mp4".into(),
    ));
    assert_eq!(t.view.download, None);
    t.send(Event::FileFacts(facts_op(&t), vec![facts(2_572_864, T0)]));
    let c = cards(&t.out)[0].clone();
    assert_eq!(
        (c.title.as_str(), c.text.as_deref(), c.ms),
        ("Downloaded", Some("video.mp4 · 2.5 MB"), Some(6_000))
    );
    assert_eq!(
        c.buttons.iter().map(|b| b.id).collect::<Vec<_>>(),
        vec![1, 2]
    );
    let out = t.send(Event::CardAnswered(CardKind::DownloadDone, c.id, 1));
    assert!(matches!(&out[0], Effect::Open(_, p) if p == "/d/video.mp4"));
    // The disk is checked 10 s later.
    assert!(
        t.wait(10_000)
            .iter()
            .any(|e| matches!(e, Effect::ReadSystemDisk(_)))
    );
}

#[test]
fn ntf_013_firefox_copy_cancel_and_risky() {
    let mut t = T::new(true, on());
    t.send(Event::FolderListing(vec![]));
    // Copying browser: the temporary file is deleted, the final file exists.
    t.t = 10_000;
    t.send(Event::FileAppeared("/d/setup.exe.part".into()));
    t.send(Event::FileDeleted("/d/setup.exe.part".into()));
    t.wait(1_000);
    let op = t.op(|e| {
        if let Effect::ReadFileFacts(o, p) = e {
            (p == &vec!["/d/setup.exe".to_string()]).then_some(*o)
        } else {
            None
        }
    });
    t.send(Event::FileFacts(op, vec![facts(10, T0 + 9_000)]));
    let c = cards(&t.out)[0].clone();
    assert_eq!(
        c.buttons
            .iter()
            .map(|b| b.label.as_str())
            .collect::<Vec<_>>(),
        vec!["Show", "OK"]
    );
    // Cancelled: the final file is too old.
    t.send(Event::FileAppeared("/d/a.pdf.part".into()));
    t.send(Event::FileDeleted("/d/a.pdf.part".into()));
    t.wait(1_000);
    let n = cards(&t.out).len();
    t.send(Event::FileFacts(facts_op(&t), vec![facts(10, T0)]));
    assert_eq!(cards(&t.out).len(), n);
    // A new listing after a worker restart ends a vanished download.
    t.send(Event::FileAppeared("/d/b.zip.part".into()));
    t.send(Event::FolderListing(vec![]));
    assert_eq!(t.view.download, None);
    // A late folder: files come as FileAppeared and count.
    t.send(Event::FileAppeared("/d/c.zip.part".into()));
    assert_eq!(t.view.download.as_ref().unwrap().name, "c.zip");
}

// NTF-014 to NTF-016

fn rec(name: &str, key: &str) -> Recorder {
    Recorder {
        name: name.into(),
        key: key.into(),
        since: None,
    }
}

#[test]
fn ntf_014_to_016_privacy() {
    let mut t = T::new(false, on());
    t.send(Event::MicMuteCap(true));
    t.send(Event::MicMuted(Some(false)));
    t.send(Event::Recording(vec![rec("Zoom", "zoom")]));
    assert!(pops(&t.wait(400)).is_empty(), "first report notes nothing");
    t.send(Event::Camera(vec![]));
    t.send(Event::Recording(vec![rec("Zoom", "zoom"), rec("", "")]));
    t.send(Event::Camera(vec![rec("Teams", "teams")]));
    let out = t.wait(300);
    assert_eq!(pops(&out).len(), 1);
    assert_eq!(pops(&out)[0].title, "Teams is using the camera");
    let row = &t.view.privacy[0];
    assert_eq!(
        (row.names.as_str(), row.detail.as_str()),
        ("Zoom, An app", "· microphone · just now")
    );
    assert_eq!(row.mute.as_ref().unwrap().label, "Mute");
    t.wait(12 * 60_000);
    assert_eq!(t.view.privacy[0].detail, "· microphone · for 12 min");
    let out = t.send(Event::ToggleMic);
    assert!(out.iter().any(|e| matches!(e, Effect::MuteMic(_, true))));
    t.send(Event::MicMuted(Some(true)));
    assert_eq!(t.view.privacy[0].mute.as_ref().unwrap().label, "Unmute");
    // A call app's microphone gives no line and no row; an unnamed app is "An app".
    t.send(Event::CallApp(Some("skype".into())));
    t.send(Event::Recording(vec![rec("Skype", "skype")]));
    assert!(pops(&t.wait(400)).is_empty());
    t.send(Event::Recording(vec![rec("Skype", "skype"), rec("", "")]));
    assert_eq!(
        pops(&t.wait(400))[0].title,
        "An app is using the microphone"
    );
    t.send(Event::MicMuted(None));
    assert!(t.view.privacy.iter().all(|r| r.mute.is_none()));
}

// NTF-017, NTF-018

#[test]
fn ntf_017_caps_lock_lines() {
    let mut t = T::new(false, on());
    assert!(t.out.contains(&Effect::Want(Topic::CapsLock, true)));
    assert!(pops(&t.out).is_empty());
    let a = t.send(Event::CapsLock(true));
    let b = t.send(Event::CapsLock(false));
    assert_eq!(
        (pops(&a)[0].title.as_str(), pops(&a)[0].ms),
        ("Caps Lock on", 2_000)
    );
    assert_eq!(pops(&b)[0].value, Some(("abc".into(), Colour::Dim)));
}

#[test]
fn ntf_018_internet_table() {
    let mut t = T::new(false, on());
    t.send(Event::Online(Verdict::Offline));
    assert!(pops(&t.wait(3_000)).is_empty(), "start offline is silent");
    t.send(Event::Online(Verdict::Online));
    assert!(pops(&t.out).is_empty());
    // A 1 s outage says nothing.
    t.send(Event::Online(Verdict::Offline));
    t.wait(1_000);
    t.send(Event::Online(Verdict::Online));
    assert!(pops(&t.wait(3_000)).is_empty());
    // A 3 min outage.
    t.send(Event::Online(Verdict::Offline));
    t.send(Event::Online(Verdict::Unknown));
    assert_eq!(pops(&t.wait(2_000))[0].title, "No internet");
    t.wait(178_000);
    let out = t.send(Event::Online(Verdict::Online));
    assert_eq!(pops(&out)[0].text.as_deref(), Some("after 3 min"));
    // Sleep: nothing is said, also when the grace timer fires late.
    t.send(Event::Online(Verdict::Offline));
    t.sys(SystemEvent::Suspending);
    assert!(pops(&t.wait(2_000)).is_empty());
    t.sys(SystemEvent::Resumed { slept: false });
    t.wait(45_000);
    let out = t.send(Event::Online(Verdict::Online));
    assert!(pops(&out).is_empty());
}

#[test]
fn ntf_018_late_grace_says_nothing() {
    let mut t = T::new(false, on());
    t.send(Event::Online(Verdict::Online));
    t.send(Event::Online(Verdict::Offline));
    // The program slept past the grace without a Suspending: the timer fires 30 s late.
    t.t += 30_000;
    let out = t.wait(1);
    assert!(pops(&out).is_empty());
}

// NTF-019

fn wg() -> Adapter {
    Adapter {
        name: "wg0".into(),
        description: "WireGuard Tunnel".into(),
        ..Adapter::default()
    }
}

#[test]
fn ntf_019_vpn_lines_and_lock() {
    let mut t = T::new(false, on());
    t.send(Event::Adapters(vec![wg()]));
    assert!(
        pops(&t.wait(600)).is_empty(),
        "first value sets the lock only"
    );
    assert_eq!(t.view.vpn.as_deref(), Some("VPN connected: WireGuard"));
    t.send(Event::Adapters(vec![]));
    assert_eq!(pops(&t.wait(600))[0].title, "VPN disconnected");
    t.send(Event::Adapters(vec![wg()]));
    let out = t.wait(600);
    assert_eq!(pops(&out)[0].value, Some(("WireGuard".into(), Colour::Ink)));
    // Switched on with a VPN up and the topic already wanted: lock at once, no line.
    let mut s = on();
    s.vpn = false;
    t.send(Event::Settings(s, Origin::User));
    assert_eq!(t.view.vpn, None);
    let out = t.send(Event::Settings(on(), Origin::User));
    assert!(pops(&out).is_empty());
    assert_eq!(t.view.vpn.as_deref(), Some("VPN connected: WireGuard"));
}

// NTF-020, NTF-021

fn stick(at_start: bool) -> Drive {
    Drive {
        id: "E:\\".into(),
        label: "STICK".into(),
        free: Some(12 << 30),
        total: Some(32_000_000_000),
        at_start,
    }
}

#[test]
fn ntf_020_021_usb_and_eject() {
    let mut t = T::new(false, on());
    t.send(Event::EjectCap(true));
    t.send(Event::DriveArrived(stick(true)));
    assert!(cards(&t.out).is_empty());
    t.send(Event::DriveArrived(stick(false)));
    let c = cards(&t.out)[0].clone();
    assert_eq!(
        (c.title.as_str(), c.text.as_deref()),
        ("STICK (E:)", Some("29.8 GB · 12 GB free"))
    );
    assert_eq!(t.view.drives[0].name, "STICK (E:)");
    // Eject, then gone: "Safe to remove" stays.
    t.send(Event::CardAnswered(CardKind::Usb, c.id, 2));
    let op = t.op(|e| {
        if let Effect::Eject(o, _) = e {
            Some(*o)
        } else {
            None
        }
    });
    t.send(Event::Ejected(op, Ok(())));
    let out = t.send(Event::DriveGone("E:\\".into()));
    assert!(out.iter().all(|e| !matches!(e, Effect::CardDone(..))));
    assert_eq!(cards(&t.out).last().unwrap().title, "Safe to remove");
    // Gone before the answer.
    t.send(Event::DriveArrived(stick(false)));
    t.send(Event::EjectDrive("E:\\".into()));
    let op = t.op(|e| {
        if let Effect::Eject(o, _) = e {
            Some(*o)
        } else {
            None
        }
    });
    t.send(Event::DriveGone("E:\\".into()));
    t.send(Event::Ejected(op, Ok(())));
    assert_eq!(cards(&t.out).last().unwrap().title, "Safe to remove");
    // Failure.
    t.send(Event::DriveArrived(stick(false)));
    t.send(Event::EjectDrive("E:\\".into()));
    let op = t.op(|e| {
        if let Effect::Eject(o, _) = e {
            Some(*o)
        } else {
            None
        }
    });
    t.send(Event::Ejected(op, Err("A program is using it".into())));
    let c = (*cards(&t.out).last().unwrap()).clone();
    assert_eq!(
        (c.title.as_str(), c.icon.1),
        ("Can't eject STICK (E:)", Colour::Red)
    );
    // Linux: no drive letter.
    let mut l = T::new(true, on());
    l.send(Event::DriveArrived(Drive {
        id: "/media/u/S".into(),
        label: "".into(),
        free: None,
        total: None,
        at_start: false,
    }));
    assert_eq!(
        (
            l.view.drives[0].name.as_str(),
            l.view.drives[0].info.as_str()
        ),
        ("USB drive", "Removable drive")
    );
}

// NTF-022

#[test]
fn ntf_022_disk_warning() {
    const G: u64 = 1 << 30;
    let mut t = T::new(false, on());
    let out = t.wait(10_000);
    assert!(out.iter().any(|e| matches!(e, Effect::ReadSystemDisk(_))));
    let op = t.op(|e| {
        if let Effect::ReadSystemDisk(o) = e {
            Some(*o)
        } else {
            None
        }
    });
    t.send(Event::SystemDisk(op, Some((13 * G, 500 * G))));
    assert_eq!(cards(&t.out)[0].text.as_deref(), Some("13 GB free · 2 %"));
    // Not shown yet: it comes again at the next check.
    t.wait(3_600_000);
    let op = t.op(|e| {
        if let Effect::ReadSystemDisk(o) = e {
            Some(*o)
        } else {
            None
        }
    });
    t.send(Event::SystemDisk(op, Some((13 * G, 500 * G))));
    assert_eq!(cards(&t.out).len(), 2);
    let out = t.send(Event::CardShown(CardKind::DiskWarning, 0));
    assert!(out.contains(&Effect::SaveDiskWarned(true)));
    t.wait(3_600_000);
    let op = t.op(|e| {
        if let Effect::ReadSystemDisk(o) = e {
            Some(*o)
        } else {
            None
        }
    });
    t.send(Event::SystemDisk(op, Some((13 * G, 500 * G))));
    assert_eq!(cards(&t.out).len(), 2);
    // 13 % and 12 GiB free: recovered.
    t.wait(3_600_000);
    let op = t.op(|e| {
        if let Effect::ReadSystemDisk(o) = e {
            Some(*o)
        } else {
            None
        }
    });
    let out = t.send(Event::SystemDisk(op, Some((13 * G, 100 * G))));
    assert!(
        out.contains(&Effect::SaveDiskWarned(false))
            && out.contains(&Effect::CardDone(CardKind::DiskWarning, 0))
    );
}

// NTF-025, NTF-026, HUB-022

#[test]
fn ntf_025_network_rows_and_copy() {
    let mut t = T::new(true, on());
    t.send(Event::PageShown);
    assert!(t.view.network.as_ref().unwrap().rows.is_empty());
    let op = t.op(|e| {
        if let Effect::ReadLink(o) = e {
            Some(*o)
        } else {
            None
        }
    });
    let link = LinkInfo {
        wifi: true,
        name: Some(NetName::Known("Home".into())),
        bars: Some(4),
        link_bps: Some(1_000_000_000),
        addresses: vec![
            ("127.0.0.1".parse().unwrap(), false),
            ("192.168.1.5".parse().unwrap(), false),
            ("fe80::1".parse().unwrap(), false),
            ("2001:db8::7".parse().unwrap(), true),
        ],
        gateways: vec!["192.168.1.1".into(), "fe80::1".into()],
        mac: Some([0xA4, 0x5E, 0x60, 0x12, 0xAB, 0xCD]),
        ..LinkInfo::default()
    };
    t.send(Event::Link(op, Some(link)));
    let rows: Vec<(String, String)> = t
        .view
        .network
        .as_ref()
        .unwrap()
        .rows
        .iter()
        .map(|r| (r.label.clone(), r.value.clone()))
        .collect();
    assert_eq!(
        rows,
        [
            ("Connection", "Wi-Fi"),
            ("Network", "Home"),
            ("Signal", "4 of 5 bars"),
            ("Link speed", "1 Gbps"),
            ("IPv4 address", "192.168.1.5"),
            ("IPv6 address", "2001:db8::7"),
            ("Gateway", "192.168.1.1, fe80::1"),
            ("MAC address", "A4-5E-60-12-AB-CD"),
        ]
        .map(|(a, b)| (a.to_string(), b.to_string()))
    );
    t.send(Event::CopyNetValue(NetRow::Ipv4));
    let op = t.op(|e| {
        if let Effect::WriteClipboard(o, v) = e {
            (v == "192.168.1.5").then_some(*o)
        } else {
            None
        }
    });
    t.send(Event::ClipboardWritten(op, false));
    assert!(
        t.view
            .network
            .as_ref()
            .unwrap()
            .rows
            .iter()
            .all(|r| !r.copied),
        "copy fails silently"
    );
    t.send(Event::CopyNetValue(NetRow::Ipv4));
    let op = t.op(|e| {
        if let Effect::WriteClipboard(o, _) = e {
            Some(*o)
        } else {
            None
        }
    });
    t.send(Event::ClipboardWritten(op, true));
    assert_eq!(t.view.network.as_ref().unwrap().rows[4].label, "Copied");
    t.wait(1_500);
    assert_eq!(
        t.view.network.as_ref().unwrap().rows[4].label,
        "IPv4 address"
    );
    // Adapters change while open: read again; no network.
    t.send(Event::Adapters(vec![]));
    let op = t.op(|e| {
        if let Effect::ReadLink(o) = e {
            Some(*o)
        } else {
            None
        }
    });
    t.send(Event::Link(op, None));
    assert_eq!(
        t.view.network.as_ref().unwrap().empty_text.as_deref(),
        Some("Not connected to a network.")
    );
}

#[test]
fn ntf_026_speed_test_states() {
    let mut t = T::new(false, on());
    t.send(Event::PageShown);
    assert_eq!(
        t.view.network.as_ref().unwrap().speed.button,
        SpeedButton::Start
    );
    t.send(Event::SpeedStart);
    let op = t.op(|e| {
        if let Effect::SpeedTest(o) = e {
            Some(*o)
        } else {
            None
        }
    });
    t.send(Event::SpeedStart);
    assert_eq!(
        t.out
            .iter()
            .filter(|e| matches!(e, Effect::SpeedTest(_)))
            .count(),
        1
    );
    let live = SpeedValues {
        ping: Some(8.26),
        down: Some(95_400_000.0),
        ..SpeedValues::default()
    };
    t.send(Event::SpeedProgress(op, SpeedPhase::Download, live));
    let s = t.view.network.as_ref().unwrap().speed.clone();
    assert_eq!(
        (s.big.as_str(), s.ping.as_str(), s.lines[0].as_str()),
        ("95.4", "8.3 ms", "Measuring download…")
    );
    let done = SpeedValues {
        ping: Some(12.0),
        down: Some(250_000_000.0),
        up: Some(9_871_000.0),
        ip: Some("203.0.113.9".into()),
        colo: Some("ZRH".into()),
    };
    t.send(Event::SpeedDone(op, Some(done)));
    let s = t.view.network.as_ref().unwrap().speed.clone();
    assert_eq!(
        (s.big.as_str(), s.big_label.as_str(), s.up.as_str()),
        ("250", "Download", "9.87")
    );
    assert_eq!(s.lines[0], "Via Cloudflare (ZRH) · public IP 203.0.113.9");
    assert_eq!(s.button, SpeedButton::Again);
    // Stop and leaving the page cancel.
    t.send(Event::SpeedStart);
    let op = t.op(|e| {
        if let Effect::SpeedTest(o) = e {
            Some(*o)
        } else {
            None
        }
    });
    let out = t.sys_effects(Event::SpeedStop);
    assert!(out.contains(&E::System(SystemEffect::Cancel(op))));
    assert_eq!(t.view.network.as_ref().unwrap().speed.lines[0], "Stopped.");
    assert_eq!(t.view.network.as_ref().unwrap().speed.down, "250");
    t.send(Event::SpeedStart);
    let op = t.op(|e| {
        if let Effect::SpeedTest(o) = e {
            Some(*o)
        } else {
            None
        }
    });
    let out = t.sys_effects(Event::PageLeft);
    assert!(out.contains(&E::System(SystemEffect::Cancel(op))));
    // A late answer changes nothing.
    t.send(Event::PageShown);
    t.send(Event::SpeedDone(op, None));
    assert_eq!(t.core.late_answers(), 1);
}

impl T {
    fn sys_effects(&mut self, e: Event) -> Vec<E> {
        let n = self.now();
        let r = self.core.handle(Ev::Notify(e), n, SEED);
        self.take(r.clone());
        r
    }
}

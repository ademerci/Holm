//! Event-list tests of `chat.md` *Tests* that the core handler owns. Fake clock, fake disk, fake relay; the keys
//! are the public P-256 points 1G to 4G (no secret).

use super::*;
use crate::common::{Now, Ops, Out};
use crate::facts::AreaId;
use crate::scheduler::Time;
use holm_base::msg::{Seed, Wall};
use std::collections::BTreeMap;

const K: [&str; 4] = [
    "MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAEaxfR8uEsQkf4vOblY6RA8ncDfYEt6zOg9KE5RdiYwpZP40Li_hp_m47n60p8D54WK84zV2sxXs7LtkBoN79R9Q",
    "MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAEfPJ7GI0DT36KUjgDBLUaw8CJaeJ38hs1pgtI_EdmmXgHd1UQ247QQCk9msafdDDbun2t5jzpgimeBLedInhz0Q",
    "MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAEXsvk0aYzCkTI9--VHUvxZebGtyHvramF-0FmG8bn_WyHNGQMSZj_fjdLBs4aZKLs2CqwNjhPuD2aebEnon1QMg",
    "MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAE4lNKNTLQj7ugLd5lnuYr0AMf4tt4VZbvUJMCRGsDCFLg8VdaTGM8xxnf7l_ahi12TvyWw_MO4AVcQsI_GE7Yxg",
];
const ME: usize = 0;
const BEN: usize = 1;
const CAT: usize = 2;
const EVE: usize = 3;

#[derive(Clone, Copy, PartialEq)]
enum Net {
    Accept,
    Silent,
}

struct H {
    s: State,
    ops: Ops,
    now: Now,
    timers: BTreeMap<TimerKey, u64>,
    log: Vec<Effect>,
    net: Net,
    ticket: u64,
    seed: u8,
}

fn friend(i: usize, name: &str) -> Friend {
    Friend {
        key: K[i].into(),
        name: name.into(),
        inbox: format!("inbox-{i}"),
        server: None,
        trusted: true,
        bad_inbox: false,
        online: true,
    }
}

fn snapshot() -> Snapshot {
    Snapshot {
        friends: vec![friend(BEN, "Ben"), friend(CAT, "Cat")],
        blocked: Vec::new(),
        own_name: "Me".into(),
        own_key: K[ME].into(),
        own_inbox: "inbox-0".into(),
        own_server: None,
        device: None,
        copies: false,
    }
}

fn last_save<T: Clone>(h: &H, f: impl Fn(&Effect) -> Option<T>) -> T {
    h.log.iter().rev().find_map(f).expect("saved")
}

impl H {
    fn new() -> H {
        H {
            s: State::default(),
            ops: Ops::default(),
            now: Now {
                mono: Mono(10_000_000),
                wall: Wall(1_800_000_000_000),
            },
            timers: BTreeMap::new(),
            log: Vec::new(),
            net: Net::Accept,
            ticket: 0,
            seed: 1,
        }
    }
    /// Loaded with an empty history, friends Ben and Cat, Beam and pop-outs on.
    fn ready() -> H {
        H::with(None, Holm3::default())
    }
    fn with(chats: Option<Chats>, h3: Holm3) -> H {
        let mut h = H::new();
        h.settings();
        h.ev(Event::FriendsChanged(Box::new(snapshot())));
        h.ev(Event::Loaded {
            chats: chats.map(Box::new),
            not_understood: 0,
            holm3: Box::new(h3),
        });
        h.settle();
        h.log.clear();
        h
    }
    fn settings(&mut self) {
        self.ev(Event::Settings {
            beam: true,
            popups: true,
            quick: Vec::new(),
            recent_gifs: Vec::new(),
            gif_key: None,
        });
    }
    fn secs(&self) -> i64 {
        self.now.wall.0 / 1000
    }
    fn run(&mut self, i: Input<'_, Event, TimerKey>) -> Vec<Effect> {
        self.seed = self.seed.wrapping_add(1);
        let mut seed = [0u8; 32];
        seed[0] = self.seed;
        seed[17] = self.seed.wrapping_mul(7);
        let mut ctx = Ctx::new(AreaId::Chat, self.now, Seed(seed), &mut self.ops);
        self.s.handle(&mut ctx, i);
        let (e, t, _) = ctx.into_parts();
        for (k, d) in t {
            match d {
                Some(Due::Once {
                    at: Time::Mono(m), ..
                }) => {
                    self.timers.insert(k, m.0);
                }
                _ => {
                    self.timers.remove(&k);
                }
            }
        }
        let out: Vec<Effect> = e
            .into_iter()
            .filter_map(|x| match x {
                Out::Own(x) => Some(x),
                Out::System(_) => None,
            })
            .collect();
        self.log.extend(out.clone());
        out
    }
    fn ev(&mut self, e: Event) -> Vec<Effect> {
        self.run(Input::Own(e))
    }
    fn ui(&mut self, i: Intent) -> Vec<Effect> {
        self.ev(Event::Ui(i))
    }
    /// Answers every save with `Written` and, with `Net::Accept`, every post with `Posted`.
    fn settle(&mut self) {
        let mut seen = 0;
        for _ in 0..500 {
            if seen >= self.log.len() {
                break;
            }
            let new: Vec<Effect> = self.log[seen..].to_vec();
            seen = self.log.len();
            let mut posted = BTreeSet::new();
            for e in new {
                match e {
                    Effect::SaveChats(_) => {
                        self.ev(Event::Written(File::Chats));
                    }
                    Effect::SaveHolm3(_) => {
                        self.ev(Event::Written(File::Holm3));
                    }
                    Effect::SaveTogether(..) => {
                        self.ev(Event::Written(File::Holm3));
                        self.ev(Event::Written(File::Chats));
                    }
                    Effect::Post { op, .. } if self.net == Net::Accept && posted.insert(op) => {
                        self.ev(Event::Posted { op });
                    }
                    _ => {}
                }
            }
        }
    }
    /// Moves the clock and fires the timers that fall due, in order.
    fn tick(&mut self, secs: i64) {
        let end = self.now.mono.0 + secs as u64 * 1000;
        loop {
            let next = self
                .timers
                .iter()
                .filter(|(_, at)| **at <= end)
                .min_by_key(|(_, at)| **at)
                .map(|(k, at)| (*k, *at));
            let Some((k, at)) = next else { break };
            self.timers.remove(&k);
            let d = at.saturating_sub(self.now.mono.0);
            self.now.mono = Mono(self.now.mono.0 + d);
            self.now.wall = Wall(self.now.wall.0 + d as i64);
            self.run(Input::Timer(k));
            self.settle();
        }
        let d = end - self.now.mono.0;
        self.now.mono = Mono(end);
        self.now.wall = Wall(self.now.wall.0 + d as i64);
    }
    fn posts(&self) -> Vec<(OpId, String, Note)> {
        self.log
            .iter()
            .filter_map(|e| match e {
                Effect::Post { op, to, note, .. } => Some((*op, to.clone(), (**note).clone())),
                _ => None,
            })
            .collect()
    }
    fn chat(&self, key: &str) -> Vec<Message> {
        self.s.book.conversation(key).cloned().unwrap_or_default()
    }
    fn state_of(&self, key: &str, id: &str) -> Own {
        let m = self
            .chat(key)
            .into_iter()
            .find(|m| m.id == id)
            .expect("message");
        self.s.own_state(key, &m)
    }
    fn send(&mut self, to: usize, text: &str) {
        self.ui(Intent::Send {
            chat: K[to].into(),
            text: text.into(),
        });
    }
    fn note(&mut self, from: usize, kind: Kind, f: impl FnOnce(&mut Body)) -> u64 {
        self.note_as(from, kind, false, f)
    }
    fn note_as(&mut self, from: usize, kind: Kind, waited: bool, f: impl FnOnce(&mut Body)) -> u64 {
        self.ticket += 1;
        let mut body = Body {
            kind,
            name: "Someone".into(),
            time: self.secs(),
            ..Body::default()
        };
        f(&mut body);
        let n = NoteIn {
            sender: K[from].into(),
            kind,
            body,
            waited,
            ticket: self.ticket,
            relay_age: if waited { 120 } else { 1 },
            arrival: self.secs(),
        };
        self.ev(Event::Note(Box::new(n)));
        self.ticket
    }
    fn chat_note(&mut self, from: usize, id: &str, text: &str) -> u64 {
        self.note(from, Kind::Chat, |b| {
            b.id = Some(id.into());
            b.text = Some(text.into());
        })
    }
    fn answers(&self, ticket: u64) -> Vec<&Effect> {
        self.log
            .iter()
            .filter(|e| matches!(e, Effect::Done(t) | Effect::Drop(t) | Effect::Hold(t) if *t == ticket))
            .collect()
    }
    fn new_group(&mut self, name: &str, members: &[usize]) -> String {
        self.ui(Intent::NewGroup {
            name: name.into(),
            members: members.iter().map(|i| K[*i].to_owned()).collect(),
        });
        self.s.book.0.groups.last().expect("group").id.clone()
    }
    fn view(&self) -> View {
        self.s.last_view.clone().expect("view")
    }
}

fn id(n: u32) -> String {
    format!("{n:032x}")
}

fn member(i: usize, name: &str) -> holm_wire::group::Member {
    holm_wire::group::Member {
        key: K[i].into(),
        name: name.into(),
        inbox: format!("inbox-{i}"),
        server: None,
    }
}

fn trip(members: Vec<holm_wire::group::Member>, v: i64) -> GroupList {
    GroupList {
        id: id(99),
        name: "Trip".into(),
        colour: Some("#34C759".into()),
        version: v,
        members,
    }
}

fn send_list(h: &mut H, from: usize, g: &GroupList) -> Vec<u64> {
    let mut t = Vec::new();
    for p in holm_wire::group::write_parts(g) {
        t.push(h.note(from, Kind::GroupInvite, |b| {
            b.group = Some(g.id.clone());
            b.part = Some(p.into_bytes());
        }));
    }
    t
}

fn first_op(h: &H, f: impl Fn(&Effect) -> Option<OpId>) -> OpId {
    h.log.iter().find_map(f).expect("op")
}

// ---------------------------------------------------------------------- O1, O2 (CHT-001 to CHT-003)

#[test]
fn hello_goes_as_one_note_and_shows_sending_then_sent() {
    let mut h = H::ready();
    h.net = Net::Silent;
    h.send(BEN, "hello");
    let m = h.chat(K[BEN]).pop().expect("placed");
    assert_eq!(m.text, "hello");
    // The post waits for the disk first.
    assert!(h.posts().is_empty());
    assert_eq!(h.state_of(K[BEN], &m.id), Own::Posting);
    h.settle();
    let p = h.posts();
    assert_eq!(p.len(), 1);
    assert_eq!(p[0].2.k, Kind::Chat);
    assert_eq!(p[0].2.m.as_deref(), Some(b64("hello").as_str()));
    assert_eq!(p[0].2.i.as_deref(), Some(m.id.as_str()));
    h.ev(Event::Posted { op: p[0].0 });
    assert_eq!(h.state_of(K[BEN], &m.id), Own::Sent);
    assert!(h.log.iter().any(|e| matches!(e, Effect::MessageCounted)));
}

#[test]
fn spaces_send_nothing() {
    let mut h = H::ready();
    h.send(BEN, "   \n  ");
    assert!(h.chat(K[BEN]).is_empty());
    assert!(h.posts().is_empty());
}

#[test]
fn a_long_text_goes_in_parts_in_order_with_one_time() {
    let mut h = H::ready();
    h.net = Net::Silent;
    h.send(BEN, &"a".repeat(3200));
    let list = h.chat(K[BEN]);
    assert_eq!(list.len(), 3);
    assert!(list.iter().all(|m| m.sent == list[0].sent));
    h.settle();
    // One post per receiver at a time: the second part waits for the first.
    assert_eq!(h.posts().len(), 1);
    h.net = Net::Accept;
    let op = h.posts()[0].0;
    h.ev(Event::Posted { op });
    h.settle();
    let sent: Vec<String> = h.posts().iter().map(|p| p.2.i.clone().unwrap()).collect();
    let ids: Vec<String> = list.iter().map(|m| m.id.clone()).collect();
    assert_eq!(sent, ids);
}

// ---------------------------------------------------------------------- I3, I4, I9 (CHT-004)

#[test]
fn the_same_note_twice_is_one_message_and_each_ends_in_done() {
    let mut h = H::ready();
    let a = h.chat_note(BEN, &id(1), "hi");
    let b = h.chat_note(BEN, &id(1), "hi");
    assert_eq!(h.chat(K[BEN]).len(), 1);
    // The repeat is done at once; the first after the write.
    assert_eq!(h.answers(b), vec![&Effect::Done(b)]);
    assert!(h.answers(a).is_empty());
    h.tick(1);
    h.settle();
    assert_eq!(h.answers(a), vec![&Effect::Done(a)]);
    assert_eq!(h.s.book.unread(K[BEN]), 1);
    assert!(h.log.contains(&Effect::ChatHeard(K[BEN].into())));
}

#[test]
fn a_clock_a_day_slow_or_ahead_is_held_to_arrival() {
    let mut h = H::ready();
    let now = h.secs();
    h.note(BEN, Kind::Chat, |b| {
        b.id = Some(id(1));
        b.text = Some("old".into());
        b.time = now - 86_400;
    });
    h.note(BEN, Kind::Chat, |b| {
        b.id = Some(id(2));
        b.text = Some("new".into());
        b.time = now + 50;
    });
    let l = h.chat(K[BEN]);
    assert_eq!(l[0].sent, now - 600);
    assert_eq!(l[1].sent, now);
}

#[test]
fn a_stranger_is_dropped() {
    let mut h = H::ready();
    let t = h.chat_note(EVE, &id(1), "hi");
    assert_eq!(h.answers(t), vec![&Effect::Drop(t)]);
    assert!(h.chat(K[EVE]).is_empty());
}

// ---------------------------------------------------------------------- O2, O5, B1 (CHT-006, CHT-040)

#[test]
fn no_network_then_click_sends_the_same_id_again() {
    let mut h = H::ready();
    h.net = Net::Silent;
    h.send(BEN, "hi");
    h.settle();
    let op = h.posts()[0].0;
    h.ev(Event::PostFailed { op });
    let m = h.chat(K[BEN]).pop().unwrap();
    assert_eq!(h.state_of(K[BEN], &m.id), Own::Failed);
    assert!(h.log.contains(&Effect::SendFailed(K[BEN].into())));
    h.net = Net::Accept;
    h.ui(Intent::Retry {
        chat: K[BEN].into(),
        id: m.id.clone(),
    });
    h.settle();
    let p = h.posts();
    assert_eq!(p.len(), 2);
    assert_eq!(p[1].2.i.as_deref(), Some(m.id.as_str()));
    assert_eq!(h.state_of(K[BEN], &m.id), Own::Sent);
}

#[test]
fn the_try_timer_fails_a_message_and_a_late_posted_sets_sent() {
    let mut h = H::ready();
    h.net = Net::Silent;
    h.send(BEN, "hi");
    h.settle();
    let op = h.posts()[0].0;
    h.tick(31);
    let m = h.chat(K[BEN]).pop().unwrap();
    assert_eq!(h.state_of(K[BEN], &m.id), Own::Failed);
    // ntfy.sh repeated it and the relay took it after 40 s.
    h.ev(Event::Posted { op });
    assert_eq!(h.state_of(K[BEN], &m.id), Own::Sent);
}

#[test]
fn killed_while_posting_shows_not_sent_after_the_start() {
    let mut h = H::ready();
    h.net = Net::Silent;
    h.send(BEN, "hi");
    h.settle();
    let saved = last_save(&h, |e| match e {
        Effect::SaveChats(c) => Some((**c).clone()),
        _ => None,
    });
    let h3 = last_save(&h, |e| match e {
        Effect::SaveHolm3(c) => Some((**c).clone()),
        _ => None,
    });
    // `Sending` is never written: the file says `Failed`, and `Waiting` no longer holds the id.
    let m = saved.chats[0].1[0].clone();
    assert_eq!(m.state, FileState::Failed);
    assert!(h3.waiting.is_empty());
    let mut again = H::with(Some(saved), h3);
    assert_eq!(again.state_of(K[BEN], &m.id), Own::Failed);
    again.settle();
    assert!(again.posts().is_empty());
}

#[test]
fn a_click_eight_days_later_gives_a_new_id_and_the_present_time() {
    let mut h = H::ready();
    h.net = Net::Silent;
    h.send(BEN, "hi");
    h.settle();
    let op = h.posts()[0].0;
    h.ev(Event::PostFailed { op });
    let old = h.chat(K[BEN]).pop().unwrap();
    h.tick(8 * 86_400);
    h.net = Net::Accept;
    h.ui(Intent::Retry {
        chat: K[BEN].into(),
        id: old.id.clone(),
    });
    h.settle();
    let m = h.chat(K[BEN]).pop().unwrap();
    assert_ne!(m.id, old.id);
    assert_eq!(m.sent, h.secs());
    let p = h.posts().pop().unwrap();
    assert_eq!(p.2.i.as_deref(), Some(m.id.as_str()));
    assert_eq!(p.2.t, h.secs());
}

/// Posts to an offline friend, answering each, spaced so the bucket refills.
fn fill(h: &mut H, n: usize) {
    h.net = Net::Silent;
    for i in 0..n {
        h.send(BEN, &format!("m{i}"));
        h.settle();
        let open: Vec<OpId> = h
            .posts()
            .iter()
            .map(|p| p.0)
            .filter(|op| h.s.posts.contains_key(op))
            .collect();
        for op in open {
            h.ev(Event::Posted { op });
        }
        h.tick(6);
    }
}

#[test]
fn fifteen_to_an_offline_friend_ten_go_and_five_wait_across_a_restart() {
    let mut h = H::ready();
    let mut s = snapshot();
    s.friends[0].online = false;
    h.ev(Event::FriendsChanged(Box::new(s)));
    fill(&mut h, 15);
    let list = h.chat(K[BEN]);
    let held = list
        .iter()
        .filter(|m| h.state_of(K[BEN], &m.id) == Own::Held)
        .count();
    assert_eq!(held, 5);
    assert!(h.log.contains(&Effect::WantsToKnow {
        key: K[BEN].into(),
        waiting: true,
        after_run: false,
    }));
    let chats = last_save(&h, |e| match e {
        Effect::SaveChats(c) => Some((**c).clone()),
        _ => None,
    });
    let h3 = last_save(&h, |e| match e {
        Effect::SaveHolm3(c) => Some((**c).clone()),
        _ => None,
    });
    // Waiting is not "Sent" in the file.
    assert_eq!(h3.waiting.len(), 5);
    assert!(
        h3.unheard
            .iter()
            .any(|r| r.kind == "msg" && r.unheard == 10)
    );
    let mut again = H::with(Some(chats), h3);
    again.net = Net::Silent;
    again.settle();
    assert!(again.posts().is_empty());
    let list = again.chat(K[BEN]);
    let held = list
        .iter()
        .filter(|m| again.state_of(K[BEN], &m.id) == Own::Held)
        .count();
    assert_eq!(held, 5);
    // Heard: the rest go one at a time.
    again.net = Net::Accept;
    again.ev(Event::FriendHeard(K[BEN].into()));
    again.settle();
    again.tick(300);
    let list = again.chat(K[BEN]);
    assert!(
        list.iter()
            .all(|m| again.state_of(K[BEN], &m.id) == Own::Sent)
    );
}

// ---------------------------------------------------------------------- B2, B3 (CHT-008, CHT-029)

#[test]
fn the_oldest_of_301_goes_and_the_save_waits_at_most_one_second() {
    let mut h = H::ready();
    let start = h.now.mono.0;
    for i in 0..301 {
        h.chat_note(BEN, &id(i + 1), "x");
        h.now.mono = Mono(h.now.mono.0 + 1);
    }
    let l = h.chat(K[BEN]);
    assert_eq!(l.len(), 300);
    assert_eq!(l[0].id, id(2));
    let at = *h.timers.get(&TimerKey::Save).unwrap();
    assert!(at <= start + 1000);
}

#[test]
fn the_open_conversation_in_front_counts_nothing() {
    let mut h = H::ready();
    h.ev(Event::HubWindow(Window::Open));
    h.ev(Event::PageShown);
    h.ui(Intent::Open {
        chat: K[BEN].into(),
    });
    h.ui(Intent::Front(true));
    h.chat_note(BEN, &id(1), "hi");
    assert_eq!(h.s.book.unread(K[BEN]), 0);
    assert!(!h.log.iter().any(|e| matches!(e, Effect::Card { .. })));
    // Behind another window it counts.
    h.ui(Intent::Front(false));
    h.chat_note(BEN, &id(2), "hi");
    assert_eq!(h.s.book.unread(K[BEN]), 1);
    assert!(h.log.contains(&Effect::ChatUnread(1)));
}

// ---------------------------------------------------------------------- B1, B3 (CHT-009)

#[test]
fn notes_while_the_file_is_busy_are_held_then_replayed_and_done() {
    let mut h = H::new();
    h.settings();
    h.ev(Event::FriendsChanged(Box::new(snapshot())));
    h.ev(Event::LoadFailed(LoadError::Busy));
    let t = h.chat_note(BEN, &id(1), "hi");
    assert_eq!(h.answers(t), vec![&Effect::Hold(t)]);
    let stranger = h.chat_note(EVE, &id(2), "hi");
    h.ev(Event::Loaded {
        chats: None,
        not_understood: 0,
        holm3: Box::default(),
    });
    assert_eq!(h.chat(K[BEN]).len(), 1);
    assert!(h.answers(stranger).contains(&&Effect::Drop(stranger)));
    h.settle();
    assert!(h.answers(t).contains(&&Effect::Done(t)));
}

#[test]
fn a_damaged_file_is_set_aside_once_the_permit_is_open() {
    let mut h = H::new();
    h.settings();
    h.ev(Event::FriendsChanged(Box::new(snapshot())));
    h.ev(Event::LoadFailed(LoadError::Damaged));
    assert!(!h.log.contains(&Effect::SetAside));
    assert_eq!(
        h.s.box_off(K[BEN]),
        Some("Holm can't read your chats. The old file is kept.")
    );
    h.ev(Event::PermitOpen);
    assert!(h.log.contains(&Effect::SetAside));
    h.ev(Event::SetAsideDone);
    assert!(h.s.loaded());
}

#[test]
fn one_unknown_message_is_told_once() {
    let mut h = H::new();
    h.ev(Event::FriendsChanged(Box::new(snapshot())));
    h.ev(Event::Loaded {
        chats: None,
        not_understood: 1,
        holm3: Box::default(),
    });
    let n = h
        .log
        .iter()
        .filter(|e| {
            **e == Effect::Line("One message couldn't be read. The original file is kept.".into())
        })
        .count();
    assert_eq!(n, 1);
}

// ---------------------------------------------------------------------- O6, I3 (CHT-010, CHT-018)

#[test]
fn an_edit_goes_and_one_claimed_by_another_sender_is_ignored() {
    let mut h = H::ready();
    h.send(BEN, "helo");
    h.settle();
    let m = h.chat(K[BEN]).pop().unwrap();
    h.ui(Intent::Edit {
        chat: K[BEN].into(),
        id: m.id.clone(),
        text: "hello".into(),
    });
    h.settle();
    let p = h.posts().pop().unwrap();
    assert_eq!(p.2.k, Kind::ChatEdit);
    assert_eq!(p.2.m.as_deref(), Some(b64("hello").as_str()));
    assert!(h.chat(K[BEN])[0].edited);
    // Over 40 line breaks: "Too long", nothing changes.
    h.ui(Intent::Edit {
        chat: K[BEN].into(),
        id: m.id.clone(),
        text: "a\n".repeat(41) + "a",
    });
    assert_eq!(h.s.edit_line.as_deref(), Some("Too long"));
    assert_eq!(h.chat(K[BEN])[0].text, "hello");
    // Ben claims to edit my message: ignored.
    h.note(BEN, Kind::ChatEdit, |b| {
        b.id = Some(m.id.clone());
        b.text = Some("pwned".into());
    });
    assert_eq!(h.chat(K[BEN])[0].text, "hello");
}

#[test]
fn double_click_toggles_and_a_reaction_gets_two_tries() {
    let mut h = H::ready();
    h.chat_note(BEN, &id(7), "hi");
    let r = |h: &mut H, e: &str| {
        h.ui(Intent::React {
            chat: K[BEN].into(),
            id: id(7),
            emoji: Some(e.into()),
        });
    };
    r(&mut h, "❤️");
    assert_eq!(h.chat(K[BEN])[0].my_reaction.as_deref(), Some("❤️"));
    r(&mut h, "❤️");
    assert_eq!(h.chat(K[BEN])[0].my_reaction, None);
    h.settle();
    h.log.clear();
    h.net = Net::Silent;
    r(&mut h, "🔥");
    let op = h.posts().last().unwrap().0;
    h.ev(Event::PostFailed { op });
    let op = h.posts().last().unwrap().0;
    h.ev(Event::PostFailed { op });
    assert_eq!(h.posts().len(), 2);
    assert!(
        h.s.outbox
            .entries
            .iter()
            .any(|e| e.kind == OKind::Reaction && e.state == EState::Failed)
    );
}

// ---------------------------------------------------------------------- O7 (CHT-011)

#[test]
fn an_own_copy_goes_once_the_message_is_sent() {
    let mut h = H::ready();
    let mut s = snapshot();
    s.copies = true;
    h.ev(Event::FriendsChanged(Box::new(s)));
    h.net = Net::Silent;
    h.send(BEN, "hi");
    h.settle();
    assert_eq!(h.posts().len(), 1);
    let op = h.posts()[0].0;
    h.ev(Event::Posted { op });
    let p = h.posts();
    assert_eq!(p.len(), 2);
    assert_eq!(p[1].1, OWN);
    assert_eq!(p[1].2.c.as_deref(), Some(K[BEN]));
}

#[test]
fn an_own_copy_arriving_shows_as_mine_and_sent() {
    let mut h = H::ready();
    h.note(ME, Kind::Chat, |b| {
        b.id = Some(id(3));
        b.text = Some("from my laptop".into());
        b.c = Some(K[BEN].into());
    });
    let m = h.chat(K[BEN]).pop().unwrap();
    assert!(m.mine);
    assert_eq!(m.state, FileState::Sent);
    assert_eq!(h.s.book.unread(K[BEN]), 0);
}

#[test]
fn two_cores_with_one_identity_b_off_while_a_writes_fifty() {
    let mut a = H::ready();
    let mut s = snapshot();
    s.copies = true;
    a.ev(Event::FriendsChanged(Box::new(s)));
    for n in 0..50 {
        // Ben is online and answers; only the own computer B is off.
        a.ev(Event::FriendHeard(K[BEN].into()));
        a.send(BEN, &format!("line {n}"));
        a.settle();
        // Every 3 s is faster than the 5 s refill, so a backlog builds; the last ones meet the O4 cap
        // because Ben is not heard after the loop. That is the rule, not a stuck entry (gap 8).
        a.tick(3);
    }
    a.tick(600);
    assert!(
        a.log
            .iter()
            .any(|e| matches!(e, Effect::WantsToKnow { waiting: true, .. }))
    );
    a.ev(Event::FriendHeard(K[BEN].into()));
    a.settle();
    a.tick(600);
    // Computer B is off; it is heard from later, and every copy has gone, none lost.
    a.ev(Event::FriendHeard(OWN.into()));
    a.settle();
    a.tick(3600);
    let sent = a.chat(K[BEN]);
    assert_eq!(sent.len(), 50);
    assert!(sent.iter().all(|m| m.state == FileState::Sent));
    let copies: Vec<Note> = a
        .posts()
        .into_iter()
        .filter(|p| p.1 == OWN)
        .map(|p| p.2)
        .collect();
    assert_eq!(copies.len(), 50);
    let mut b = H::ready();
    b.tick(3600);
    for (c, m) in copies.iter().zip(&sent) {
        assert_eq!(c.c.as_deref(), Some(K[BEN]));
        b.note(ME, Kind::Chat, |x| {
            x.id = c.i.clone();
            x.text = Some(m.text.clone());
            x.c = c.c.clone();
            x.time = c.t;
        });
    }
    let got = b.chat(K[BEN]);
    assert_eq!(got.len(), 50);
    assert!(got.iter().all(|m| m.mine && m.state == FileState::Sent));
    let ids = |v: &[Message]| v.iter().map(|m| m.id.clone()).collect::<Vec<_>>();
    assert_eq!(ids(&got), ids(&sent));
    assert_eq!(b.s.book.unread(K[BEN]), 0);
}

// ---------------------------------------------------------------------- G1 to G5, I7, I8 (CHT-012 to CHT-016)

#[test]
fn trip_gets_the_old_colour_and_every_member_is_owed_the_list() {
    let mut h = H::ready();
    let g = h.new_group("Trip", &[BEN, CAT]);
    let rec = h.s.group(&g).unwrap().clone();
    assert_eq!(rec.color.as_deref(), Some(group_colour("Trip")));
    assert_eq!(rec.members.len(), 3);
    assert!(h.log.iter().any(|e| matches!(e, Effect::SaveTogether(..))));
    h.settle();
    let lists: Vec<String> = h
        .posts()
        .iter()
        .filter(|p| p.2.k == Kind::GroupInvite)
        .map(|p| p.1.clone())
        .collect();
    assert_eq!(lists.len(), 2);
    assert!(lists.contains(&K[BEN].to_owned()) && lists.contains(&K[CAT].to_owned()));
}

#[test]
fn the_colour_rule_matches_old_holm() {
    // "a" = 97, 97 % 6 = 1; "" = 0.
    assert_eq!(group_colour("a"), "#34C759");
    assert_eq!(group_colour(""), "#FF7A59");
    // "ab" = 97 * 31 + 98 = 3105, 3105 % 6 = 3.
    assert_eq!(group_colour("ab"), "#FF2D55");
}

#[test]
fn the_65th_group_is_not_made() {
    let mut h = H::ready();
    for i in 0..64 {
        h.new_group(&format!("G{i}"), &[BEN]);
    }
    h.ui(Intent::NewGroup {
        name: "One more".into(),
        members: vec![K[BEN].into()],
    });
    assert_eq!(h.s.book.0.groups.len(), 64);
}

#[test]
fn a_list_from_a_stranger_or_without_me_is_ignored() {
    let mut h = H::ready();
    let g = trip(vec![member(ME, "Me"), member(EVE, "Eve")], 1);
    let t = send_list(&mut h, EVE, &g);
    assert!(h.answers(t[0]).contains(&&Effect::Drop(t[0])));
    let g = trip(vec![member(BEN, "Ben"), member(CAT, "Cat")], 1);
    let t = send_list(&mut h, BEN, &g);
    assert!(h.answers(t[0]).contains(&&Effect::Done(t[0])));
    assert!(h.s.book.0.groups.is_empty());
}

#[test]
fn a_group_message_before_its_list_is_held_then_shown() {
    let mut h = H::ready();
    let g = trip(
        vec![member(BEN, "Ben"), member(ME, "Me"), member(EVE, "Eve")],
        1,
    );
    let t = h.note(EVE, Kind::GroupChat, |b| {
        b.group = Some(g.id.clone());
        b.id = Some(id(5));
        b.text = Some("hi all".into());
    });
    assert_eq!(h.answers(t), vec![&Effect::Hold(t)]);
    send_list(&mut h, BEN, &g);
    let l = h.chat(&group_key(&g.id));
    assert_eq!(l.len(), 1);
    assert_eq!(l[0].sender_name.as_deref(), Some("Eve"));
    h.tick(1);
    h.settle();
    assert!(h.answers(t).contains(&&Effect::Done(t)));
}

#[test]
fn a_held_group_message_is_dropped_after_ten_minutes() {
    let mut h = H::ready();
    let t = h.note(EVE, Kind::GroupChat, |b| {
        b.group = Some(id(98));
        b.id = Some(id(5));
        b.text = Some("hi".into());
    });
    h.tick(601);
    assert!(h.answers(t).contains(&&Effect::Drop(t)));
}

#[test]
fn a_group_message_with_one_member_not_reached_is_partly_then_retried_only_to_them() {
    let mut h = H::ready();
    let g = h.new_group("Trip", &[BEN, CAT]);
    h.settle();
    h.tick(1);
    h.log.clear();
    h.net = Net::Silent;
    h.ui(Intent::Send {
        chat: group_key(&g),
        text: "hi".into(),
    });
    h.settle();
    let p = h.posts();
    assert_eq!(p.len(), 2);
    let ben = p.iter().find(|x| x.1 == K[BEN]).unwrap().0;
    let cat = p.iter().find(|x| x.1 == K[CAT]).unwrap().0;
    h.ev(Event::Posted { op: ben });
    let m = h.chat(&group_key(&g)).pop().unwrap();
    // Cat still posting: the file says `Failed`, the id stands in `Waiting` as taken.
    let h3 = last_save(&h, |e| match e {
        Effect::SaveHolm3(c) => Some((**c).clone()),
        _ => None,
    });
    assert!(h3.waiting.contains(&(group_key(&g), m.id.clone())));
    h.ev(Event::PostFailed { op: cat });
    assert_eq!(h.state_of(&group_key(&g), &m.id), Own::Partly);
    h.log.clear();
    h.net = Net::Accept;
    h.ui(Intent::Retry {
        chat: group_key(&g),
        id: m.id.clone(),
    });
    h.settle();
    let again: Vec<String> = h.posts().iter().map(|p| p.1.clone()).collect();
    assert_eq!(again, vec![K[CAT].to_owned()]);
    assert_eq!(h.state_of(&group_key(&g), &m.id), Own::Sent);
}

#[test]
fn leaving_offline_owes_every_member_and_a_restart_finishes_it() {
    let mut h = H::ready();
    let g = h.new_group("Trip", &[BEN, CAT]);
    h.settle();
    h.net = Net::Silent;
    h.ui(Intent::Leave { group: g.clone() });
    assert!(h.s.group(&g).is_none());
    assert!(h.s.book.0.left.contains(&g));
    let saved = last_save(&h, |e| match e {
        Effect::SaveTogether(a, _) => Some((**a).clone()),
        _ => None,
    });
    let left: Vec<_> = saved
        .owed
        .iter()
        .filter(|o| o.kind == "group-left")
        .collect();
    assert_eq!(left.len(), 2);
    assert!(left.iter().all(|o| o.inbox.is_some()));
    // A stop after `holm3.json`, before `chats.json`: the old file still holds the group.
    let mut old = Chats::default();
    old.groups.push(Group {
        id: g.clone(),
        name: "Trip".into(),
        color: None,
        version: 1,
        members: vec![],
        gone: vec![],
        created: 0,
    });
    let mut again = H::with(Some(old), saved);
    assert!(again.s.group(&g).is_none());
    assert!(again.s.book.0.left.contains(&g));
    let kinds: Vec<Kind> = again.posts().iter().map(|p| p.2.k).collect();
    assert!(kinds.is_empty() || kinds.iter().all(|k| *k == Kind::GroupLeave));
    again.log.clear();
    again.ev(Event::RelayState(Relay::Off));
    again.ev(Event::RelayState(Relay::Connected));
    again.settle();
    // Both members were told (at the start or after the relay came back).
    assert!(again.s.outbox.entries.is_empty());
    // An old list after leaving is ignored.
    let list = GroupList {
        id: g.clone(),
        ..trip(vec![member(BEN, "Ben"), member(ME, "Me")], 5)
    };
    send_list(&mut again, BEN, &list);
    assert!(again.s.group(&g).is_none());
}

#[test]
fn a_second_list_does_not_rename_a_member_who_is_no_friend() {
    let mut h = H::ready();
    let g = trip(
        vec![member(BEN, "Ben"), member(ME, "Me"), member(EVE, "Eve")],
        1,
    );
    send_list(&mut h, BEN, &g);
    let g2 = trip(
        vec![member(BEN, "Ben"), member(ME, "Me"), member(EVE, "Mallory")],
        2,
    );
    send_list(&mut h, BEN, &g2);
    let rec = h.s.group(&id(99)).unwrap();
    assert_eq!(
        rec.members.iter().find(|m| m.key == K[EVE]).unwrap().name,
        "Eve"
    );
    assert_eq!(rec.version, 2);
}

// ---------------------------------------------------------------------- B6 (CHT-017)

#[test]
fn removing_a_friend_deletes_the_chat_and_being_removed_keeps_it() {
    let mut h = H::ready();
    h.chat_note(BEN, &id(1), "hi");
    h.chat_note(CAT, &id(2), "hi");
    h.ev(Event::FriendRemoved {
        key: K[BEN].into(),
        by_me: true,
        name: "Ben".into(),
    });
    assert!(h.s.book.conversation(K[BEN]).is_none());
    h.ev(Event::FriendRemoved {
        key: K[CAT].into(),
        by_me: false,
        name: "Cat".into(),
    });
    let mut s = snapshot();
    s.friends.clear();
    h.ev(Event::FriendsChanged(Box::new(s)));
    assert_eq!(h.chat(K[CAT]).len(), 1);
    assert!(h.s.former.iter().any(|(k, n)| k == K[CAT] && n == "Cat"));
    assert_eq!(h.s.box_off(K[CAT]), Some("You're no longer friends."));
    h.ev(Event::PageShown);
    assert!(
        h.view()
            .rows
            .iter()
            .any(|r| r.chat == K[CAT] && r.former && r.name == "Cat")
    );
    // *Delete chat…*.
    h.ui(Intent::DeleteConversation {
        chat: K[CAT].into(),
    });
    assert!(h.s.book.conversation(K[CAT]).is_none());
    assert!(h.s.former.is_empty());
}

#[test]
fn a_friend_removed_while_the_file_is_busy_is_deleted_at_loaded_also_after_a_restart() {
    let mut h = H::new();
    h.settings();
    h.ev(Event::FriendsChanged(Box::new(snapshot())));
    h.ev(Event::LoadFailed(LoadError::Busy));
    h.ev(Event::FriendRemoved {
        key: K[BEN].into(),
        by_me: true,
        name: "Ben".into(),
    });
    let h3 = last_save(&h, |e| match e {
        Effect::SaveHolm3(x) => Some((**x).clone()),
        _ => None,
    });
    assert!(
        h3.owed
            .iter()
            .any(|o| o.kind == "chat-delete" && o.chat == K[BEN])
    );
    let mut file = Chats::default();
    file.chats.push((
        K[BEN].into(),
        vec![Message {
            id: id(1),
            mine: false,
            text: "hi".into(),
            sent: 1,
            state: FileState::Received,
            my_reaction: None,
            their_reaction: None,
            gif: None,
            sender_key: None,
            sender_name: None,
            group_reactions: None,
            edited: false,
        }],
    ));
    let again = H::with(Some(file), h3);
    assert!(again.s.book.conversation(K[BEN]).is_none());
}

// ---------------------------------------------------------------------- P4, P5 (CHT-019, CHT-027, CHT-028)

#[test]
fn reset_gives_the_six_defaults() {
    let mut h = H::ready();
    h.ui(Intent::SetQuickReaction {
        place: 0,
        emoji: "👍".into(),
    });
    assert_eq!(h.s.quick[0], "👍");
    h.ui(Intent::ResetQuickReactions);
    assert_eq!(h.s.quick, reactions::quick(&[]));
}

fn card_id(h: &H) -> (String, Vec<String>) {
    h.log
        .iter()
        .find_map(|e| match e {
            Effect::Card { id, buttons, .. } => Some((id.clone(), buttons.clone())),
            _ => None,
        })
        .expect("card")
}

#[test]
fn a_card_with_reply_and_a_click_on_the_picture_open_the_chat() {
    let mut h = H::ready();
    h.chat_note(BEN, &id(1), "hi");
    let (cid, buttons) = card_id(&h);
    assert_eq!(buttons, vec!["Reply", "❤️", "😂"]);
    h.ev(Event::CardAnswered {
        id: cid,
        button: CardButton::Picture,
    });
    assert!(h.log.contains(&Effect::OpenWindow(K[BEN].into())));
}

#[test]
fn a_reaction_button_reacts_and_reacted_shows_after_posted() {
    let mut h = H::ready();
    h.chat_note(BEN, &id(1), "hi");
    let (cid, _) = card_id(&h);
    h.net = Net::Silent;
    h.ev(Event::CardAnswered {
        id: cid,
        button: CardButton::Button(1),
    });
    assert!(!h.log.iter().any(|e| matches!(
        e,
        Effect::Popout {
            kind: PopKind::ChatReacted,
            ..
        }
    )));
    let op = h.posts().pop().unwrap().0;
    h.ev(Event::Posted { op });
    assert!(h.log.contains(&Effect::Popout {
        kind: PopKind::ChatReacted,
        text: "Reacted ❤️".into(),
        secs: 2,
    }));
    // The unread count stays.
    assert_eq!(h.s.book.unread(K[BEN]), 1);
}

#[test]
fn pop_outs_off_gives_no_card() {
    let mut h = H::ready();
    h.s.popups = false;
    h.chat_note(BEN, &id(1), "hi");
    assert!(!h.log.iter().any(|e| matches!(e, Effect::Card { .. })));
}

#[test]
fn thirty_waited_messages_give_one_card_at_caught_up() {
    let mut h = H::ready();
    for i in 0..30 {
        h.note_as(BEN, Kind::Chat, true, |b| {
            b.id = Some(id(i + 1));
            b.text = Some(format!("m{i}"));
        });
    }
    assert!(!h.log.iter().any(|e| matches!(e, Effect::Card { .. })));
    h.ev(Event::CaughtUp);
    let cards = h
        .log
        .iter()
        .filter(|e| matches!(e, Effect::Card { .. }))
        .count();
    assert_eq!(cards, 1);
}

#[test]
fn a_friend_reaction_to_my_message_pops_out() {
    let mut h = H::ready();
    h.send(BEN, "hi");
    h.settle();
    let m = h.chat(K[BEN]).pop().unwrap();
    h.note(BEN, Kind::React, |b| {
        b.id = Some(m.id.clone());
        b.emoji = Some("🔥".into());
    });
    assert!(h.log.contains(&Effect::Popout {
        kind: PopKind::ChatReaction,
        text: "Ben reacted 🔥".into(),
        secs: 3,
    }));
}

#[test]
fn a_refused_card_asks_for_the_line() {
    let mut h = H::ready();
    h.chat_note(BEN, &id(1), "hi");
    let (cid, _) = card_id(&h);
    h.ev(Event::CardRefused { id: cid });
    assert!(h.log.contains(&Effect::Popout {
        kind: PopKind::ChatLine,
        text: "Message from Ben".into(),
        secs: 4,
    }));
}

// ---------------------------------------------------------------------- F1, F2, F6 (CHT-020 to CHT-022)

fn open_ben(h: &mut H) {
    h.ev(Event::HubWindow(Window::Open));
    h.ev(Event::PageShown);
    h.ui(Intent::Open {
        chat: K[BEN].into(),
    });
}

#[test]
fn bad_received_gif_links_contact_nothing() {
    let mut h = H::ready();
    open_ben(&mut h);
    h.ev(Event::GifAutoLoad(true));
    for (i, l) in [
        "http://media.giphy.com/media/abcde/giphy.gif",
        "https://evil.example/a.gif",
        "https://media.giphy.com:8443/media/abcde/giphy.gif",
        "https://10.0.0.1/a.gif",
    ]
    .iter()
    .enumerate()
    {
        h.note(BEN, Kind::Chat, |b| {
            b.id = Some(id(i as u32 + 1));
            b.text = Some((*l).into());
            b.gif = true;
        });
    }
    assert!(h.chat(K[BEN]).iter().all(|m| m.gif.is_none()));
    assert!(
        !h.log
            .iter()
            .any(|e| matches!(e, Effect::FetchGif { .. } | Effect::ReadGif { .. }))
    );
}

#[test]
fn a_giphy_page_link_goes_as_its_picture_link() {
    let mut h = H::ready();
    h.send(BEN, "https://giphy.com/gifs/funny-cat-abcDEF123");
    let m = h.chat(K[BEN]).pop().unwrap();
    let link = "https://media.giphy.com/media/abcDEF123/giphy.gif";
    assert_eq!(m.gif.as_deref(), Some(link));
    assert_eq!(h.s.gifs.recent.first().map(String::as_str), Some(link));
}

#[test]
fn with_the_switch_off_a_received_gif_waits_for_a_click() {
    let mut h = H::ready();
    open_ben(&mut h);
    let link = "https://media.giphy.com/media/abcde/giphy.gif";
    h.note(BEN, Kind::Chat, |b| {
        b.id = Some(id(1));
        b.text = Some(link.into());
        b.gif = true;
    });
    let op = first_op(&h, |e| match e {
        Effect::ReadGif { op, .. } => Some(*op),
        _ => None,
    });
    h.ev(Event::GifRead { op, bytes: None });
    assert_eq!(h.s.gifs.state(link), GifState::ClickToLoad);
    assert!(!h.log.iter().any(|e| matches!(e, Effect::FetchGif { .. })));
    h.ui(Intent::LoadGif { link: link.into() });
    let op = first_op(&h, |e| match e {
        Effect::FetchGif { op, .. } => Some(*op),
        _ => None,
    });
    h.ev(Event::GifFetched {
        op,
        bytes: Some(b"GIF89a".to_vec()),
    });
    let op = first_op(&h, |e| match e {
        Effect::Decode { op, .. } => Some(*op),
        _ => None,
    });
    h.ev(Event::GifDecoded { op, ok: true });
    assert_eq!(h.s.gifs.state(link), GifState::Ready);
    assert!(h.log.iter().any(|e| matches!(e, Effect::WriteGif { .. })));
    h.ev(Event::HubWindow(Window::Closed));
    assert_eq!(h.s.gifs.state(link), GifState::Unknown);
}

#[test]
fn a_refused_gif_key_is_removed_and_the_form_shows() {
    let mut h = H::ready();
    h.ui(Intent::SetGifKey {
        key: "user-key".into(),
    });
    h.ui(Intent::SearchGifs {
        words: "cat".into(),
    });
    h.tick(1);
    let op = first_op(&h, |e| match e {
        Effect::SearchGifs { op, words, key } if words == "cat" && key == "user-key" => Some(*op),
        _ => None,
    });
    h.ev(Event::GifSearched {
        op,
        result: Search::KeyRefused,
    });
    assert!(h.log.contains(&Effect::SaveGifKey(None)));
    assert_eq!(h.s.gifs.user_key, None);
    // The built-in key is not tried in between.
    h.s.gifs.builtin = Some("built-in".into());
    h.ui(Intent::SearchGifs {
        words: "dog".into(),
    });
    assert_eq!(h.s.gifs.search, gifs::Searching::NoKey);
}

#[test]
fn offline_search_gives_one_line() {
    let mut h = H::ready();
    h.s.gifs.builtin = Some("built-in".into());
    h.ui(Intent::SearchGifs {
        words: String::new(),
    });
    let op = first_op(&h, |e| match e {
        Effect::SearchGifs { op, .. } => Some(*op),
        _ => None,
    });
    h.ev(Event::GifSearched {
        op,
        result: Search::Failed,
    });
    assert_eq!(h.s.gifs.line.as_deref(), Some("Holm can't reach GIPHY."));
}

// ---------------------------------------------------------------------- P1 to P4 (CHT-024 to CHT-026, CHT-030, CHT-038, CHT-039)

#[test]
fn the_view_lists_newest_first_and_opens_at_eighty() {
    let mut h = H::ready();
    h.ev(Event::HubWindow(Window::Open));
    for i in 0..300 {
        h.chat_note(CAT, &id(i + 1), "x");
    }
    h.tick(1);
    h.chat_note(BEN, &id(1000), "newest");
    h.ev(Event::PageShown);
    let v = h.view();
    assert_eq!(v.rows[0].chat, K[BEN]);
    // Opens the one with most unread.
    let o = v.open.unwrap();
    assert_eq!(o.chat, K[CAT]);
    assert_eq!(o.messages.len(), 80);
    assert!(o.has_earlier);
    h.ui(Intent::ShowEarlier {
        chat: K[CAT].into(),
    });
    assert_eq!(h.view().open.unwrap().messages.len(), 240);
}

#[test]
fn no_friends_yet_and_the_search_line() {
    let mut h = H::new();
    h.settings();
    let mut s = snapshot();
    s.friends.clear();
    h.ev(Event::FriendsChanged(Box::new(s)));
    h.ev(Event::Loaded {
        chats: None,
        not_understood: 0,
        holm3: Box::default(),
    });
    h.ev(Event::PageShown);
    assert_eq!(h.view().list_line.as_deref(), Some("No friends yet"));
    let mut h = H::ready();
    h.ev(Event::PageShown);
    h.ui(Intent::Search { text: "zed".into() });
    let v = h.view();
    assert_eq!(v.list_line.as_deref(), Some("No chat called zed"));
    assert_eq!(v.known.len(), 2);
    h.ev(Event::PageLeft);
    assert!(h.s.search.is_empty());
}

#[test]
fn two_friends_of_one_name_and_an_offline_header() {
    let mut h = H::ready();
    let mut s = snapshot();
    s.friends[1].name = "Ben".into();
    h.ev(Event::FriendsChanged(Box::new(s)));
    h.ev(Event::PageShown);
    h.ui(Intent::Open {
        chat: K[BEN].into(),
    });
    let o = h.view().open.unwrap();
    assert_eq!(
        o.header_line.as_deref(),
        Some("Duplicate name — check safety number")
    );
    let mut s = snapshot();
    s.friends[0].online = false;
    h.ev(Event::FriendsChanged(Box::new(s)));
    let o = h.view().open.unwrap();
    assert_eq!(
        o.header_line.as_deref(),
        Some("Offline · messages wait 7 days")
    );
}

#[test]
fn the_members_panel_dims_others_and_names_who_is_not_up_to_date() {
    let mut h = H::ready();
    let g = trip(
        vec![member(BEN, "Ben"), member(ME, "Me"), member(EVE, "Eve")],
        1,
    );
    send_list(&mut h, BEN, &g);
    h.net = Net::Silent;
    h.ui(Intent::AddMember {
        group: g.id.clone(),
        key: K[CAT].into(),
    });
    h.ev(Event::PageShown);
    h.ui(Intent::Open {
        chat: group_key(&g.id),
    });
    let p = h.view().open.unwrap().panel.unwrap();
    assert_eq!(p.title, "Trip (4)");
    assert_eq!(p.me, "Me (You)");
    assert!(
        p.members
            .contains(&("Eve (not a friend)".to_owned(), false))
    );
    assert!(p.add.is_empty());
    assert!(
        p.not_up_to_date
            .unwrap()
            .starts_with("Not up to date yet: ")
    );
}

#[test]
fn no_edit_on_a_friends_text_and_a_busy_clipboard_says_so() {
    let mut h = H::ready();
    h.chat_note(BEN, &id(1), "hi");
    h.ui(Intent::BeginEdit {
        chat: K[BEN].into(),
        id: id(1),
    });
    assert!(h.s.editing.is_none());
    h.ui(Intent::CopyMessage {
        chat: K[BEN].into(),
        id: id(1),
    });
    let op = first_op(&h, |e| match e {
        Effect::Clipboard { op, text } if text == "hi" => Some(*op),
        _ => None,
    });
    h.ev(Event::ClipboardWritten { op, ok: false });
    assert!(h.log.contains(&Effect::Line("Nothing was copied".into())));
}

#[test]
fn drafts_count_parts_and_beam_off_turns_the_box_off() {
    let mut h = H::ready();
    h.ev(Event::PageShown);
    h.ui(Intent::Open {
        chat: K[BEN].into(),
    });
    h.ui(Intent::Draft {
        chat: K[BEN].into(),
        text: "a".repeat(1600),
    });
    assert_eq!(h.view().open.unwrap().parts, Some(2));
    h.s.beam = false;
    h.ui(Intent::Draft {
        chat: K[BEN].into(),
        text: String::new(),
    });
    assert_eq!(
        h.view().open.unwrap().r#box,
        BoxState::Off("Turn on Beam to send messages".into())
    );
    // A send then keeps the text as a failed message, with no post.
    h.send(BEN, "typed");
    h.settle();
    let m = h.chat(K[BEN]).pop().unwrap();
    assert_eq!(h.state_of(K[BEN], &m.id), Own::Failed);
    assert!(h.posts().is_empty());
}

#[test]
fn cancel_sending_fails_one_waiting_message() {
    let mut h = H::ready();
    let mut s = snapshot();
    s.friends[0].online = false;
    h.ev(Event::FriendsChanged(Box::new(s)));
    fill(&mut h, 11);
    let last = h.chat(K[BEN]).pop().unwrap();
    assert_eq!(h.state_of(K[BEN], &last.id), Own::Held);
    h.ui(Intent::CancelWaiting {
        chat: K[BEN].into(),
        id: last.id.clone(),
    });
    assert_eq!(h.state_of(K[BEN], &last.id), Own::Failed);
}

#[test]
fn an_untrusted_server_blocks_without_a_post() {
    let mut h = H::ready();
    let mut s = snapshot();
    s.friends[0].trusted = false;
    h.ev(Event::FriendsChanged(Box::new(s)));
    h.send(BEN, "hi");
    h.settle();
    let m = h.chat(K[BEN]).pop().unwrap();
    assert_eq!(h.state_of(K[BEN], &m.id), Own::Blocked);
    assert!(h.posts().is_empty());
}

#[test]
fn cut_off_fails_a_posting_message_whatever_the_answer() {
    let mut h = H::ready();
    h.net = Net::Silent;
    h.send(BEN, "hi");
    h.settle();
    let op = h.posts()[0].0;
    h.ev(Event::RelayState(Relay::CutOff));
    h.ev(Event::Posted { op });
    let m = h.chat(K[BEN]).pop().unwrap();
    assert_eq!(h.state_of(K[BEN], &m.id), Own::Failed);
    assert_eq!(
        h.s.fail_lines.get(&m.id).map(String::as_str),
        Some("The relay isn't letting messages from this network through.")
    );
}

#[test]
fn later_is_no_failure_and_asks_again_at_its_time() {
    let mut h = H::ready();
    h.net = Net::Silent;
    h.send(BEN, "hi");
    h.settle();
    let op = h.posts()[0].0;
    let at = h.secs() + 60;
    h.ev(Event::Later { op, at });
    let m = h.chat(K[BEN]).pop().unwrap();
    assert_eq!(h.state_of(K[BEN], &m.id), Own::Held);
    h.net = Net::Accept;
    h.tick(61);
    h.settle();
    assert_eq!(h.posts().len(), 2);
    assert_eq!(h.state_of(K[BEN], &m.id), Own::Sent);
}

#[test]
fn an_online_friend_gets_an_ask_twelve_seconds_after_a_run() {
    let mut h = H::ready();
    h.send(BEN, "hi");
    h.settle();
    h.tick(13);
    assert!(h.log.contains(&Effect::WantsToKnow {
        key: K[BEN].into(),
        waiting: false,
        after_run: true,
    }));
}

#[test]
fn a_blocked_persons_group_messages_are_hidden_from_the_view() {
    let mut h = H::ready();
    let g = trip(
        vec![member(BEN, "Ben"), member(ME, "Me"), member(CAT, "Cat")],
        1,
    );
    send_list(&mut h, BEN, &g);
    h.note(CAT, Kind::GroupChat, |b| {
        b.group = Some(g.id.clone());
        b.id = Some(id(5));
        b.text = Some("hi".into());
    });
    let mut s = snapshot();
    s.blocked.push(K[CAT].into());
    h.ev(Event::FriendsChanged(Box::new(s)));
    h.ev(Event::PageShown);
    h.ui(Intent::Open {
        chat: group_key(&g.id),
    });
    assert!(h.view().open.unwrap().messages.is_empty());
    // Stored messages stay.
    assert_eq!(h.chat(&group_key(&g.id)).len(), 1);
}

// ---------------------------------------------------------------------- F4: old plain GIFs (CHT-023)

#[test]
fn old_plain_gifs_are_checked_then_sealed_or_deleted_one_after_the_other() {
    let mut h = H::ready();
    assert!(
        !h.log
            .iter()
            .any(|e| matches!(e, Effect::NextPlainGif { .. }))
    );
    // The permit as the fact every area hears (routing of architecture 2.6).
    h.run(Input::Fact(&crate::facts::Fact::PermitOpen));
    let ask = |h: &H| {
        h.log.iter().rev().find_map(|e| match e {
            Effect::NextPlainGif { op, after } => Some((*op, after.clone())),
            _ => None,
        })
    };
    let (op, after) = ask(&h).expect("asked");
    assert_eq!(after, None);
    h.ev(Event::PlainGif {
        op,
        found: Some(("A.gif".into(), b"GIF89a".to_vec())),
    });
    let check = first_op(&h, |e| match e {
        Effect::CheckGif { op, .. } => Some(*op),
        _ => None,
    });
    h.ev(Event::GifChecked {
        op: check,
        ok: true,
    });
    assert!(
        h.log
            .iter()
            .any(|e| matches!(e, Effect::SealGif { name, .. } if name == "A.gif"))
    );
    let (op, after) = ask(&h).unwrap();
    assert_eq!(after.as_deref(), Some("A.gif"));
    h.ev(Event::PlainGif {
        op,
        found: Some(("B.gif".into(), b"not a gif".to_vec())),
    });
    let check = h
        .log
        .iter()
        .rev()
        .find_map(|e| match e {
            Effect::CheckGif { op, .. } => Some(*op),
            _ => None,
        })
        .unwrap();
    // An old answer of another op changes nothing.
    h.ev(Event::GifChecked { op, ok: true });
    assert!(
        !h.log
            .iter()
            .any(|e| matches!(e, Effect::SealGif { name, .. } if name == "B.gif"))
    );
    h.ev(Event::GifChecked {
        op: check,
        ok: false,
    });
    assert!(
        h.log
            .iter()
            .any(|e| matches!(e, Effect::DeleteGif { name } if name == "B.gif"))
    );
    assert!(
        !h.log
            .iter()
            .any(|e| matches!(e, Effect::SealGif { name, .. } if name == "B.gif"))
    );
    let (op, _) = ask(&h).unwrap();
    h.ev(Event::PlainGif { op, found: None });
    let n = h.log.len();
    // Done for this run: a second permit asks nothing.
    h.ev(Event::PermitOpen);
    assert!(
        !h.log[n..]
            .iter()
            .any(|e| matches!(e, Effect::NextPlainGif { .. }))
    );
}

#[test]
fn without_the_key_no_plain_gif_is_sealed() {
    let mut h = H::new();
    h.ev(Event::PermitOpen);
    assert!(
        !h.log
            .iter()
            .any(|e| matches!(e, Effect::NextPlainGif { .. }))
    );
    h.ev(Event::FriendsChanged(Box::new(snapshot())));
    assert!(
        h.log
            .iter()
            .any(|e| matches!(e, Effect::NextPlainGif { .. }))
    );
}

// ---------------------------------------------------------------------- F3, F4: the job walks first (CHT-023)

/// A 1 × 1 GIF with one picture.
const ONE_PIXEL: &[u8] = &[
    b'G', b'I', b'F', b'8', b'9', b'a', 1, 0, 1, 0, 0, 0, 0, 0x2C, 0, 0, 0, 0, 1, 0, 1, 0, 0, 2, 2,
    0x44, 0x01, 0, 0x3B,
];

#[test]
fn the_decode_and_check_jobs_answer_with_the_walk() {
    let op = OpId(7);
    let good = |e: Effect| job(&e);
    assert_eq!(
        good(Effect::Decode {
            op,
            bytes: ONE_PIXEL.to_vec(),
            first_only: true
        }),
        Some(Event::GifDecoded { op, ok: true })
    );
    assert_eq!(
        good(Effect::CheckGif {
            op,
            bytes: ONE_PIXEL.to_vec()
        }),
        Some(Event::GifChecked { op, ok: true })
    );
    // Not `GIF8`, and a cut header: refused before any decoder.
    for bad in [b"PNG\x89 not a gif".to_vec(), ONE_PIXEL[..10].to_vec()] {
        assert_eq!(
            good(Effect::CheckGif {
                op,
                bytes: bad.clone()
            }),
            Some(Event::GifChecked { op, ok: false })
        );
        assert_eq!(
            good(Effect::Decode {
                op,
                bytes: bad,
                first_only: false
            }),
            Some(Event::GifDecoded { op, ok: false })
        );
    }
    assert_eq!(good(Effect::CardDone("x".into())), None);
}

#[test]
fn a_plain_gif_answered_by_the_job_is_sealed_and_a_bad_one_deleted() {
    let mut h = H::ready();
    h.run(Input::Fact(&crate::facts::Fact::PermitOpen));
    let ask = |h: &H| {
        h.log.iter().rev().find_map(|e| match e {
            Effect::NextPlainGif { op, .. } => Some(*op),
            _ => None,
        })
    };
    for (name, bytes, sealed) in [
        ("A.gif", ONE_PIXEL.to_vec(), true),
        ("B.gif", b"GIF89a".to_vec(), false),
    ] {
        let op = ask(&h).expect("asked");
        h.log.clear();
        h.ev(Event::PlainGif {
            op,
            found: Some((name.into(), bytes)),
        });
        let check = h
            .log
            .iter()
            .find(|e| matches!(e, Effect::CheckGif { .. }))
            .cloned()
            .expect("check ordered");
        let answer = job(&check).expect("answered");
        h.ev(answer);
        let got_sealed = h
            .log
            .iter()
            .any(|e| matches!(e, Effect::SealGif { name: n, .. } if n == name));
        let got_deleted = h.log.contains(&Effect::DeleteGif { name: name.into() });
        assert_eq!((got_sealed, got_deleted), (sealed, !sealed), "{name}");
    }
}

// ---------------------------------------------------------------------- P3, P6 (CHT-031 to CHT-033)

#[test]
fn the_safety_number_is_the_same_on_both_sides_and_for_a_group_in_any_order() {
    let mut h = H::ready();
    open_ben(&mut h);
    let o = h.view().open.expect("open");
    let mine = o.safety.clone().expect("number");
    assert_eq!(
        Some(mine.clone()),
        holm_data::chats::safety_number(K[BEN], K[ME])
    );
    let lines: Vec<&str> = mine.split('\n').collect();
    assert_eq!(lines.len(), 2);
    for l in lines {
        let groups: Vec<&str> = l.split(' ').collect();
        assert_eq!(groups.len(), 6);
        assert!(
            groups
                .iter()
                .all(|g| g.len() == 5 && g.bytes().all(|b| b.is_ascii_digit()))
        );
    }
    assert!(o.can_verify && o.files);
    h.ui(Intent::CopySafetyNumber {
        chat: K[BEN].into(),
    });
    assert!(
        h.log
            .iter()
            .any(|e| matches!(e, Effect::Clipboard { text, .. } if *text == mine))
    );

    let g = h.new_group("Trip", &[BEN, CAT]);
    let chat = format!("group:{g}");
    let one = view::safety(&h.s, &chat).expect("group number");
    let gr = h.s.book.0.groups.iter_mut().find(|x| x.id == g).unwrap();
    gr.members.reverse();
    assert_eq!(view::safety(&h.s, &chat), Some(one.clone()));
    // Another list gives another number (CHT-031 edge case).
    let gr = h.s.book.0.groups.iter_mut().find(|x| x.id == g).unwrap();
    gr.members.retain(|m| m.key != K[CAT]);
    assert_ne!(view::safety(&h.s, &chat), Some(one));
}

#[test]
fn the_plus_asks_beam_for_files_and_not_in_a_group() {
    let mut h = H::ready();
    h.ui(Intent::PickFiles {
        chat: K[BEN].into(),
    });
    assert_eq!(h.log, vec![Effect::PickFiles(K[BEN].into())]);
    h.log.clear();
    let g = h.new_group("Trip", &[BEN]);
    h.log.clear();
    h.ui(Intent::PickFiles {
        chat: format!("group:{g}"),
    });
    assert!(
        !h.log
            .iter()
            .any(|e| matches!(e, Effect::PickFiles(_) | Effect::Line(_)))
    );
    open_ben(&mut h);
    assert!(h.view().open.unwrap().files);
    h.ui(Intent::Open {
        chat: format!("group:{g}"),
    });
    let o = h.view().open.unwrap();
    assert!(!o.files && !o.can_verify);

    h.log.clear();
    h.ev(Event::BeamBusy(true));
    h.ui(Intent::PickFiles {
        chat: K[BEN].into(),
    });
    assert_eq!(
        h.log,
        vec![Effect::Line("Wait until the current task finishes".into())]
    );
    h.ev(Event::BeamBusy(false));
    h.log.clear();
    h.ev(Event::Settings {
        beam: false,
        popups: true,
        quick: Vec::new(),
        recent_gifs: Vec::new(),
        gif_key: None,
    });
    h.log.clear();
    h.ui(Intent::PickFiles {
        chat: K[BEN].into(),
    });
    assert_eq!(
        h.log,
        vec![Effect::Line("Turn on Beam to send files".into())]
    );
    // Nothing of it stands in the conversation (CHT-032).
    assert!(h.chat(K[BEN]).is_empty());
}

#[test]
fn chats_opens_the_page_at_the_wanted_conversation() {
    let mut h = H::ready();
    h.ev(Event::OpenWindow(Some(K[CAT].into())));
    h.ev(Event::PageShown);
    assert_eq!(h.view().open.map(|o| o.chat), Some(K[CAT].to_owned()));
}

// ---------------------------------------------------------------------- O7 (CHT-011)

#[test]
fn a_message_that_waits_eight_days_still_gets_its_own_copy() {
    let mut h = H::ready();
    let mut s = snapshot();
    s.copies = true;
    h.ev(Event::FriendsChanged(Box::new(s)));
    h.net = Net::Silent;
    h.send(BEN, "hi");
    h.settle();
    let op = h.posts()[0].0;
    let at = h.secs() + 8 * 86_400;
    h.ev(Event::Later { op, at });
    let m = h.chat(K[BEN]).pop().unwrap();
    assert_eq!(h.state_of(K[BEN], &m.id), Own::Held);
    assert!(!h.posts().iter().any(|p| p.1 == OWN));
    h.net = Net::Accept;
    h.tick(8 * 86_400 + 1);
    h.settle();
    let m = h.chat(K[BEN]).pop().unwrap();
    assert_eq!(h.state_of(K[BEN], &m.id), Own::Sent);
    let copy = h
        .posts()
        .into_iter()
        .find(|p| p.1 == OWN)
        .expect("own copy sent");
    assert_eq!(copy.2.c.as_deref(), Some(K[BEN]));
    // Its age counts from when the server took the message, so it is not past the 7 days.
    assert!(h.secs() - copy.2.t <= 604_800);
}

//! The gatekeeper's bookkeeping (`relay.md` G2 to G4, C2): sliding windows with the reserve of *Limits*, the class
//! shares, the pauses after a 429 and the stops. Pure: every call is given the time, so tests run on a fake clock.
use std::collections::{HashMap, VecDeque};

use holm_wire::relay::{TopicKind, limits, refusal_text, topic_kind};

const MIN: u64 = 60_000;
const HOUR: u64 = 3_600_000;
const DAY: u64 = 86_400_000;
const MAX_PAUSE: u64 = 4 * HOUR;

/// *Limits*: 20 % below every relay limit, rounded down.
pub const fn reserved(limit: u32) -> u32 {
    limit * 4 / 5
}

/// `PaceClass` of the *Pacing table*; the name is the stored `Pace.Kind`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Class {
    Chat,
    Offer,
    Profile,
    Stranger,
    Answer,
    Presence,
    Hello,
}

impl Class {
    pub fn name(self) -> &'static str {
        match self {
            Class::Chat => "chat",
            Class::Offer => "offer",
            Class::Profile => "profile",
            Class::Stranger => "stranger",
            Class::Answer => "answer",
            Class::Presence => "presence",
            Class::Hello => "hello",
        }
    }
    /// G2 column *Share*, in percent (*proposal*).
    pub fn share(self) -> u32 {
        match self {
            Class::Chat => 100,
            Class::Offer => 90,
            Class::Profile | Class::Stranger | Class::Answer => 75,
            Class::Presence | Class::Hello => 50,
        }
    }
}

/// What a pause covers (G3); stored as text in `RelayPauses`.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Scope {
    Topic(String),
    New,
    All,
    Follow,
}

impl Scope {
    pub fn text(&self) -> String {
        match self {
            Scope::Topic(t) => format!("topic:{t}"),
            Scope::New => "new".into(),
            Scope::All => "all".into(),
            Scope::Follow => "follow".into(),
        }
    }
    pub fn parse(s: &str) -> Option<Scope> {
        match s {
            "new" => Some(Scope::New),
            "all" => Some(Scope::All),
            "follow" => Some(Scope::Follow),
            _ => s
                .strip_prefix("topic:")
                .filter(|t| topic_kind(t).is_some())
                .map(|t| Scope::Topic(t.into())),
        }
    }
}

/// The three request kinds; a G4 stop holds one of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Post,
    Poll,
    Follow,
}

/// One request the gatekeeper is asked to let through.
#[derive(Clone, Copy, Debug)]
pub enum Ask<'a> {
    Post {
        topic: &'a str,
        live: bool,
        class: Class,
    },
    Poll {
        topic: &'a str,
    },
    Follow {
        inbox: &'a str,
    },
}

impl Ask<'_> {
    fn kind(&self) -> Kind {
        match self {
            Ask::Post { .. } => Kind::Post,
            Ask::Poll { .. } => Kind::Poll,
            Ask::Follow { .. } => Kind::Follow,
        }
    }
    fn topic(&self) -> &str {
        match self {
            Ask::Post { topic, .. } | Ask::Poll { topic } => topic,
            Ask::Follow { inbox } => inbox,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Permit {
    Go,
    /// Not before `at` (Mono ms); `scope` is set when a pause holds it, not the windows.
    Later {
        at: u64,
        scope: Option<Scope>,
    },
    /// Stopped by G4.
    Stopped,
    /// Cut off (C2): posts and polls count as offline.
    CutOff,
}

/// What an answer means (G3).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    Posted,
    /// A 429: the pause that started, until `at`.
    Later {
        at: u64,
        scope: Scope,
    },
    Stopped,
    /// 401 (Q1 on the own inbox; a `Status` elsewhere).
    Unauthorized,
    Status(u16),
    Network,
}

#[derive(Clone, Debug)]
struct Sent {
    at: u64,
    topic: Option<String>,
    /// `None`: no note; seeded entries count as kept and as live.
    kept: bool,
    live: bool,
    note: bool,
    card: bool,
    read: bool,
    opening: bool,
    new_topic: bool,
}

/// The 2.9 texts that mark a refusal as the relay's own (G3 row "malformed").
const RELAY_TEXTS: [&str; 8] = [
    "not a Holm note",
    "only polling: use /ws to follow",
    "Holm clients only",
    "no such inbox",
    "not here",
    "invites use polling: /json?poll=1",
    "note too large",
    "a WebSocket only",
];

#[derive(Default)]
pub struct Gate {
    sent: VecDeque<Sent>,
    /// Topic → last use (24 h).
    topics: HashMap<String, u64>,
    pauses: HashMap<Scope, u64>,
    /// Doubling step of a scope refused again before an acceptance.
    steps: HashMap<Scope, u32>,
    stopped: Vec<Kind>,
    cut_off: bool,
    last_cut_opening: Option<u64>,
}

impl Gate {
    pub fn new() -> Self {
        Self::default()
    }

    /// `SeedGate`: the last 24 h of `Pace` (time, topic) and the stored pauses, both in Mono ms.
    pub fn seed(&mut self, sent: &[(u64, String)], pauses: &[(Scope, u64)]) {
        let mut sent = sent.to_vec();
        sent.sort_by_key(|s| s.0);
        for (at, topic) in sent {
            let t = self.topics.entry(topic.clone()).or_insert(at);
            *t = (*t).max(at);
            self.sent.push_back(Sent {
                at,
                topic: Some(topic),
                kept: true,
                live: true,
                note: true,
                card: false,
                read: false,
                opening: false,
                new_topic: false,
            });
        }
        let mut v: Vec<_> = self.sent.drain(..).collect();
        v.sort_by_key(|s| s.at);
        self.sent = v.into();
        for (scope, until) in pauses {
            let p = self.pauses.entry(scope.clone()).or_insert(0);
            *p = (*p).max(*until);
        }
    }

    /// `SetCutOff` (C2).
    pub fn set_cut_off(&mut self, on: bool) {
        self.cut_off = on;
        if !on {
            self.last_cut_opening = None;
        }
    }

    pub fn is_stopped(&self, kind: Kind) -> bool {
        self.stopped.contains(&kind)
    }

    /// The pauses still running, for `RelayPauses`.
    pub fn pauses(&self, now: u64) -> Vec<(Scope, u64)> {
        self.pauses
            .iter()
            .filter(|(_, u)| **u > now)
            .map(|(s, u)| (s.clone(), *u))
            .collect()
    }

    fn prune(&mut self, now: u64) {
        while self.sent.front().is_some_and(|s| s.at + HOUR <= now) {
            self.sent.pop_front();
        }
        self.topics.retain(|_, t| *t + DAY > now);
        self.pauses.retain(|_, u| *u > now);
    }

    fn is_new(&self, topic: &str) -> bool {
        !self.topics.contains_key(topic)
    }

    /// G2 to G4 and C2: take a permit. On `Go` the request is counted at once, whatever the answer.
    pub fn permit(&mut self, ask: Ask, now: u64) -> Permit {
        self.prune(now);
        let kind = ask.kind();
        if self.is_stopped(kind) {
            return Permit::Stopped;
        }
        if self.cut_off {
            match kind {
                Kind::Follow => {
                    if let Some(last) = self.last_cut_opening
                        && last + HOUR > now
                    {
                        return Permit::Later {
                            at: last + HOUR,
                            scope: None,
                        };
                    }
                }
                _ => return Permit::CutOff,
            }
        }
        let topic = ask.topic().to_owned();
        let new = self.is_new(&topic);
        // pauses of G3
        let mut scopes = vec![Scope::All, Scope::Topic(topic.clone())];
        if new {
            scopes.push(Scope::New);
        }
        if kind == Kind::Follow {
            scopes.push(Scope::Follow);
        }
        if let Some((s, at)) = scopes
            .iter()
            .filter_map(|s| self.pauses.get(s).map(|u| (s.clone(), *u)))
            .max_by_key(|p| p.1)
        {
            return Permit::Later { at, scope: Some(s) };
        }
        // windows of G2
        let share = match ask {
            Ask::Post { class, .. } => class.share(),
            _ => 100,
        };
        let cap = |limit: u32| reserved(limit) * share / 100;
        let card = topic_kind(&topic) == Some(TopicKind::Invite) && kind == Kind::Post;
        let live = matches!(ask, Ask::Post { live: true, .. });
        let t = Some(topic.as_str());
        let mut waits: Vec<Option<u64>> =
            vec![self.wait(MIN, cap(limits::REQUESTS_ADDRESS_MINUTE), now, |_| true)];
        match kind {
            Kind::Post => {
                waits.push(
                    self.wait(MIN, cap(limits::NOTES_ADDRESS_TOPIC_MINUTE), now, |s| {
                        s.note && s.topic.as_deref() == t
                    }),
                );
                waits.push(self.wait(MIN, cap(limits::NOTES_ADDRESS_MINUTE), now, |s| s.note));
                if card {
                    // V1: the share does not apply to this window
                    waits.push(self.wait(
                        HOUR,
                        reserved(limits::CARDS_ADDRESS_INVITE_HOUR),
                        now,
                        |s| (s.card || s.kept) && s.note && s.topic.as_deref() == t,
                    ));
                } else if live {
                    waits.push(
                        self.wait(HOUR, cap(limits::LIVE_ADDRESS_INBOX_HOUR), now, |s| {
                            s.live && s.topic.as_deref() == t
                        }),
                    );
                } else {
                    waits.push(
                        self.wait(HOUR, cap(limits::KEPT_ADDRESS_INBOX_HOUR), now, |s| {
                            s.kept && s.topic.as_deref() == t
                        }),
                    );
                }
            }
            Kind::Poll => {
                waits.push(self.wait(MIN, cap(limits::READS_ADDRESS_MINUTE), now, |s| s.read));
            }
            Kind::Follow => {
                waits.push(self.wait(MIN, cap(limits::READS_ADDRESS_MINUTE), now, |s| s.read));
                waits.push(
                    self.wait(MIN, cap(limits::WS_OPENINGS_ADDRESS_MINUTE), now, |s| {
                        s.opening
                    }),
                );
            }
        }
        if new {
            waits.push(
                self.wait(HOUR, cap(limits::NEW_TOPICS_ADDRESS_HOUR), now, |s| {
                    s.new_topic
                }),
            );
        }
        if let Some(at) = waits.into_iter().flatten().max() {
            return Permit::Later { at, scope: None };
        }
        self.sent.push_back(Sent {
            at: now,
            topic: Some(topic.clone()),
            kept: kind == Kind::Post && !live,
            live: kind == Kind::Post && live,
            note: kind == Kind::Post,
            card,
            read: kind != Kind::Post,
            opening: kind == Kind::Follow,
            new_topic: new,
        });
        self.topics.insert(topic, now);
        if self.cut_off && kind == Kind::Follow {
            self.last_cut_opening = Some(now);
        }
        Permit::Go
    }

    /// When one more entry fits a window of `len` holding at most `cap`; `None`: it fits now.
    fn wait(&self, len: u64, cap: u32, now: u64, f: impl Fn(&Sent) -> bool) -> Option<u64> {
        let times: Vec<u64> = self
            .sent
            .iter()
            .filter(|s| s.at + len > now && f(s))
            .map(|s| s.at)
            .collect();
        let cap = cap as usize;
        if times.len() < cap {
            return None;
        }
        // that many must leave the window first
        Some(times[times.len() - cap] + len)
    }

    /// G3: count an answer. `status` is `None` for no answer in 20 s or a network error; `body` is the answer's
    /// body as read (at most 4 KiB).
    pub fn answer(&mut self, ask: Ask, status: Option<u16>, body: &[u8], now: u64) -> Outcome {
        let kind = ask.kind();
        let topic = ask.topic().to_owned();
        let Some(status) = status else {
            return Outcome::Network;
        };
        if (200..300).contains(&status) {
            self.steps.remove(&Scope::All);
            self.steps.remove(&Scope::Topic(topic));
            self.steps.remove(&Scope::New);
            if kind == Kind::Follow {
                self.steps.remove(&Scope::Follow);
            }
            return Outcome::Posted;
        }
        let text = refusal_text(body);
        let text = text.as_deref().unwrap_or("");
        match status {
            429 => {
                let (scope, secs) = if text.contains("from this address to this inbox") {
                    let long = text.contains("kept") || text.contains("live");
                    (Scope::Topic(topic), if long { 3600 } else { 60 })
                } else if text.contains("this inbox takes no more notes") {
                    (Scope::Topic(topic), 60)
                } else if text.contains("too many new inboxes") {
                    (Scope::New, 3600)
                } else if text.contains("too many followers") {
                    (Scope::Follow, 3600)
                } else {
                    (Scope::All, 60)
                };
                let step = self.steps.entry(scope.clone()).or_insert(0);
                let dur = ((secs * 1000) << (*step).min(16)).min(MAX_PAUSE);
                *step += 1;
                let until = self.pauses.entry(scope.clone()).or_insert(0);
                *until = (*until).max(now + dur);
                Outcome::Later { at: *until, scope }
            }
            400 | 403 | 404 | 405 | 413 | 426 if RELAY_TEXTS.contains(&text) => {
                if !self.stopped.contains(&kind) {
                    self.stopped.push(kind);
                }
                Outcome::Stopped
            }
            401 => Outcome::Unauthorized,
            n => Outcome::Status(n),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const INBOX: &str = "wnf-abcdefghijklmnopqrstuvwxyz";
    const INBOX2: &str = "wnf-bbcdefghijklmnopqrstuvwxyz";
    const INVITE: &str = "holm-inv-abcdefghijklmnopqrst";

    fn post(topic: &str, class: Class) -> Ask<'_> {
        Ask::Post {
            topic,
            live: false,
            class,
        }
    }

    fn refusal(code: u16, text: &str) -> Vec<u8> {
        format!("{{\"code\":{code},\"error\":\"{text}\"}}\n").into_bytes()
    }

    #[test]
    fn reserve_is_a_fifth_rounded_down() {
        assert_eq!(reserved(20), 16);
        assert_eq!(reserved(100), 80);
        assert_eq!(reserved(180), 144);
        assert_eq!(reserved(6), 4);
        assert_eq!(reserved(120), 96);
        assert_eq!(reserved(60), 48);
        assert_eq!(reserved(30), 24);
        assert_eq!(reserved(300), 240);
    }

    /// T4, first half: 25 notes to one inbox in one minute: 16 leave, the rest wait and leave later.
    #[test]
    fn sixteen_a_minute_to_one_topic() {
        let mut g = Gate::new();
        let mut gone = 0;
        let mut later = vec![];
        for i in 0..25u64 {
            match g.permit(post(INBOX, Class::Chat), 1_000 + i * 100) {
                Permit::Go => gone += 1,
                Permit::Later { at, scope: None } => later.push(at),
                p => panic!("{p:?}"),
            }
        }
        assert_eq!(gone, 16);
        assert_eq!(later.len(), 9);
        // the first window place frees when the first note is a minute old
        assert_eq!(later[0], 1_000 + MIN);
        // they all leave later, none lost
        let mut now = 1_000 + MIN;
        let mut left = 9;
        while left > 0 {
            if g.permit(post(INBOX, Class::Chat), now) == Permit::Go {
                left -= 1;
            }
            now += 100;
        }
    }

    #[test]
    fn class_shares_of_a_window() {
        let mut g = Gate::new();
        // presence: 50 % of 16
        let n = (0..20)
            .filter(|i| {
                g.permit(
                    Ask::Post {
                        topic: INBOX,
                        live: true,
                        class: Class::Presence,
                    },
                    10 + i,
                ) == Permit::Go
            })
            .count();
        assert_eq!(n, 8);
        // chat still has room up to 16
        let n = (0..20)
            .filter(|i| g.permit(post(INBOX, Class::Chat), 100 + i) == Permit::Go)
            .count();
        assert_eq!(n, 8);
    }

    #[test]
    fn new_topics_sixteen_an_hour_profile_twelve() {
        let mut g = Gate::new();
        let topics: Vec<String> = (0..20)
            .map(|i| {
                format!(
                    "wnf-{}",
                    "a".repeat(24)
                        + &format!("{}{}", (b'a' + i / 8) as char, (b'a' + i % 8) as char)
                )
            })
            .collect();
        let n = topics
            .iter()
            .enumerate()
            .filter(|(i, t)| g.permit(post(t, Class::Profile), (*i as u64) * 5_000) == Permit::Go)
            .count();
        assert_eq!(n, 12);
        // a known topic is not new
        assert_eq!(
            g.permit(post(&topics[0], Class::Profile), 200_000),
            Permit::Go
        );
    }

    #[test]
    fn cards_four_an_hour_to_one_invite() {
        let mut g = Gate::new();
        let n = (0..6)
            .filter(|i| g.permit(post(INVITE, Class::Profile), i * 61_000) == Permit::Go)
            .count();
        assert_eq!(n, 4);
    }

    #[test]
    fn follow_openings_and_reads() {
        let mut g = Gate::new();
        let n = (0..30)
            .filter(|i| g.permit(Ask::Follow { inbox: INBOX }, *i) == Permit::Go)
            .count();
        assert_eq!(n, 24);
        let n = (0..30)
            .filter(|i| g.permit(Ask::Poll { topic: INVITE }, 100 + *i) == Permit::Go)
            .count();
        assert_eq!(n, 24, "reads and openings share 48");
    }

    /// T4, second half: each 429 text pauses exactly its scope, across a restart too.
    #[test]
    fn each_429_pauses_its_scope() {
        let cases = [
            (
                "too many notes from this address to this inbox",
                Scope::Topic(INBOX.into()),
                60,
            ),
            (
                "too many kept notes from this address to this inbox",
                Scope::Topic(INBOX.into()),
                3600,
            ),
            (
                "too many live notes from this address to this inbox",
                Scope::Topic(INBOX.into()),
                3600,
            ),
            (
                "this inbox takes no more notes this minute",
                Scope::Topic(INBOX.into()),
                60,
            ),
            ("too many new inboxes, wait an hour", Scope::New, 3600),
            ("too many followers", Scope::Follow, 3600),
            ("too many notes, wait a minute", Scope::All, 60),
            ("too many requests, wait a minute", Scope::All, 60),
            (
                "too many WebSocket connections, wait a minute",
                Scope::All,
                60,
            ),
        ];
        for (text, scope, secs) in cases {
            let mut g = Gate::new();
            assert_eq!(g.permit(post(INBOX, Class::Chat), 0), Permit::Go);
            let out = g.answer(post(INBOX, Class::Chat), Some(429), &refusal(429, text), 0);
            assert_eq!(
                out,
                Outcome::Later {
                    at: secs * 1000,
                    scope: scope.clone()
                },
                "{text}"
            );
            // another inbox that is known
            g.topics.insert(INBOX2.into(), 0);
            let other = g.permit(post(INBOX2, Class::Chat), 10);
            let same = g.permit(post(INBOX, Class::Chat), 10);
            let follow = g.permit(Ask::Follow { inbox: INBOX2 }, 10);
            match &scope {
                Scope::Topic(_) => {
                    assert!(matches!(same, Permit::Later { .. }));
                    assert_eq!(other, Permit::Go);
                }
                Scope::All => {
                    assert!(matches!(same, Permit::Later { .. }));
                    assert!(matches!(other, Permit::Later { .. }));
                    assert!(matches!(follow, Permit::Later { .. }));
                }
                Scope::Follow => {
                    assert_eq!(same, Permit::Go);
                    assert!(matches!(follow, Permit::Later { .. }));
                }
                Scope::New => {
                    assert_eq!(same, Permit::Go);
                    let fresh = "wnf-zzzzzzzzzzzzzzzzzzzzzzzzzz";
                    assert!(matches!(
                        g.permit(post(fresh, Class::Chat), 10),
                        Permit::Later { .. }
                    ));
                }
            }
            // restart: the stored pause seeds a new gate
            let stored = g.pauses(10);
            let mut h = Gate::new();
            h.seed(&[(0, INBOX.into()), (0, INBOX2.into())], &stored);
            let again = match &scope {
                Scope::Follow => h.permit(Ask::Follow { inbox: INBOX }, 20),
                Scope::New => h.permit(post("wnf-zzzzzzzzzzzzzzzzzzzzzzzzzz", Class::Chat), 20),
                _ => h.permit(post(INBOX, Class::Chat), 20),
            };
            assert_eq!(
                again,
                Permit::Later {
                    at: secs * 1000,
                    scope: Some(scope)
                },
                "{text}"
            );
        }
    }

    #[test]
    fn refused_again_doubles_up_to_four_hours_and_acceptance_resets() {
        let mut g = Gate::new();
        let body = refusal(429, "too many notes, wait a minute");
        let mut now = 0;
        let mut durs = vec![];
        for _ in 0..12 {
            match g.answer(post(INBOX, Class::Chat), Some(429), &body, now) {
                Outcome::Later { at, .. } => {
                    durs.push(at - now);
                    now = at;
                }
                o => panic!("{o:?}"),
            }
        }
        assert_eq!(&durs[..4], &[60_000, 120_000, 240_000, 480_000]);
        assert_eq!(*durs.last().unwrap(), MAX_PAUSE);
        g.answer(post(INBOX, Class::Chat), Some(200), b"", now);
        let Outcome::Later { at, .. } = g.answer(post(INBOX, Class::Chat), Some(429), &body, now)
        else {
            panic!()
        };
        assert_eq!(at - now, 60_000);
    }

    #[test]
    fn malformed_stops_that_kind_only() {
        let mut g = Gate::new();
        assert_eq!(
            g.answer(
                post(INBOX, Class::Chat),
                Some(400),
                &refusal(400, "not a Holm note"),
                0
            ),
            Outcome::Stopped
        );
        assert_eq!(g.permit(post(INBOX, Class::Chat), 1), Permit::Stopped);
        assert_eq!(g.permit(Ask::Poll { topic: INVITE }, 1), Permit::Go);
        assert_eq!(g.permit(Ask::Follow { inbox: INBOX }, 1), Permit::Go);
        // a 403 a company proxy wrote is a plain status, no stop
        let mut g = Gate::new();
        assert_eq!(
            g.answer(
                Ask::Poll { topic: INVITE },
                Some(403),
                b"<html>blocked</html>",
                0
            ),
            Outcome::Status(403)
        );
        assert_eq!(g.permit(Ask::Poll { topic: INVITE }, 1), Permit::Go);
        assert_eq!(
            g.answer(Ask::Poll { topic: INVITE }, Some(503), b"", 0),
            Outcome::Status(503)
        );
        assert_eq!(
            g.answer(Ask::Poll { topic: INVITE }, Some(302), b"", 0),
            Outcome::Status(302)
        );
        assert_eq!(
            g.answer(Ask::Poll { topic: INVITE }, None, b"", 0),
            Outcome::Network
        );
        assert_eq!(
            g.answer(
                Ask::Follow { inbox: INBOX },
                Some(401),
                &refusal(401, "unauthorized"),
                0
            ),
            Outcome::Unauthorized
        );
    }

    #[test]
    fn cut_off_lets_one_opening_an_hour_and_no_post() {
        let mut g = Gate::new();
        g.set_cut_off(true);
        assert_eq!(g.permit(post(INBOX, Class::Chat), 0), Permit::CutOff);
        assert_eq!(g.permit(Ask::Poll { topic: INVITE }, 0), Permit::CutOff);
        assert_eq!(g.permit(Ask::Follow { inbox: INBOX }, 0), Permit::Go);
        assert_eq!(
            g.permit(Ask::Follow { inbox: INBOX }, 1000),
            Permit::Later {
                at: HOUR,
                scope: None
            }
        );
        assert_eq!(g.permit(Ask::Follow { inbox: INBOX }, HOUR), Permit::Go);
        g.set_cut_off(false);
        assert_eq!(g.permit(post(INBOX, Class::Chat), HOUR + 1), Permit::Go);
    }

    #[test]
    fn seeded_notes_count_as_kept_and_live() {
        let mut g = Gate::new();
        let sent: Vec<_> = (0..16).map(|i| (i, INBOX.to_string())).collect();
        g.seed(&sent, &[]);
        assert!(matches!(
            g.permit(post(INBOX, Class::Chat), 100),
            Permit::Later { .. }
        ));
        assert!(matches!(
            g.permit(
                Ask::Post {
                    topic: INBOX,
                    live: true,
                    class: Class::Chat
                },
                100
            ),
            Permit::Later { .. }
        ));
    }

    #[test]
    fn scope_text_round_trip() {
        for s in [
            Scope::New,
            Scope::All,
            Scope::Follow,
            Scope::Topic(INBOX.into()),
        ] {
            assert_eq!(Scope::parse(&s.text()), Some(s));
        }
        assert_eq!(Scope::parse("topic:bad"), None);
    }
}

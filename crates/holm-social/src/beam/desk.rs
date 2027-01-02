//! The rest of the Desk (`transfer.md` *Desk state*): the receiver's side of the slot (R.1 to R.8 as the Desk sees
//! them), the question and its cards, automatic noes and the shared `declines` count (A), missed lines (A.3), own
//! repeats (R.2 step 2), codes (K) and the meeting's end as the receiver shows it (M.6, M.7). The Desk only decides:
//! `Out` names the effects, facts, cards and timers; times are the core's monotonic milliseconds.

use super::slot::{Event as SE, Slot, State};
use holm_base::safety::{Entry, is_dangerous};
use holm_wire::transfer::{Offer, find_beam_code, safe_name, shown_sender};
use std::collections::{BTreeMap, HashSet};

const SEC: u64 = 1000;
/// R.1: a `files` note older than this is worthless; own repeats are remembered as long.
const NOTE_AGE: u64 = 45 * SEC;
/// R.1: the sender's clock may be at most 5 minutes ahead.
const AHEAD: u64 = 5 * 60 * SEC;
/// R.3: the question.
const QUESTION: u64 = 60 * SEC;
/// R.3, CAL-001: *Cancel* does nothing this long after an accept.
const GUARD: u64 = 600;
/// M.4: the receiver's waits.
pub const WAIT_FRIEND: u64 = 25 * SEC;
pub const WAIT_CODE: u64 = 3 * 60 * SEC;
/// R.5: free space margin.
const MARGIN: u64 = 50 * 1024 * 1024;
/// A: automatic noes at once.
const DECLINES: u8 = 2;

/// Who offers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum From {
    Friend {
        key: String,
        name: String,
    },
    Own {
        device: String,
        name: String,
    },
    Lan {
        conn: u64,
        address: String,
        check_code: String,
    },
    Code,
}

/// How the receiver's Session meets.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Meeter {
    Transit { secret: [u8; 16], wait: u64 },
    LanAccepted { conn: u64 },
}

/// The end of a Session as the Desk reads it (`Ended { end }`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum End {
    Received,
    BadOffer,
    SenderCancelled,
    Cancelled,
    /// The S10 line, e.g. `Error HM-R03 · …`.
    Failed(String),
    NobodyCame {
        reached_relay: bool,
    },
    AddressRefused,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    BeamOn(bool),
    /// `PermitChanged`: writing is allowed.
    Permit(bool),
    CallsBusy(bool),
    NotchCanShow(bool),
    /// Fact `AcceptClicked` from streams and calls.
    AcceptClicked,
    /// An opened `files` note (R.1). `sent_at` and `now_wall` in wall milliseconds.
    FilesNote {
        from: From,
        secret: [u8; 16],
        sent_at: i64,
        now_wall: i64,
        ticket: u64,
    },
    /// Nearby's checked connection with its Offer (R.1).
    LanOffer {
        conn: u64,
        address: String,
        check_code: String,
        offer: Offer,
    },
    /// `ClipboardCode(text)` of `tools.md` (K.2).
    ClipboardCode(String),
    /// Intent `ReceiveWithCode` (K.3) and the clipboard's answer.
    ReceiveWithCode,
    ClipboardText(Option<String>),
    /// Codes made by this run's sends (K.1).
    OwnCode(String),
    CardShown {
        id: u64,
        sound: bool,
    },
    CardRefused {
        id: u64,
    },
    /// `n`: the button's place (0 first).
    CardAnswered {
        id: u64,
        n: u8,
    },
    CardTimedOut {
        id: u64,
    },
    /// `Phase(Met)`: the relay paired this try. It says nothing of the partner (M.7).
    Met {
        op: u64,
    },
    /// `Phase(Asked(offer))`: the checked Offer.
    Asked {
        op: u64,
        offer: Offer,
    },
    DownloadsFolder {
        op: u64,
        path: Option<String>,
    },
    FreeSpace {
        op: u64,
        bytes: Option<u64>,
    },
    /// `Written` or `SaveFailed` of the `Partial` save: either goes on (R.5).
    PartialSaved {
        op: u64,
    },
    Progress {
        op: u64,
        bytes: u64,
        total: u64,
    },
    Received {
        op: u64,
        saved: Vec<String>,
    },
    Checked {
        op: u64,
        dangerous: bool,
    },
    Ended {
        op: u64,
        end: End,
    },
    /// Streams and calls ask for a place of `declines`; `ReturnDecline` gives one back.
    TakeDecline,
    ReturnDecline,
    QuestionEnd,
}

/// Card kinds of `notch-cards.md`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Transfer,
    FileOffer,
    CodeOffer,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Card {
    pub id: u64,
    pub kind: Kind,
    pub title: String,
    pub line: String,
    pub percent: Option<u8>,
    pub buttons: Vec<&'static str>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Out {
    /// `Relay::Done(ticket)`, in the same call as the note.
    RelayDone(u64),
    Start {
        op: u64,
        meeter: Meeter,
        auto_no: bool,
        text_to_memory: bool,
    },
    Answer {
        op: u64,
        yes: bool,
        folder: Option<String>,
    },
    Stop(u64),
    Cancel(u64),
    Downloads(u64),
    FreeSpace {
        op: u64,
        folder: String,
    },
    /// Add `{ Folder, Token, Since }` to `Partial` and save `holm3.json` at once.
    AddPartial {
        op: u64,
        folder: String,
    },
    Check {
        op: u64,
        paths: Vec<String>,
    },
    ReadClipboard,
    NearbyDrop(u64),
    NearbyDeclined(String),
    /// Fact `OfferDeclined(key)`: the friend's pause of BEA-012.
    OfferDeclined(String),
    AcceptClicked,
    DeclineGranted(bool),
    Busy(bool),
    Card(Card),
    CardDone(u64),
    /// A `TransferLine` popout.
    Line(String),
    Chime,
    ArmQuestion(u64),
    DisarmQuestion,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Meeting,
    WaitOffer,
    Asking,
    Checking,
    Receiving,
    Finishing,
}

#[derive(Clone, Debug)]
struct Incoming {
    op: u64,
    card: u64,
    from: From,
    meeter: Meeter,
    phase: Phase,
    offer: Option<Offer>,
    shown: bool,
    sound: bool,
    folder: Option<String>,
    text: bool,
    ended: bool,
    danger: Option<bool>,
}

/// The Desk's receiving half, with the `Slot` of the whole app.
#[derive(Debug)]
pub struct Desk {
    pub slot: Slot,
    pub on: bool,
    pub permit: bool,
    pub calls_busy: bool,
    pub notch_can_show: bool,
    /// Setting `BeamText`.
    pub beam_text: bool,
    /// A card is on the notch (K.2).
    pub card_showing: bool,
    pub declines: u8,
    /// Automatic noes of this Desk running: op → a place of `declines`.
    auto: HashSet<u64>,
    repeats: BTreeMap<[u8; 16], u64>,
    /// Sender → shown name, in first-seen order (A.3).
    missed: Vec<(String, String)>,
    own_codes: HashSet<String>,
    last_code_offered: Option<String>,
    code_card: Option<u64>,
    reading_code: bool,
    last_accept: Option<u64>,
    incoming: Option<Incoming>,
    next: u64,
}

impl Default for Desk {
    fn default() -> Self {
        Desk {
            slot: Slot::default(),
            on: true,
            permit: true,
            calls_busy: false,
            notch_can_show: true,
            beam_text: true,
            card_showing: false,
            declines: 0,
            auto: HashSet::new(),
            repeats: BTreeMap::new(),
            missed: Vec::new(),
            own_codes: HashSet::new(),
            last_code_offered: None,
            code_card: None,
            reading_code: false,
            last_accept: None,
            incoming: None,
            next: 1,
        }
    }
}

/// 2.10.1 sizes: `B` below 1024, `KB` and `MB` with at most one decimal, `GB` with at most two (R.3).
pub fn size_text(b: u64) -> String {
    let trim = |v: f64, d: usize| {
        let s = format!("{v:.d$}");
        if s.contains('.') {
            s.trim_end_matches('0').trim_end_matches('.').to_string()
        } else {
            s
        }
    };
    let k = 1024f64;
    let f = b as f64;
    if b < 1024 {
        format!("{b} B")
    } else if f < k * k {
        format!("{} KB", trim(f / k, 1))
    } else if f < k * k * k {
        format!("{} MB", trim(f / k / k, 1))
    } else {
        format!("{} GB", trim(f / k / k / k, 2))
    }
}

fn cut(s: &str, n: usize) -> String {
    let mut c = s.chars();
    let head: String = c.by_ref().take(n).collect();
    if c.next().is_some() {
        format!("{head}…")
    } else {
        head
    }
}

fn names(o: &Offer) -> Vec<String> {
    o.files
        .iter()
        .map(|f| safe_name(f.name.as_deref()))
        .collect()
}

/// R.3: `name · size` or `name +n more · size`.
pub fn summary(o: &Offer) -> String {
    let n = names(o);
    let total: i64 = o.files.iter().map(|f| f.size.max(0)).sum();
    let first = n.first().cloned().unwrap_or_default();
    let name = if n.len() > 1 {
        format!("{first} +{} more", n.len() - 1)
    } else {
        first
    };
    format!("{name} · {}", size_text(total as u64))
}

/// S11 rules 1 to 3 on a safe name (no bytes are known yet).
fn dangerous(name: &str) -> bool {
    is_dangerous(name, Entry::File(Some(b"")), true)
}

impl Desk {
    fn id(&mut self) -> u64 {
        let i = self.next;
        self.next += 1;
        i
    }

    fn who(&self, from: &From, offer: Option<&Offer>) -> String {
        match from {
            From::Friend { name, .. } | From::Own { name, .. } => name.clone(),
            From::Lan { .. } => format!(
                "{} (LAN)",
                shown_sender(offer.and_then(|o| o.sender.as_deref()))
            ),
            From::Code => shown_sender(offer.and_then(|o| o.sender.as_deref())),
        }
    }

    fn missed_key(from: &From, name: &str) -> String {
        match from {
            From::Friend { key, .. } => key.clone(),
            From::Own { device, .. } => device.clone(),
            _ => name.to_string(),
        }
    }

    /// A.1: an automatic no, or nothing when two run; A.3 counts the sender either way.
    fn auto_no(&mut self, from: From, meeter: Meeter, name: String, out: &mut Vec<Out>) {
        let key = Self::missed_key(&from, &name);
        if !self.missed.iter().any(|(k, _)| *k == key) {
            self.missed.push((key, name));
        }
        if self.declines >= DECLINES {
            if let Meeter::LanAccepted { conn } = meeter {
                out.push(Out::NearbyDrop(conn));
            }
        } else {
            self.declines += 1;
            let op = self.id();
            self.auto.insert(op);
            out.push(Out::Start {
                op,
                meeter,
                auto_no: true,
                text_to_memory: false,
            });
        }
        self.show_missed(out);
    }

    fn show_missed(&mut self, out: &mut Vec<Out>) {
        if self.notch_can_show {
            for (_, name) in self.missed.drain(..) {
                out.push(Out::Line(format!("{name} wanted to send you something")));
            }
        }
    }

    fn card(
        &self,
        inc: &Incoming,
        title: String,
        line: String,
        percent: Option<u8>,
        buttons: Vec<&'static str>,
    ) -> Out {
        let kind = match (&inc.from, inc.phase) {
            (From::Code, _) => Kind::Transfer,
            (_, Phase::Meeting | Phase::WaitOffer | Phase::Asking | Phase::Checking) => {
                Kind::FileOffer
            }
            _ => Kind::Transfer,
        };
        Out::Card(Card {
            id: inc.card,
            kind,
            title,
            line,
            percent,
            buttons,
        })
    }

    fn meeting_card(&self, inc: &Incoming) -> Out {
        match &inc.from {
            From::Code => self.card(
                inc,
                "Connecting…".into(),
                "Waiting for the sender".into(),
                None,
                vec!["Cancel"],
            ),
            f => {
                let who = self.who(f, None);
                self.card(
                    inc,
                    format!("{who} is sending you something"),
                    "Connecting…".into(),
                    None,
                    vec!["Cancel"],
                )
            }
        }
    }

    fn question_card(&self, inc: &Incoming) -> Out {
        let o = inc.offer.as_ref().expect("question has an offer");
        let who = self.who(&inc.from, Some(o));
        let mut parts = Vec::new();
        if let Some(d) = names(o).into_iter().find(|n| dangerous(n)) {
            parts.push(format!("Includes a program: {}", cut(&d, 24)));
        }
        if let From::Lan { check_code, .. } = &inc.from {
            parts.push("Nearby, not verified".into());
            parts.push(format!("Code {check_code}"));
        }
        if inc.text {
            parts.push("Copy it to your clipboard?".into());
            return self.card(
                inc,
                format!("Text from {who}"),
                parts.join(" · "),
                None,
                vec!["Copy", "Decline"],
            );
        }
        parts.push(summary(o));
        self.card(
            inc,
            format!("{who} wants to send you"),
            parts.join(" · "),
            None,
            vec!["Accept", "Decline"],
        )
    }

    /// Replaces the receiver's card by a result card: `CardDone`, then the new one (cards 4.7).
    fn result(&mut self, title: String, line: String, out: &mut Vec<Out>) {
        let Some(inc) = self.incoming.take() else {
            return;
        };
        out.push(Out::DisarmQuestion);
        out.push(Out::CardDone(inc.card));
        let id = self.id();
        out.push(Out::Card(Card {
            id,
            kind: Kind::Transfer,
            title,
            line,
            percent: None,
            buttons: vec!["OK"],
        }));
        self.free(out);
    }

    fn free(&mut self, out: &mut Vec<Out>) {
        self.incoming = None;
        let late = self.slot.late;
        self.slot = Slot::default();
        self.slot.late = late;
        out.push(Out::Busy(false));
    }

    /// R.2 step 4: claim the slot and ask for the card; the Session starts at `CardShown`.
    fn claim(&mut self, from: From, meeter: Meeter, offer: Option<Offer>, out: &mut Vec<Out>) {
        let lan = matches!(from, From::Lan { .. });
        self.slot.on(SE::IncomingOffer { ok: true, lan });
        out.push(Out::Busy(true));
        if let Some(c) = self.code_card.take() {
            out.push(Out::CardDone(c));
        }
        let op = self.id();
        let card = self.id();
        let text = offer.as_ref().is_some_and(|o| o.text) && self.beam_text;
        let mut inc = Incoming {
            op,
            card,
            from,
            meeter,
            phase: Phase::Meeting,
            offer,
            shown: false,
            sound: false,
            folder: None,
            text,
            ended: false,
            danger: None,
        };
        let c = if inc.offer.is_some() {
            // LAN: the Offer is already read; the first card is the question.
            inc.phase = Phase::WaitOffer;
            self.slot.on(SE::Met { auto_accept: false });
            inc.phase = Phase::Asking;
            self.question_card(&inc)
        } else {
            self.meeting_card(&inc)
        };
        self.incoming = Some(inc);
        out.push(c);
    }

    fn accept(&mut self, now: u64, out: &mut Vec<Out>) {
        let Some(inc) = self.incoming.as_mut() else {
            return;
        };
        inc.phase = Phase::Checking;
        self.last_accept = Some(now);
        out.push(Out::DisarmQuestion);
        out.push(Out::AcceptClicked);
        out.push(Out::Downloads(inc.op));
    }

    fn decline(&mut self, out: &mut Vec<Out>) {
        let Some(inc) = self.incoming.as_ref() else {
            return;
        };
        let (op, from) = (inc.op, inc.from.clone());
        let who = self.who(&from, inc.offer.as_ref());
        out.push(Out::Answer {
            op,
            yes: false,
            folder: None,
        });
        match &from {
            From::Friend { key, .. } => out.push(Out::OfferDeclined(key.clone())),
            From::Lan { address, .. } => out.push(Out::NearbyDeclined(address.clone())),
            _ => {}
        }
        self.result(
            "Declined".into(),
            format!("Nothing was saved from {who}"),
            out,
        );
    }

    fn own_cancel(&mut self, now: u64, out: &mut Vec<Out>) {
        if self.last_accept.is_some_and(|t| now < t + GUARD) {
            return;
        }
        let Some(inc) = self.incoming.as_ref() else {
            return;
        };
        match inc.phase {
            Phase::Asking => self.decline(out),
            Phase::Finishing => {}
            Phase::Checking => {
                let op = inc.op;
                out.push(Out::Answer {
                    op,
                    yes: false,
                    folder: None,
                });
                out.push(Out::Stop(op));
                self.result("Cancelled".into(), String::new(), out);
            }
            _ => {
                let op = inc.op;
                out.push(Out::Stop(op));
                self.result("Cancelled".into(), String::new(), out);
            }
        }
    }

    pub fn on(&mut self, now: u64, ev: Event) -> Vec<Out> {
        let mut out = Vec::new();
        self.repeats.retain(|_, t| now < *t + NOTE_AGE);
        match ev {
            Event::BeamOn(b) => {
                self.on = b;
                if !b && let Some(inc) = self.incoming.take() {
                    if matches!(inc.phase, Phase::Asking | Phase::Checking) {
                        out.push(Out::Answer {
                            op: inc.op,
                            yes: false,
                            folder: None,
                        });
                    }
                    out.push(Out::Stop(inc.op));
                    out.push(Out::DisarmQuestion);
                    out.push(Out::CardDone(inc.card));
                    self.free(&mut out);
                }
            }
            Event::Permit(b) => self.permit = b,
            Event::CallsBusy(b) => self.calls_busy = b,
            Event::NotchCanShow(b) => {
                self.notch_can_show = b;
                self.show_missed(&mut out);
            }
            Event::AcceptClicked => self.last_accept = Some(now),
            Event::OwnCode(c) => {
                self.own_codes.insert(c.to_ascii_uppercase());
            }
            Event::FilesNote {
                from,
                secret,
                sent_at,
                now_wall,
                ticket,
            } => {
                out.push(Out::RelayDone(ticket));
                let age = now_wall - sent_at;
                if !self.on || !self.permit || age >= NOTE_AGE as i64 || -age > AHEAD as i64 {
                    return out;
                }
                if matches!(from, From::Own { .. }) {
                    if self.repeats.contains_key(&secret) {
                        return out;
                    }
                    self.repeats.insert(secret, now);
                }
                let meeter = Meeter::Transit {
                    secret,
                    wait: WAIT_FRIEND,
                };
                if !self.slot.is_free() || self.calls_busy {
                    let name = self.who(&from, None);
                    self.auto_no(from, meeter, name, &mut out);
                } else {
                    self.claim(from, meeter, None, &mut out);
                }
            }
            Event::LanOffer {
                conn,
                address,
                check_code,
                offer,
            } => {
                if !self.on || !self.permit {
                    out.push(Out::NearbyDrop(conn));
                    return out;
                }
                let from = From::Lan {
                    conn,
                    address,
                    check_code,
                };
                let meeter = Meeter::LanAccepted { conn };
                if self.slot.state == State::Meeting && self.slot.lan {
                    out.push(Out::NearbyDrop(conn));
                } else if !self.slot.is_free() || self.calls_busy {
                    let name = self.who(&from, Some(&offer));
                    self.auto_no(from, meeter, name, &mut out);
                } else {
                    self.claim(from, meeter, Some(offer), &mut out);
                }
            }
            Event::ClipboardCode(text) => {
                let Some(s) = find_beam_code(&text) else {
                    return out;
                };
                let code = s.beam_code();
                if !self.on
                    || !self.slot.is_free()
                    || self.card_showing
                    || !self.notch_can_show
                    || self.own_codes.contains(&code)
                    || self.last_code_offered.as_deref() == Some(&code)
                {
                    return out;
                }
                self.last_code_offered = Some(code);
                let id = self.id();
                self.code_card = Some(id);
                out.push(Out::Card(Card {
                    id,
                    kind: Kind::CodeOffer,
                    title: "Holm code copied".into(),
                    line: "Get the file your friend is sending?".into(),
                    percent: None,
                    buttons: vec!["Receive", "Not now"],
                }));
            }
            Event::ReceiveWithCode => {
                self.reading_code = true;
                out.push(Out::ReadClipboard);
            }
            Event::ClipboardText(text) => {
                if !std::mem::take(&mut self.reading_code) {
                    return out;
                }
                match text.as_deref().and_then(find_beam_code) {
                    None => out.push(Out::Line("Copy your friend's Holm code first".into())),
                    Some(s) if self.own_codes.contains(&s.beam_code()) => out.push(Out::Line(
                        "That's your own code – send it to a friend".into(),
                    )),
                    Some(_) if !self.slot.is_free() => {
                        out.push(Out::Line("Wait until the current task finishes".into()))
                    }
                    Some(s) => self.receive_code(*s.expose(), &mut out),
                }
            }
            Event::CardShown { id, sound } => {
                self.card_showing = true;
                let Some(inc) = self.incoming.as_mut().filter(|i| i.card == id) else {
                    return out;
                };
                if std::mem::replace(&mut inc.shown, true) {
                    return out; // a second `CardShown` starts nothing
                }
                inc.sound = sound;
                let (op, meeter, text) = (inc.op, inc.meeter.clone(), inc.text);
                out.push(Out::Start {
                    op,
                    meeter,
                    auto_no: false,
                    text_to_memory: text,
                });
                if inc.phase == Phase::Asking {
                    if sound {
                        out.push(Out::Chime);
                    }
                    out.push(Out::ArmQuestion(now + QUESTION));
                }
            }
            Event::CardRefused { id } => {
                let Some(inc) = self.incoming.as_ref().filter(|i| i.card == id && !i.shown) else {
                    return out;
                };
                let (from, meeter) = (inc.from.clone(), inc.meeter.clone());
                let name = self.who(&from, inc.offer.as_ref());
                self.incoming = None;
                self.free(&mut out);
                self.auto_no(from, meeter, name, &mut out);
            }
            Event::CardTimedOut { id } => {
                if self.code_card == Some(id) {
                    self.code_card = None;
                }
                self.card_showing = false;
            }
            Event::CardAnswered { id, n } => {
                if self.code_card == Some(id) {
                    self.code_card = None;
                    self.card_showing = false;
                    if n == 0 && self.slot.is_free() {
                        let code = self.last_code_offered.clone().unwrap_or_default();
                        if let Some(s) = find_beam_code(&code) {
                            self.receive_code(*s.expose(), &mut out);
                        }
                    }
                    return out;
                }
                let Some(inc) = self.incoming.as_ref().filter(|i| i.card == id) else {
                    return out;
                };
                match (inc.phase, n) {
                    (Phase::Asking, 0) => self.accept(now, &mut out),
                    (Phase::Asking, _) => self.decline(&mut out),
                    _ => self.own_cancel(now, &mut out),
                }
            }
            Event::QuestionEnd => {
                if self
                    .incoming
                    .as_ref()
                    .is_some_and(|i| i.phase == Phase::Asking)
                {
                    self.decline(&mut out);
                }
            }
            Event::Met { op } => {
                // M.7: the relay paired a try; maybe our own lost connection. Nothing shows until an Offer.
                if let Some(inc) = self
                    .incoming
                    .as_mut()
                    .filter(|i| i.op == op && i.phase == Phase::Meeting)
                {
                    inc.phase = Phase::WaitOffer;
                }
            }
            Event::Asked { op, offer } => {
                let own = matches!(
                    self.incoming
                        .as_ref()
                        .filter(|i| i.op == op && i.phase == Phase::WaitOffer)
                        .map(|i| &i.from),
                    Some(From::Own { .. })
                );
                let Some(inc) = self
                    .incoming
                    .as_mut()
                    .filter(|i| i.op == op && i.phase == Phase::WaitOffer)
                else {
                    self.slot.late += 1;
                    return out;
                };
                inc.text = offer.text && self.beam_text;
                let auto = own && (offer.text || names(&offer).iter().all(|n| !dangerous(n)));
                inc.offer = Some(offer);
                if auto {
                    self.slot.on(SE::Met { auto_accept: true });
                    self.accept(now, &mut out);
                    out.retain(|o| *o != Out::AcceptClicked);
                } else {
                    self.slot.on(SE::Met { auto_accept: false });
                    let inc = self.incoming.as_mut().expect("just checked");
                    inc.phase = Phase::Asking;
                    let sound = inc.sound;
                    let inc = inc.clone();
                    out.push(self.question_card(&inc));
                    if sound {
                        out.push(Out::Chime);
                    }
                    out.push(Out::ArmQuestion(now + QUESTION));
                }
            }
            Event::DownloadsFolder { op, path } => {
                let Some(inc) = self
                    .incoming
                    .as_mut()
                    .filter(|i| i.op == op && i.phase == Phase::Checking)
                else {
                    return out;
                };
                let Some(p) = path else {
                    out.push(Out::Answer {
                        op,
                        yes: false,
                        folder: None,
                    });
                    self.result(
                        "Couldn't receive".into(),
                        "Error HM-F01 · no permission to write the file".into(),
                        &mut out,
                    );
                    return out;
                };
                inc.folder = Some(p.clone());
                if inc.text {
                    out.push(Out::AddPartial { op, folder: p });
                } else {
                    out.push(Out::FreeSpace { op, folder: p });
                }
            }
            Event::FreeSpace { op, bytes } => {
                let Some(inc) = self
                    .incoming
                    .as_ref()
                    .filter(|i| i.op == op && i.phase == Phase::Checking)
                else {
                    return out;
                };
                let total: u64 = inc
                    .offer
                    .as_ref()
                    .map_or(0, |o| o.files.iter().map(|f| f.size.max(0) as u64).sum());
                let folder = inc.folder.clone().unwrap_or_default();
                if bytes.is_some_and(|b| b <= total + MARGIN) {
                    out.push(Out::Answer {
                        op,
                        yes: false,
                        folder: None,
                    });
                    self.result(
                        "Not enough space".into(),
                        format!("{} needed", size_text(total + MARGIN)),
                        &mut out,
                    );
                } else {
                    out.push(Out::AddPartial { op, folder });
                }
            }
            Event::PartialSaved { op } => {
                let Some(inc) = self
                    .incoming
                    .as_mut()
                    .filter(|i| i.op == op && i.phase == Phase::Checking)
                else {
                    return out;
                };
                inc.phase = Phase::Receiving;
                let folder = inc.folder.clone();
                self.slot.on(SE::AnswerYes);
                out.push(Out::Answer {
                    op,
                    yes: true,
                    folder,
                });
                let inc = self.incoming.clone().expect("held");
                let who = self.who(&inc.from, inc.offer.as_ref());
                let line = if inc.text {
                    "Copying it".into()
                } else {
                    "Saving to Downloads · 0%".into()
                };
                out.push(self.card(
                    &inc,
                    format!("Receiving from {who}"),
                    line,
                    Some(0),
                    vec!["Cancel"],
                ));
            }
            Event::Progress { op, bytes, total } => {
                let Some(inc) = self
                    .incoming
                    .clone()
                    .filter(|i| i.op == op && i.phase == Phase::Receiving)
                else {
                    return out;
                };
                let p = (bytes.min(total) * 100).checked_div(total).unwrap_or(100) as u8;
                let who = self.who(&inc.from, inc.offer.as_ref());
                out.push(self.card(
                    &inc,
                    format!("Receiving from {who}"),
                    format!("Saving to Downloads · {p}%"),
                    Some(p),
                    vec!["Cancel"],
                ));
            }
            Event::Received { op, saved } => {
                let Some(inc) = self.incoming.as_mut().filter(|i| i.op == op) else {
                    return out;
                };
                inc.phase = Phase::Finishing;
                self.slot.on(SE::EndedOk);
                if !inc.text {
                    out.push(Out::Check { op, paths: saved });
                }
            }
            Event::Checked { op, dangerous } => {
                let Some(inc) = self.incoming.as_mut().filter(|i| i.op == op) else {
                    return out;
                };
                inc.danger = Some(dangerous);
                self.saved(&mut out);
            }
            Event::Ended { op, end } => {
                if self.auto.remove(&op) {
                    self.declines = self.declines.saturating_sub(1);
                    return out;
                }
                self.ended(op, end, &mut out);
            }
            Event::TakeDecline => {
                let ok = self.declines < DECLINES;
                if ok {
                    self.declines += 1;
                }
                out.push(Out::DeclineGranted(ok));
            }
            Event::ReturnDecline => self.declines = self.declines.saturating_sub(1),
        }
        out
    }

    /// R.7, R.8: the slot is Free once `Ended` and `Checked` have both come.
    fn saved(&mut self, out: &mut Vec<Out>) {
        let Some(inc) = self.incoming.clone().filter(|i| i.ended) else {
            return;
        };
        let Some(dangerous) = inc.danger else { return };
        let who = self.who(&inc.from, inc.offer.as_ref());
        let n = inc.offer.as_ref().map_or(0, |o| o.files.len());
        let first = inc
            .offer
            .as_ref()
            .map(names)
            .and_then(|v| v.into_iter().next())
            .unwrap_or_default();
        let title = if n > 1 {
            format!("Saved {first} +{} more", n - 1)
        } else {
            format!("Saved {first}")
        };
        let buttons = if dangerous {
            vec!["Show", "OK"]
        } else {
            vec!["Open", "Show"]
        };
        out.push(Out::CardDone(inc.card));
        let id = self.id();
        out.push(Out::Card(Card {
            id,
            kind: Kind::Transfer,
            title,
            line: format!("From {who} · in Downloads"),
            percent: None,
            buttons,
        }));
        self.free(out);
    }

    fn receive_code(&mut self, secret: [u8; 16], out: &mut Vec<Out>) {
        self.claim(
            From::Code,
            Meeter::Transit {
                secret,
                wait: WAIT_CODE,
            },
            None,
            out,
        );
    }

    fn ended(&mut self, op: u64, end: End, out: &mut Vec<Out>) {
        let Some(inc_c) = self.incoming.clone().filter(|i| i.op == op) else {
            self.slot.late += 1;
            return;
        };
        let who = self.who(&inc_c.from, inc_c.offer.as_ref());
        match end {
            End::Received => {
                if let Some(i) = self.incoming.as_mut() {
                    i.ended = true;
                }
                if inc_c.text {
                    out.push(Out::CardDone(inc_c.card));
                    let card = self.id();
                    out.push(Out::Card(Card {
                        id: card,
                        kind: Kind::Transfer,
                        title: format!("Text from {who} copied"),
                        line: "Paste it with Ctrl+V".into(),
                        percent: None,
                        buttons: vec!["OK"],
                    }));
                    self.free(out);
                } else {
                    self.saved(out);
                }
            }
            End::BadOffer => {
                // R.3 / F25: closed without an Answer, the card goes without a word.
                out.push(Out::DisarmQuestion);
                out.push(Out::CardDone(inc_c.card));
                self.incoming = None;
                self.free(out);
            }
            End::SenderCancelled => {
                let line = if inc_c.phase == Phase::Asking { "They cancelled before you responded" } else { "" };
                self.result("Sender cancelled".into(), line.into(), out);
            }
            End::Cancelled => self.result("Cancelled".into(), String::new(), out),
            End::Failed(l) => self.result("Couldn't receive".into(), l, out),
            End::AddressRefused => self.result("Couldn't receive".into(), "This relay address is not allowed".into(), out),
            End::NobodyCame { reached_relay: false } => self.result(
                "Couldn't receive".into(),
                "This network blocks the connection that transfers need; try another network, or send to someone nearby (HM-R01)".into(),
                out,
            ),
            End::NobodyCame { reached_relay: true } => match inc_c.from {
                From::Code => self.result("No sender found".into(), "The code expired or was already used".into(), out),
                _ => self.result(format!("{who} is gone"), "They cancelled or went offline".into(), out),
            },
        }
    }
}

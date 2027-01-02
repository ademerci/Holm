//! Pace P1 to P5 in the handler, start steps K1 and S5, cards N1, N3, N4 and `FriendsView` of `friends.md`.

use super::*;
use holm_social::friends::default_face;
use holm_social::pacing::SendClass;
use holm_view::friends as v;
use holm_wire::code;

/// N3: what a copied code offers.
#[derive(Clone, Debug)]
enum Copied {
    Invite(String),
    Long(Box<FriendCard>),
}

#[derive(Debug, Default)]
pub(super) struct Cards {
    /// N1: request cards refused while full screen or hidden, asked for again on `NotchCanShow(true)`.
    silenced: BTreeSet<String>,
    /// N3: the code offered last (never offered twice in a row) and the open copied-code card.
    last: Option<String>,
    open: Option<(String, Copied, bool)>,
    /// N4: request ids cancelled before their post answered: withdrawn once `Posted`.
    cancel: BTreeSet<String>,
    /// N1: the text of the waiting card, asked again every 50 s.
    again: String,
    /// `FriendsView`: the last page of each kind as its effect went out.
    pub(super) id_page: Option<IdPage>,
    pub(super) code: Option<CodeView>,
    pub(super) result: Option<String>,
    pub(super) taken: u32,
    pub(super) asked: BTreeMap<u32, (String, String)>,
    pub(super) candidate: Option<(u32, u64)>,
    pub(super) picture_text: Option<String>,
}

impl Cards {
    pub(super) fn asking(&self) -> Option<&str> {
        self.open.as_ref().filter(|o| o.2).map(|o| o.0.as_str())
    }
}

impl State {
    /// P1: the class of L3 for a note of `kind` to `to`; `None` is never held.
    fn class(&self, to: &str, kind: Kind) -> Option<SendClass> {
        let friend = self.friend(to).is_some();
        match kind {
            Kind::Ping | Kind::Here | Kind::Waiting => Some(SendClass::Talk),
            Kind::Profile | Kind::Added | Kind::Request if friend => Some(SendClass::Card),
            Kind::Added | Kind::Request => Some(SendClass::Stranger),
            Kind::Files | Kind::Stream | Kind::VideoCall => Some(SendClass::Offer),
            _ => None,
        }
    }

    /// P1: every note to a friend asks the pace first; answers, withdrawals and `removed` are never held
    /// (a withdrawal to a non-friend still takes its token). `ping` and `here` held back are thrown away:
    /// the next round asks again.
    pub(super) fn out(&mut self, c: &mut C, e: Effect) {
        let Effect::SendNote { post, to, kind, .. } = &e else {
            return c.emit(e);
        };
        let (post, to, kind) = (*post, to.clone(), *kind);
        let now = secs(c);
        if kind == Kind::CancelRequest {
            if self.friend(&to).is_none() {
                self.pace.sent(&to, SendClass::Stranger, now);
            }
            return c.emit(e);
        }
        let Some(class) = self.class(&to, kind) else {
            return c.emit(e);
        };
        let at = self.pace.at(&to, class, now);
        if at <= now {
            self.pace.sent(&to, class, now);
            return c.emit(e);
        }
        if matches!(kind, Kind::Ping | Kind::Here) {
            self.posts.remove(&post);
            return;
        }
        self.paced.push((at, e));
        self.arm_paced(c);
    }

    fn arm_paced(&mut self, c: &mut C) {
        if let Some(t) = self.paced.iter().map(|(t, _)| *t).min() {
            c.arm(TimerKey::Paced, at_secs(c, t));
        }
    }

    pub(super) fn paced_due(&mut self, c: &mut C) {
        let now = secs(c);
        let (due, later): (Vec<_>, Vec<_>) = std::mem::take(&mut self.paced)
            .into_iter()
            .partition(|(t, _)| *t <= now);
        self.paced = later;
        for (_, e) in due {
            self.out(c, e);
        }
        self.arm_paced(c);
    }

    pub(super) fn unheard_mut(&mut self, key: &str) -> &mut Unheard {
        let b = self.bm();
        let i = match b.unheard.iter().position(|u| u.key == key) {
            Some(i) => i,
            None => {
                b.unheard.push(Unheard {
                    key: key.to_string(),
                    ..Unheard::default()
                });
                b.unheard.len() - 1
            }
        };
        &mut b.unheard[i]
    }

    /// P3, P5: a friend heard after held notes: the next note waits its full spacing.
    pub(super) fn heard_pace(&mut self, c: &mut C, key: &str) {
        let now = secs(c);
        let Some(u) = self.b().unheard.iter().find(|u| u.key == key).cloned() else {
            return;
        };
        if u.card > 0 {
            self.pace.heard(key, SendClass::Card, u.card, now);
        }
        if u.waiting_unheard >= 4 {
            self.pace
                .heard(key, SendClass::Talk, u.waiting_unheard, now);
        }
        if u.card > 0 || u.waiting_unheard > 0 {
            let u = self.unheard_mut(key);
            u.card = 0;
            u.waiting_unheard = 0;
            self.save(c, None);
        }
    }

    /// K1, once, when `Settings` is loaded and the write permit is `Open`; then S5.
    pub(super) fn tidy_once(&mut self, c: &mut C) {
        if self.tidied || !self.permit_open || self.loaded.is_none() {
            return;
        }
        self.tidied = true;
        let now = secs(c);
        if tidy(self.bm(), now) {
            self.save(c, None);
        }
        self.inbox_move(c);
    }

    /// S5: the inbox from before the relay, announced once.
    pub(super) fn inbox_move(&mut self, c: &mut C) {
        if !self.tidied || self.codes.state != IdState::Loaded {
            return;
        }
        let b = self.bm();
        if b.inbox_move {
            if !b.friends_relay {
                b.friends_relay = true;
                self.save(c, None);
            }
            return;
        }
        let all = !b.friends_relay;
        let keys: Vec<String> = b
            .friends
            .iter()
            .filter(|f| all || f.server.is_none())
            .map(|f| f.key.clone())
            .collect();
        for k in keys {
            if !b.owed.iter().any(|(x, w)| *x == k && *w == Owe::InboxMove) {
                b.owed.push((k, Owe::InboxMove));
            }
        }
        b.inbox_move = true;
        if all {
            b.hide_invites = Some(secs(c));
        }
        self.s5_written = true;
        self.save(c, None);
    }

    /// S5: `FriendsRelay` is set only after the items and `InboxMove` are `Written`.
    pub(super) fn s5_after_write(&mut self, c: &mut C) {
        if std::mem::take(&mut self.s5_written) {
            self.bm().friends_relay = true;
            c.emit(Effect::SaveSettings);
            let keys: Vec<String> = self.b().owed.iter().map(|(k, _)| k.clone()).collect();
            for k in keys {
                if self.presence.online(&k, secs(c)) {
                    self.flush(c, &k);
                }
            }
        }
    }

    /// N1: a request card refused while full screen or hidden is asked again later; others are not.
    pub(super) fn card_refused(&mut self, id: String, silenced: bool) {
        if silenced && self.incoming.list.iter().any(|r| r.id == id) {
            self.cards.silenced.insert(id);
        }
    }

    pub(super) fn silenced_again(&mut self, c: &mut C) {
        for id in std::mem::take(&mut self.cards.silenced) {
            if let Some(r) = self.incoming.list.iter().find(|r| r.id == id) {
                let warning = self.b().friends.iter().any(|f| same_name(&f.name, &r.name));
                c.emit(Effect::Card {
                    id,
                    text: format!("{} wants to be your friend", r.name),
                    warning,
                });
            }
        }
    }

    /// N3: a copied invite code (with `HOLM`) or long code is offered once, while the notch can show.
    pub(super) fn copied(&mut self, c: &mut C, seq: u64, text: &str) {
        let Some(b) = self.loaded.as_ref() else {
            return;
        };
        if b.beam_off
            || !self.can_show
            || self.cards.open.is_some()
            || text.chars().count() > 10_000
        {
            return;
        }
        let (mark, offer, card_text) = if let Some(code) = holm_wire::find_invite_code(text, true) {
            if b.invites.iter().any(|i| i.code == code) {
                return;
            }
            (
                code.clone(),
                Copied::Invite(code),
                "Holm invite code copied\nAdd the friend who sent it?".to_string(),
            )
        } else if let Some(card) = code::read(text, &|s| self.trusted(Some(s))) {
            let k = card.key.as_str();
            if k == b.own_key
                || b.friends.iter().any(|f| f.key == k)
                || b.blocked.iter().any(|(x, _)| x == k)
            {
                return;
            }
            (
                k.to_string(),
                Copied::Long(Box::new(card.clone())),
                format!(
                    "Add {} as a friend?\nThen you can beam each other files, anywhere",
                    card.name
                ),
            )
        } else {
            return;
        };
        if self.cards.last.as_deref() == Some(mark.as_str()) {
            return;
        }
        self.cards.last = Some(mark);
        let id = format!("copied:{seq}");
        self.cards.open = Some((id.clone(), offer, false));
        c.emit(Effect::Card {
            id,
            text: card_text,
            warning: false,
        });
    }

    /// N1 buttons by number; N3 *Add* / *Not now*; N4 *Cancel*.
    pub(super) fn card_button(&mut self, c: &mut C, id: String, button: u8) {
        if self.incoming.list.iter().any(|r| r.id == id) {
            return self.answer(c, id, button == 0);
        }
        if let Some(key) = id.strip_prefix("added:") {
            if button == 0 {
                self.intent(c, Intent::AddBack(key.to_string()));
            }
            return c.emit(Effect::CardDone(id));
        }
        let Some((open, offer, asking)) = self.cards.open.clone() else {
            return;
        };
        if open != id {
            return;
        }
        if asking || button != 0 {
            // N4: *Cancel* (the only button while asking), or *Not now*.
            if asking {
                c.disarm(TimerKey::CardAgain);
                self.cancel_attempt(c);
            }
            self.cards.open = None;
            return c.emit(Effect::CardDone(id));
        }
        self.cards.open = Some((id.clone(), offer.clone(), true));
        let text = match offer {
            Copied::Invite(code) => {
                self.use_code(c, code);
                "Adding your friend…\nLooking up the invite".to_string()
            }
            Copied::Long(card) => {
                let name = card.name.clone();
                self.send_request(c, *card, None);
                format!("Asking {name}…\nWaiting for them to accept or decline")
            }
        };
        self.cards.again = text.clone();
        c.emit(Effect::Card {
            id,
            text,
            warning: false,
        });
        // The attempt may have ended at once (a code already known); then nothing waits.
        if self.cards.asking().is_some() {
            c.arm(TimerKey::CardAgain, at_secs(c, secs(c) + 50));
        }
    }

    /// N1: the waiting card is asked for again with the same `id` while the attempt waits.
    pub(super) fn card_again(&mut self, c: &mut C) {
        if let Some(id) = self.cards.asking() {
            c.emit(Effect::Card {
                id: id.to_string(),
                text: self.cards.again.clone(),
                warning: false,
            });
            c.arm(TimerKey::CardAgain, at_secs(c, secs(c) + 50));
        }
    }

    /// N3, N4: while a card waits, a result meant for the code field ends it as a 5 s result card on the same `id`.
    pub(super) fn typed_out(&mut self, c: &mut C, e: Effect) {
        if let Effect::Typed { text, taken } = &e {
            self.cards.result = Some(text.clone());
            self.cards.taken += u32::from(*taken);
        }
        if let Effect::Typed { text, .. } = &e
            && let Some((id, ..)) = self.cards.open.take_if(|o| o.2)
        {
            c.disarm(TimerKey::CardAgain);
            return c.emit(Effect::CardResult {
                id,
                text: text.clone(),
            });
        }
        c.emit(e)
    }

    /// N4: the attempt is cancelled in the core first, so a late answer is dropped; a posted request is withdrawn.
    fn cancel_attempt(&mut self, c: &mut C) {
        self.codes.attempt = None;
        let Some((id, ..)) = self.typed.take() else {
            return;
        };
        let state = self
            .b()
            .outgoing
            .iter()
            .find(|o| o.id == id)
            .map(|o| o.state);
        match state {
            Some(OutState::Sent) => self.intent(c, Intent::Withdraw(id)),
            Some(OutState::Posting) => {
                self.cards.cancel.insert(id);
            }
            _ => {}
        }
    }

    /// N4: a request cancelled while posting is withdrawn once `Posted`. True when it was.
    pub(super) fn cancel_posted(&mut self, c: &mut C, id: &str) -> bool {
        if !self.cards.cancel.remove(id) {
            return false;
        }
        self.intent(c, Intent::Withdraw(id.to_string()));
        true
    }
}

fn face(name: &str, colour: Option<&str>) -> v::Face {
    let (initials, colour) = default_face(name, colour);
    v::Face { initials, colour }
}

/// The pages that show; `identity` and `question` show whenever they are open.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Pages {
    pub add: bool,
    pub active: bool,
    pub blocked: bool,
    pub profile: bool,
}

/// HUB-027 times: "just now", "for {0} min", "for {0} h {1} min"; none if unknown or in the future.
pub(super) fn since(start: i64, now: i64) -> Option<String> {
    let m = (now - start) / 60;
    match () {
        _ if start <= 0 || start > now => None,
        _ if m < 1 => Some("just now".into()),
        _ if m < 60 => Some(format!("for {m} min")),
        _ => Some(format!("for {} h {} min", m / 60, m % 60)),
    }
}

fn active(s: &State, b: &Book, now: i64) -> v::ActiveView {
    let (headline, subline) = if s.sharing() {
        (
            "Friends see you as online",
            "Friends can see music, games, calls, timers and streams.",
        )
    } else {
        (
            "You don't share your activity",
            "Enable Share my activity in Settings › Friends.",
        )
    };
    let mut rows = s.active_rows(now);
    rows.sort_by_key(|r| r.name.to_lowercase());
    let mut groups: [(&str, Vec<v::FriendRow>); 3] = [
        ("Active now", vec![]),
        ("Online", vec![]),
        ("Offline", vec![]),
    ];
    for r in rows {
        let f = b.friends.iter().find(|f| f.key == r.key);
        let status = f.and_then(|f| f.status.clone()).filter(|t| !t.is_empty());
        let activity = r.activity.as_ref().map(|a| v::ActivityLine {
            label: match a.kind.as_str() {
                "stream" => "Live",
                "call" => "In a call",
                "game" => "Playing",
                "music" => "Listening to",
                _ => "On a timer",
            }
            .into(),
            kind: a.kind.clone(),
            title: a.title.clone(),
            detail: a.detail.clone(),
            since: since(a.start, now),
        });
        let g = match (&activity, r.online) {
            (Some(_), _) => 0,
            (None, true) => 1,
            (None, false) => 2,
        };
        groups[g].1.push(v::FriendRow {
            face: face(&r.name, f.and_then(|f| f.colour.as_deref())),
            status: status.unwrap_or_else(|| if r.online { "Online" } else { "Offline" }.into()),
            can_stream: activity.as_ref().is_none_or(|a| a.kind != "stream"),
            activity,
            name: r.name,
            key: r.key,
        });
    }
    let empty = if b.friends.is_empty() {
        Some(v::Empty {
            title: "No friends yet".into(),
            text: "Exchange invite codes to see friends here.".into(),
            add_button: true,
        })
    } else if groups[0].1.is_empty() && groups[1].1.is_empty() {
        Some(v::Empty {
            title: String::new(),
            text: "Refreshes every few minutes.".into(),
            add_button: false,
        })
    } else {
        None
    };
    v::ActiveView {
        headline: headline.into(),
        subline: subline.into(),
        groups: groups
            .into_iter()
            .filter(|(_, r)| !r.is_empty())
            .map(|(t, rows)| v::Group {
                title: format!("{t} — {}", rows.len()),
                rows,
            })
            .collect(),
        empty,
    }
}

fn identity(s: &State) -> Option<v::IdentityView> {
    if s.codes.state == IdState::Loaded {
        return None;
    }
    let page =
        |message: &str, cause: Option<&str>, retry, take_account, make_new| v::IdentityView {
            message: message.into(),
            cause: cause.map(Into::into),
            retry,
            take_account,
            make_new,
        };
    Some(match s.cards.id_page.as_ref()? {
        IdPage::Making => page("Making your code…", None, false, false, false),
        IdPage::NotReady => page("Not ready, trying again…", None, false, false, false),
        // crypto.md W3 (*proposal*).
        IdPage::Failed => page(
            "Holm couldn't create your friend identity.",
            None,
            true,
            false,
            false,
        ),
        IdPage::Choice {
            why,
            take,
            make_new,
        } => page(
            "Holm can't open your friend identity on this computer.",
            Some(why.line()),
            true,
            *take,
            *make_new,
        ),
    })
}

fn question(s: &State) -> Option<v::Question> {
    let (&id, (title, text)) = s.cards.asked.iter().next()?;
    let yes = match s.questions.get(&id) {
        Some(Ask::Remove(_)) => "Remove",
        Some(Ask::Block(_)) => "Block",
        Some(Ask::Unblock(..)) => "Unblock",
        // *text wanted*
        Some(Ask::MakeNew) => "Make new",
        None => "OK",
    };
    Some(v::Question {
        id,
        title: title.clone(),
        text: text.clone(),
        yes: yes.into(),
        no: s.questions.contains_key(&id).then(|| "Cancel".into()),
    })
}

/// `FriendsView` of the pages that show; `None` before the Book is loaded.
pub fn view(s: &State, now: i64, p: Pages) -> Option<v::FriendsView> {
    let b = s.loaded.as_ref()?;
    let (add, blocked) = (p.add, p.blocked);
    let name = |k: &str| s.any_name(k);
    let cv = s.cards.code.as_ref();
    let add = add.then(|| v::AddView {
        code: cv.and_then(|c| c.code.clone()),
        under_code: cv.and_then(|c| c.note.clone()).map(|text| v::Line {
            text,
            tone: v::Tone::Plain,
        }),
        expires: cv.and_then(|c| c.expires),
        copy_on: cv.is_some_and(|c| c.code.is_some()),
        // C2: without a code it reads *Try again*; off while a code is being made or with Beam off.
        renew: (
            if cv.is_some_and(|c| c.code.is_none()) {
                "Try again"
            } else {
                "Revoke and renew"
            }
            .into(),
            cv.is_some_and(|c| !c.making) && !b.beam_off,
        ),
        result: s.cards.result.clone().map(|text| v::Line {
            text,
            tone: v::Tone::Plain,
        }),
        taken: s.cards.taken,
        state: if b.beam_off {
            v::AddState::NeedsBeam
        } else if s.codes.state == IdState::Loaded {
            v::AddState::Ready
        } else {
            let page = identity(s);
            v::AddState::NoIdentity {
                try_again: page.as_ref().is_some_and(|p| p.retry),
                line: page.map(|p| v::Line {
                    text: p.message,
                    tone: if p.retry {
                        v::Tone::Bad
                    } else {
                        v::Tone::Plain
                    },
                }),
            }
        },
        busy: s.typed.is_some() || s.codes.attempt.is_some(),
        offers: b
            .offers
            .iter()
            .map(|o| v::Person {
                key: o.key.clone(),
                face: face(&o.name, o.colour.as_deref()),
                name: o.name.clone(),
            })
            .collect(),
        incoming: s
            .incoming
            .list
            .iter()
            .map(|r| v::Incoming {
                id: r.id.clone(),
                face: face(&r.name, None),
                name: r.name.clone(),
                warning: b
                    .friends
                    .iter()
                    .any(|f| same_name(&f.name, &r.name))
                    .then(|| format!("You already have a friend called {}", r.name)),
            })
            .collect(),
        sent: b
            .outgoing
            .iter()
            .filter(|o| o.listed(now))
            .map(|o| {
                let n = name(&o.key);
                v::Sent {
                    id: o.id.clone(),
                    face: face(&n, None),
                    line: match o.state {
                        OutState::Posting => "Sending…".into(),
                        OutState::Sent => "Waiting for them to accept".into(),
                        OutState::Withdrawing => "Withdrawing…".into(),
                    },
                    name: n,
                }
            })
            .collect(),
    });
    let blocked = blocked.then(|| {
        b.blocked
            .iter()
            .map(|(k, n)| v::Blocked {
                key: k.clone(),
                name: n.clone(),
            })
            .collect()
    });
    let profile = p.profile.then(|| v::ProfileView {
        face: face(&b.own_name, b.own_colour.as_deref()),
        name: b.own_name.clone(),
        status: b.own_status.clone().unwrap_or_default(),
        colour: b.own_colour.clone(),
        has_picture: b.own_picture.is_some(),
        account_name: b.account_name.clone(),
        candidate: s
            .cards
            .candidate
            .map(|(number, pixels)| v::Candidate { number, pixels }),
        note: s.cards.picture_text.clone().map(|text| v::Line {
            text,
            tone: v::Tone::Bad,
        }),
    });
    Some(v::FriendsView {
        add,
        active: p.active.then(|| active(s, b, now)),
        blocked,
        profile,
        identity: identity(s),
        question: question(s),
    })
}

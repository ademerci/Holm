//! Identity I1 to I3 (`crypto.md` A, its state table) and the invite codes C1 to C4, C6 of `friends.md`. The jobs
//! (`MakeIdentity`, `DeriveInvite`, `OpenCards`) and the disk order `SaveIdentity` are effects; their answers come
//! back as events, so the core never holds a key or runs cryptography.

use super::*;
use holm_social::friends::{Copied, FEEDBACK_SECS, Invite, shown_code};

/// `crypto.md` *The identity and its states*: `why` of `Unopenable`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Why {
    Seal,
    NoKeyFile,
    KeyFileRefused,
    NotAKey,
    BadInbox,
    HalfMissing,
    InCopy,
    SettingsUnreadable,
}

impl Why {
    /// I3 cause lines (*text wanted*, proposals).
    pub fn line(self) -> &'static str {
        match self {
            Why::Seal => "It was saved by another user account or computer, or it is damaged.",
            Why::NoKeyFile => "The key file secret.key is missing.",
            Why::KeyFileRefused => {
                "The key file secret.key is not safe to use. Only you may be able to read it."
            }
            Why::NotAKey => "The saved key is damaged.",
            Why::BadInbox => "The saved inbox name is damaged.",
            Why::HalfMissing => "Part of your identity is missing from the settings.",
            Why::InCopy => "Your identity is only in a backup copy of the settings.",
            Why::SettingsUnreadable => "Holm can't read its settings file.",
        }
    }
    /// A.4: only *Try again* while the key file is refused or the settings can't be read.
    fn only_retry(self) -> bool {
        matches!(self, Why::KeyFileRefused | Why::SettingsUnreadable)
    }
}

/// `DiskEvent::Loaded(Identity, ..)` / `LoadFailed(Identity, Busy)` as the friends area hears them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum IdRead {
    Opened { key: String, inbox: String },
    Absent,
    Busy,
    Unopenable(Why),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum IdState {
    Absent,
    /// The state at start, until the disk answers.
    #[default]
    Opening,
    Loaded,
    Busy,
    Unopenable(Why),
    /// `Replacing(new)`: A.3 or A.7 runs.
    Replacing,
}

/// `IdentityChoice` of the choice page (I3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    Retry,
    TakeFromAccount,
    MakeNew,
}

/// What a page shows about the identity.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum IdPage {
    /// "Making your code…" (2.10.1).
    Making,
    /// `Busy`: "not ready, trying again".
    NotReady,
    /// W3: making failed; *Try again*.
    Failed,
    /// I3: "Holm can't open your friend identity on this computer." (*text wanted*) with the cause and the choices.
    Choice {
        why: Why,
        take: bool,
        make_new: bool,
    },
}

/// The *Add a friend* code area (C1 to C4). `note` replaces the line under the code; `None` is the default
/// line of C2 built by the view from `expires` (it needs the local time).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CodeView {
    pub code: Option<String>,
    pub expires: Option<i64>,
    pub note: Option<String>,
    pub making: bool,
}

/// `CardsFetched.answer` (`relay.md` V3).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Fetched {
    Cards(Vec<String>),
    Later { at: i64 },
    Failed,
}

/// An action that waits for the identity (I1, I2: "the action that caused the need goes on").
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Wish {
    Intent(Intent),
    ShowCode,
}

/// C6: one attempt to use an invite code.
#[derive(Clone, Debug)]
pub(super) struct Attempt {
    op: OpId,
    code: String,
    inbox: Option<String>,
    proof: Option<String>,
    /// Wall seconds when the attempt began (C6: a `Later` beyond 25 s ends it).
    began: i64,
    tries: u8,
}

#[derive(Debug, Default)]
pub(super) struct Codes {
    pub(super) state: IdState,
    key: Option<(String, String)>,
    /// `MakeIdentity` job or `SaveIdentity` order running, and whether it replaces (A.7) rather than makes (A.3).
    making: Option<(OpId, bool)>,
    /// The state before `Replacing`, for a failure.
    before: IdState,
    made: Option<(String, String)>,
    wishes: Vec<Wish>,
    retry_step: usize,
    told: BTreeSet<String>,
    pub(super) signed_in: bool,
    pub(super) account_holds: bool,
    page_open: bool,
    /// C2: the `DeriveInvite` job of the code being made.
    invite_job: Option<OpId>,
    /// C4: the code being made replaces the older ones.
    renewing: bool,
    /// C4: revoked codes, remembered until 24 h after their expiry (C7).
    pub(super) revoked: Vec<Invite>,
    copies: HashMap<OpId, Copied>,
    /// C2: the card waiting to be posted again after a short `Later`: code, inbox, sealed card.
    repost: Option<(String, String, String)>,
    pub(super) attempt: Option<Attempt>,
}

const RETRY: [u64; 3] = [1, 5, 30];
const CODE_LIFE: i64 = 43_080;

fn needs_identity(i: &Intent) -> bool {
    matches!(
        i,
        Intent::AddCode(_)
            | Intent::Accept(_)
            | Intent::AddBack(_)
            | Intent::Wave(_)
            | Intent::CopyLongCode
    )
}

impl State {
    /// I1: true when the identity is `Loaded`; otherwise the need is handled as the state table says and the
    /// action is kept where it waits.
    pub(super) fn need(&mut self, c: &mut C, w: Wish) -> bool {
        match self.codes.state {
            IdState::Loaded => return true,
            IdState::Absent => {
                self.codes.wishes.push(w);
                self.make_identity(c, false);
            }
            IdState::Opening | IdState::Replacing => self.codes.wishes.push(w),
            IdState::Busy => self.id_page(c, IdPage::NotReady),
            IdState::Unopenable(why) => self.choice_page(c, why),
        }
        false
    }

    fn id_page(&mut self, c: &mut C, p: IdPage) {
        self.cards.id_page = Some(p.clone());
        c.emit(Effect::IdentityPage(p));
    }

    fn code_view(&mut self, c: &mut C, v: CodeView) {
        self.cards.code = Some(v.clone());
        c.emit(Effect::CodeView(v));
    }

    pub fn identity(&self) -> IdState {
        self.codes.state
    }

    pub(super) fn codes_key(&self) -> Option<String> {
        self.codes.key.as_ref().map(|k| k.0.clone())
    }

    fn choice_page(&mut self, c: &mut C, why: Why) {
        let take = self.codes.signed_in
            && self.codes.account_holds
            && !why.only_retry()
            && why != Why::NoKeyFile;
        self.id_page(
            c,
            IdPage::Choice {
                why,
                take,
                make_new: !why.only_retry(),
            },
        );
    }

    fn make_identity(&mut self, c: &mut C, replace: bool) {
        let op = c.next_op();
        self.codes.before = self.codes.state;
        self.codes.state = IdState::Replacing;
        self.codes.making = Some((op, replace));
        c.emit(Effect::MakeIdentity { op, replace });
        self.id_page(c, IdPage::Making);
    }

    fn retry_identity(&mut self, c: &mut C) {
        self.codes.state = IdState::Opening;
        c.emit(Effect::RetryIdentity);
    }

    fn arm_retry(&mut self, c: &mut C) {
        let s = RETRY.get(self.codes.retry_step).copied().unwrap_or(300);
        self.codes.retry_step += 1;
        c.arm(
            TimerKey::IdentityRetry,
            Due::mono(Mono(c.now.mono.0 + s * 1000), 500),
        );
    }

    fn id_loaded(&mut self, c: &mut C, key: String, inbox: String) {
        self.codes.state = IdState::Loaded;
        self.codes.retry_step = 0;
        c.disarm(TimerKey::IdentityRetry);
        if let Some(b) = self.loaded.as_mut() {
            b.own_key = key.clone();
        }
        self.codes.key = Some((key, inbox));
        self.profile_check(c, None);
        self.inbox_move(c);
        for w in std::mem::take(&mut self.codes.wishes) {
            match w {
                Wish::Intent(i) => self.intent(c, i),
                Wish::ShowCode => self.show_code(c),
            }
        }
    }

    fn id_read(&mut self, c: &mut C, r: IdRead) {
        let st = self.codes.state;
        if matches!(st, IdState::Replacing) {
            return; // A.7 runs on.
        }
        match r {
            IdRead::Opened { key, inbox } => {
                // shortcut: another key found by a re-read while `Loaded` is not taken over (A.7 step 3, V6).
                if st != IdState::Loaded {
                    self.id_loaded(c, key, inbox);
                }
            }
            _ if st == IdState::Loaded => {}
            IdRead::Absent => {
                self.codes.state = IdState::Absent;
                self.codes.retry_step = 0;
                c.disarm(TimerKey::IdentityRetry);
                if !self.codes.wishes.is_empty() {
                    self.make_identity(c, false);
                }
            }
            IdRead::Busy => {
                self.codes.state = IdState::Busy;
                self.arm_retry(c);
                if !std::mem::take(&mut self.codes.wishes).is_empty() {
                    self.id_page(c, IdPage::NotReady);
                }
            }
            IdRead::Unopenable(why) => {
                self.codes.state = IdState::Unopenable(why);
                self.arm_retry(c);
                // A.5: an action that waited for the open is dropped if the open fails.
                if !std::mem::take(&mut self.codes.wishes).is_empty() {
                    self.choice_page(c, why);
                }
                if self.codes.told.insert(format!("{why:?}")) {
                    c.emit(Effect::IdentityMessage(why));
                }
            }
        }
    }

    fn made_failed(&mut self, c: &mut C, op: OpId) {
        if self.codes.making.is_some_and(|m| m.0 == op) {
            self.codes.making = None;
            self.codes.made = None;
            self.codes.state = self.codes.before;
            self.codes.wishes.clear();
            self.id_page(c, IdPage::Failed);
        }
    }

    pub(super) fn codes_event(&mut self, c: &mut C, e: Event) {
        match e {
            Event::IdentityRead(r) => self.id_read(c, r),
            Event::IdentityMade { op, key, inbox } => {
                if self.codes.making.is_some_and(|m| m.0 == op) {
                    self.codes.made = Some((key, inbox));
                    c.emit(Effect::SaveIdentity { op });
                }
            }
            Event::IdentityFailed { op } | Event::IdentitySaveFailed { op } => {
                self.made_failed(c, op)
            }
            Event::IdentityWritten { op } => {
                let Some((_, replace)) = self.codes.making.filter(|m| m.0 == op) else {
                    return;
                };
                self.codes.making = None;
                let Some((key, inbox)) = self.codes.made.take() else {
                    return;
                };
                if replace {
                    // I3: a new identity keeps the friends, clears incoming requests and invite codes.
                    if let Some(b) = self.loaded.as_mut() {
                        b.incoming.clear();
                        b.invites.clear();
                    }
                    self.incoming.list.clear();
                    self.codes.revoked.clear();
                    c.emit(Effect::IdentityChanged);
                    self.requests_changed(c);
                }
                self.id_loaded(c, key, inbox);
            }
            Event::Resumed => {
                if matches!(self.codes.state, IdState::Busy | IdState::Unopenable(_)) {
                    self.retry_identity(c);
                }
            }
            Event::Account { signed_in, holds } => {
                self.codes.signed_in = signed_in;
                self.codes.account_holds = holds;
            }
            Event::AddFriendPage(open) => {
                self.codes.page_open = open;
                if open {
                    self.open_page(c);
                }
            }
            Event::InviteDerived {
                op,
                code,
                inbox,
                proof,
                card,
            } => self.derived(c, op, code, inbox, proof, card),
            Event::CardsFetched { post, answer } => self.fetched(c, post, answer),
            Event::CardOpened { op, card } => {
                if let Some(a) = self.codes.attempt.take_if(|a| a.op == op) {
                    self.use_card(c, *card, a.proof.unwrap_or_default());
                }
            }
            Event::CardRefused { op } => {
                if self.codes.attempt.as_ref().is_some_and(|a| a.op == op) {
                    self.no_card(c);
                }
            }
            Event::ClipboardWritten { op, ok } => {
                if let Some(k) = self.codes.copies.remove(&op) {
                    let k = if ok { k } else { Copied::Busy };
                    self.code_note(c, Some(k.line().into()));
                    // C3: the note comes back 3 s after the last copy.
                    c.arm(
                        TimerKey::FeedbackBack,
                        Due::mono(Mono(c.now.mono.0 + FEEDBACK_SECS as u64 * 1000), 100),
                    );
                }
            }
            _ => {}
        }
    }

    /// Identity intents work before `Settings` loads (`SettingsUnreadable` offers *Try again*).
    pub(super) fn identity_intent(&mut self, c: &mut C, ch: Choice) {
        let IdState::Unopenable(why) = self.codes.state else {
            if ch == Choice::Retry && self.codes.state == IdState::Busy {
                self.codes.retry_step = 0;
                self.retry_identity(c);
            }
            return;
        };
        match ch {
            Choice::Retry => {
                self.codes.retry_step = 0;
                self.retry_identity(c);
            }
            Choice::TakeFromAccount if self.codes.signed_in && !why.only_retry() => {
                c.emit(Effect::AccountIdentityWanted);
            }
            Choice::MakeNew if !why.only_retry() && self.loaded.is_some() => {
                // I3: asks once more; the stored key stays byte for byte until the user agrees.
                let text = "Every friend must add you again, and old chats can't be read without the old key.";
                self.ask(c, Ask::MakeNew, "Make a new identity?".into(), text.into());
            }
            _ => {}
        }
    }

    pub(super) fn make_new_confirmed(&mut self, c: &mut C) {
        if matches!(self.codes.state, IdState::Unopenable(w) if !w.only_retry()) {
            self.make_identity(c, true);
        }
    }

    /// Returns false when the intent waits for (or was refused for lack of) an identity.
    pub(super) fn gate_identity(&mut self, c: &mut C, i: &Intent) -> bool {
        !needs_identity(i) || self.need(c, Wish::Intent(i.clone()))
    }

    pub(super) fn codes_intent(&mut self, c: &mut C, i: Intent) {
        match i {
            Intent::CopyCode | Intent::CopyInviteMessage => {
                let Some(code) = self.current(secs(c)).map(|i| i.code.clone()) else {
                    return;
                };
                let (text, k) = if i == Intent::CopyCode {
                    (code, Copied::Code)
                } else {
                    (invite_message(&code), Copied::Message)
                };
                self.copy(c, text, k);
            }
            Intent::CopyLongCode => {
                let Some(text) = self.long_code() else {
                    return;
                };
                self.copy(c, text, Copied::Long);
            }
            Intent::RevokeAndRenew | Intent::TryAgain
                if self.codes.page_open && !self.b().beam_off =>
            {
                self.codes.renewing |= i == Intent::RevokeAndRenew;
                self.make_code(c);
            }
            _ => {}
        }
    }

    fn copy(&mut self, c: &mut C, text: String, k: Copied) {
        let op = c.next_op();
        self.codes.copies.insert(op, k);
        c.emit(Effect::Clipboard { op, text });
    }

    /// C9: the own long code; `s` is `FriendsServer` when set, else the relay.
    fn long_code(&self) -> Option<String> {
        let (key, inbox) = self.codes.key.as_ref()?;
        let key = holm_wire::KeyText::parse(key).ok()?;
        let b = self.b();
        let server = b.own_server.as_deref().unwrap_or(RELAY);
        Some(holm_wire::code::write(
            &b.own_name,
            &b.account_name,
            inbox,
            &key,
            server,
        ))
    }

    fn current(&self, now: i64) -> Option<&Invite> {
        let b = self.loaded.as_ref()?;
        shown_code(&b.invites, now, b.hide_invites)
    }

    fn open_page(&mut self, c: &mut C) {
        if self.loaded.is_none() {
            return;
        }
        if self.b().beam_off {
            // C2: Beam off makes nothing.
            return self.code_view(
                c,
                CodeView {
                    code: None,
                    expires: None,
                    note: Some("Turn on Beam in Settings to add friends.".into()),
                    making: false,
                },
            );
        }
        if self.need(c, Wish::ShowCode) {
            self.show_code(c);
        }
    }

    /// C1: the newest code with more than 1 hour left, else C2.
    fn show_code(&mut self, c: &mut C) {
        if !self.codes.page_open {
            return;
        }
        match self.current(secs(c)).cloned() {
            Some(i) => {
                self.code_note(c, None);
                c.arm(TimerKey::InviteRenew, at_secs(c, i.expires - 3600));
            }
            None => self.make_code(c),
        }
    }

    fn code_note(&mut self, c: &mut C, note: Option<String>) {
        let cur = self.current(secs(c));
        self.code_view(
            c,
            CodeView {
                code: cur.map(|i| i.code.clone()),
                expires: cur.map(|i| i.expires),
                note,
                making: self.codes.invite_job.is_some() && cur.is_none(),
            },
        );
    }

    /// C2: the job draws the code, derives its keys and seals the own card; nothing is saved before `Posted`.
    fn make_code(&mut self, c: &mut C) {
        if self.codes.invite_job.is_some() {
            return;
        }
        let Some(card) = self.long_code() else {
            return;
        };
        let op = c.next_op();
        self.codes.invite_job = Some(op);
        c.emit(Effect::DeriveInvite {
            op,
            code: None,
            card: Some(card),
            expires: secs(c) + CODE_LIFE,
        });
        if self.current(secs(c)).is_none() {
            self.code_note(c, Some("Making your code…".into()));
        }
    }

    fn derived(
        &mut self,
        c: &mut C,
        op: OpId,
        code: String,
        inbox: String,
        proof: String,
        card: Option<String>,
    ) {
        if self.codes.invite_job == Some(op) {
            let Some(card) = card else {
                return self.code_failed(c);
            };
            self.post_card(c, code, inbox, card);
        } else if let Some(a) = self.codes.attempt.as_mut().filter(|a| a.op == op) {
            a.inbox = Some(inbox);
            a.proof = Some(proof);
            self.fetch(c);
        }
    }

    fn post_card(&mut self, c: &mut C, code: String, inbox: String, card: String) {
        let post = c.next_op();
        let expires = secs(c) + CODE_LIFE;
        self.codes.repost = Some((code.clone(), inbox.clone(), card.clone()));
        self.posts.insert(post, Post::Invite { code, expires });
        c.emit(Effect::PostCard {
            post,
            topic: inbox,
            card,
        });
    }

    /// C2: the card was accepted: the code is saved and shown; C4: older codes are revoked only now.
    pub(super) fn invite_posted(&mut self, c: &mut C, code: String, expires: i64, answer: Posted) {
        let now = secs(c);
        match answer {
            Posted::Posted => {
                self.codes.invite_job = None;
                self.codes.repost = None;
                let renew = std::mem::take(&mut self.codes.renewing);
                let b = self.bm();
                if renew {
                    let old = std::mem::take(&mut b.invites);
                    self.codes.revoked.extend(old);
                }
                self.bm().invites.push(Invite { code, expires });
                self.codes.revoked.retain(|i| i.expires + 86_400 > now);
                self.save(c, None);
                self.show_code(c);
            }
            // C2: a `Later` without a status at most 30 s ahead is waited for and the card posted again.
            Posted::Later(Some(at)) if at - now <= 30 => {
                c.arm(TimerKey::Repost, at_secs(c, at));
            }
            _ => self.code_failed(c),
        }
    }

    fn code_failed(&mut self, c: &mut C) {
        self.codes.invite_job = None;
        self.codes.renewing = false;
        self.codes.repost = None;
        // *Reasons*: the post answer carries no status number here.
        let reason = "Couldn't reach the server";
        let note = if self.current(secs(c)).is_some() {
            reason.to_string()
        } else {
            format!("No code yet. {reason}.")
        };
        self.code_note(c, Some(note));
    }

    pub(super) fn codes_timer(&mut self, c: &mut C, k: TimerKey) {
        match k {
            TimerKey::IdentityRetry => {
                if matches!(self.codes.state, IdState::Busy | IdState::Unopenable(_)) {
                    self.retry_identity(c);
                }
            }
            TimerKey::FeedbackBack => {
                if self.codes.page_open && self.loaded.is_some() {
                    self.code_note(c, None);
                }
            }
            TimerKey::InviteRenew => {
                // C4: a code with 1 hour or less left disappears from the open page and C2 runs at once.
                if self.codes.page_open && self.loaded.is_some() && self.current(secs(c)).is_none()
                {
                    self.code_note(c, None);
                    self.make_code(c);
                }
            }
            TimerKey::Repost => {
                if let Some((code, inbox, card)) = self.codes.repost.take() {
                    self.post_card(c, code, inbox, card);
                }
            }
            TimerKey::CardLookupAgain => self.fetch(c),
            _ => {}
        }
    }

    /// C6: an invite code was typed.
    pub(super) fn use_code(&mut self, c: &mut C, code: String) {
        if self.b().beam_off {
            return self.typed_out(
                c,
                Effect::Typed {
                    text: "Turn on Beam in Settings to add friends.".into(),
                    taken: false,
                },
            );
        }
        let op = c.next_op();
        self.codes.attempt = Some(Attempt {
            op,
            code: code.clone(),
            inbox: None,
            proof: None,
            began: secs(c),
            tries: 0,
        });
        c.emit(Effect::DeriveInvite {
            op,
            code: Some(code),
            card: None,
            expires: 0,
        });
    }

    fn fetch(&mut self, c: &mut C) {
        let Some(a) = self.codes.attempt.as_mut() else {
            return;
        };
        let Some(topic) = a.inbox.clone() else {
            return;
        };
        a.tries += 1;
        let post = c.next_op();
        self.posts.insert(post, Post::Plain);
        a.op = post;
        c.emit(Effect::FetchCards { post, topic });
    }

    fn fetched(&mut self, c: &mut C, post: OpId, answer: Fetched) {
        self.posts.remove(&post);
        let Some(a) = self.codes.attempt.as_mut().filter(|a| a.op == post) else {
            return;
        };
        match answer {
            Fetched::Cards(cards) if !cards.is_empty() => {
                let op = c.next_op();
                a.op = op;
                c.emit(Effect::OpenCards {
                    op,
                    code: a.code.clone(),
                    cards,
                });
            }
            Fetched::Cards(_) => self.no_card(c),
            Fetched::Later { at } if at <= a.began + 25 => {
                a.tries -= 1;
                c.arm(TimerKey::CardLookupAgain, at_secs(c, at));
            }
            Fetched::Later { .. } | Fetched::Failed => {
                self.codes.attempt = None;
                self.typed_out(
                    c,
                    Effect::Typed {
                        text: "Couldn't reach the server. Check your connection and try again."
                            .into(),
                        taken: false,
                    },
                );
            }
        }
    }

    /// C6: no valid card: once more after 2 s, then the attempt ends.
    fn no_card(&mut self, c: &mut C) {
        let Some(a) = self.codes.attempt.as_ref() else {
            return;
        };
        if a.tries < 2 {
            c.arm(TimerKey::CardLookupAgain, at_secs(c, secs(c) + 2));
        } else {
            self.codes.attempt = None;
            self.typed_out(c, Effect::Typed {
                text: "That code doesn't work. It may have run out: ask your friend for a new one."
                    .into(),
                taken: false,
            });
        }
    }

    /// C6 with a card: own key, blocked, friend, else the request of R1 with `X` = the proof.
    fn use_card(&mut self, c: &mut C, card: FriendCard, proof: String) {
        let key = card.key.as_str().to_owned();
        let b = self.b();
        if key == b.own_key {
            return self.typed_out(
                c,
                Effect::Typed {
                    text: "That's your own code: send it to a friend.".into(),
                    taken: false,
                },
            );
        }
        if b.blocked.iter().any(|(k, _)| *k == key) {
            let title = format!("{} is blocked. Unblock and send a request?", card.name);
            return self.ask(
                c,
                Ask::Unblock(Box::new(card), Some(proof)),
                title,
                String::new(),
            );
        }
        if b.friends.iter().any(|f| f.key == key) {
            return self.typed_out(
                c,
                Effect::Typed {
                    text: format!("{} is already your friend.", card.name),
                    taken: false,
                },
            );
        }
        self.send_request(c, card, Some(proof));
    }
}

/// C6 result lines (2.10.1); C10's are `long_result`.
pub(super) fn invite_result(name: &str, o: Outcome) -> String {
    match o {
        Outcome::Yes => format!("You and {name} are now friends."),
        Outcome::No => format!("{name} declined your request"),
        Outcome::Waiting => {
            format!("Sent to {name}. You'll be friends as soon as their Holm is on.")
        }
    }
}

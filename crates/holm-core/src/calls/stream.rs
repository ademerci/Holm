//! The stream half of the Desk (`streams-and-calls.md` H, V, R.1 to R.5, G's effects and P.4 for streams): the
//! tables *Stream host*, *Viewer on the streamer*, *Stream invitation* and *Watch window*, and the LIVE badge.

use super::*;
use holm_base::picture::{QualityKind, Rtt};
use holm_social::calls::{FpsLine, StreamAsk, StreamReconnect, activity, badge_text, check_stream};

const R02_STREAM: &str = "Error HM-R02 · offline, Holm closed, or the invitation didn't reach them";
const S01: (&str, &str) = (
    "Couldn't read the screen",
    "Error HM-S01 · the screen couldn't be captured",
);
const VIEWERS: usize = 16;

#[derive(Debug)]
pub(crate) struct Viewer {
    pub(crate) id: u32,
    pub(crate) friend: Friend,
    secret: [u8; 16],
    pub(crate) op: Option<OpId>,
    pub(crate) connected: bool,
    paced: bool,
    rtt: Rtt,
    rc: StreamReconnect,
}

#[derive(Debug)]
pub(crate) struct Host {
    pub(crate) quality: i32,
    pub(crate) viewers: Vec<Viewer>,
    since: Mono,
    capture: OpId,
    pub(crate) badge: u32,
    live_card: u32,
    measured: Option<(u32, u32)>,
    shown: bool,
}

#[derive(Debug)]
pub(crate) struct Asking {
    pub(crate) friend: Friend,
    pub(crate) secret: [u8; 16],
    pub(crate) op: Option<OpId>,
    pub(crate) post: Option<OpId>,
    pub(crate) clicked: Mono,
    pub(crate) card: u32,
}

#[derive(Debug)]
pub(crate) struct Invitation {
    friend: Friend,
    /// `None`: the note had no whole 16-byte secret; its channel cannot open (findings, Round 4).
    secret: Option<[u8; 16]>,
    op: Option<OpId>,
    met: bool,
    link_gone: bool,
    card: u32,
    shown: bool,
}

/// The states of the table *Watch window*.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WSt {
    Connecting,
    Showing,
    Reconnecting,
    Over,
}

#[derive(Debug)]
pub(crate) struct Watch {
    pub(crate) window: u32,
    friend: Friend,
    secret: Option<[u8; 16]>,
    pub(crate) op: Option<OpId>,
    rc: StreamReconnect,
    next: u32,
    pub(crate) state: WSt,
    fps: FpsLine,
    fps_text: String,
    pictured: bool,
    pub(crate) text: String,
    full: bool,
}

#[derive(Debug)]
pub(crate) struct Streams {
    share: Share,
    share_activity: bool,
    screen: Option<u32>,
    anchor: Option<(i32, i32, f64)>,
    pub(crate) host: Option<Host>,
    pub(crate) asking: Option<Asking>,
    pub(crate) invite: Option<Invitation>,
    pub(crate) watching: Vec<Watch>,
    warning: Option<(Friend, u32)>,
    activity: Activity,
    next_viewer: u32,
}

impl Default for Streams {
    fn default() -> Self {
        Streams {
            share: Share::Available,
            share_activity: true,
            screen: None,
            anchor: None,
            host: None,
            asking: None,
            invite: None,
            watching: Vec::new(),
            warning: None,
            activity: Activity::None,
            next_viewer: 1,
        }
    }
}

fn info(id: u32, title: String, line: &str, ms: u64) -> Card {
    Card {
        kind: CardKind::CallInfo,
        id,
        title,
        line: line.into(),
        buttons: Vec::new(),
        hide_ms: Some(ms),
    }
}

fn offer_card(id: u32, name: &str) -> Card {
    Card {
        kind: CardKind::StreamOffer,
        id,
        title: format!("{name} is streaming"),
        line: "Watch their screen?".into(),
        buttons: vec!["Watch", "Not now"],
        hide_ms: None,
    }
}

/// `storage.md` S10 for how the last attempt of a watch window ended.
fn lost_reason(end: LinkEnd) -> &'static str {
    match end {
        LinkEnd::NobodyCame {
            reached_relay: true,
        } => "Error HM-R02 · the other side didn't come to the relay in time",
        LinkEnd::NobodyCame {
            reached_relay: false,
        } => "Error HM-R01 · couldn't reach the relay",
        LinkEnd::Closed => "Error HM-R03 · the connection was closed",
        _ => "Error HM-R03 · the connection dropped",
    }
}

impl State {
    /// Handles the stream events; gives back the ones that belong to the call.
    pub(super) fn stream_event(&mut self, c: &mut C, e: Event) -> Option<Event> {
        match e {
            Event::StreamTo(f) => self.stream_to(c, f, false),
            Event::StopStreaming => self.stop_stream(c, true),
            Event::StopWatching(w) => self.stop_watching(c, w),
            Event::ToggleFullScreen(w) => {
                if let Some(x) = self.s.watching.iter_mut().find(|x| x.window == w) {
                    x.full = !x.full;
                    c.emit(Effect::SetFullscreen(w, x.full));
                    self.stream_view(c);
                }
            }
            Event::BadgeMeasured {
                window,
                width,
                height,
            } => {
                if let Some(h) = self.s.host.as_mut().filter(|h| h.badge == window) {
                    h.measured = Some((width, height));
                    self.place_badge(c);
                }
            }
            Event::StreamNote {
                from,
                age_s,
                secret,
                ticket,
            } => self.stream_note(c, from, age_s, secret, ticket),
            Event::Ack { op, rtt_ms } => self.ack(c, op, rtt_ms),
            Event::Picture { op, width, height } => self.picture(c, op, width, height),
            Event::CaptureFailed { op, kind } => self.capture_failed(c, op, kind),
            Event::BlackRects(v) => {
                // H.5, H.8: every list after `ShareStarted` goes to the capturer, also an empty one.
                if self.s.host.is_some() {
                    c.emit(Effect::CaptureMask(v));
                }
            }
            Event::NotchScreen(id) => self.s.screen = Some(id),
            Event::NotchAnchor { cx, top, scale_pct } => {
                self.s.anchor = Some((cx, top, f64::from(scale_pct) / 100.0));
                self.place_badge(c);
            }
            Event::ScreenShare(x) => self.s.share = x,
            Event::ShareActivity(on) => {
                self.s.share_activity = on;
                self.activity(c);
            }
            Event::PostAnswer { post, answer }
                if self.s.asking.as_ref().is_some_and(|a| a.post == Some(post)) =>
            {
                self.stream_posted(c, answer)
            }
            Event::LinkPhase { op, phase } if self.stream_op(op) => self.stream_phase(c, op, phase),
            Event::LinkEnded { op, end } if self.stream_op(op) => self.stream_ended(c, op, end),
            Event::CardShown {
                kind: CardKind::StreamOffer,
                id,
                ..
            } => self.offer_shown(c, id),
            Event::CardRefused { kind, id } if self.stream_card(kind, id) => {
                self.stream_card_refused(c, kind, id)
            }
            Event::CardDismissed { kind, id } if self.stream_card(kind, id) => {
                if kind == CardKind::StreamOffer {
                    let name = self
                        .s
                        .invite
                        .as_ref()
                        .expect("invitation")
                        .friend
                        .name
                        .clone();
                    c.emit(Effect::Card(offer_card(id, &name)));
                } else if self.s.warning.as_ref().is_some_and(|w| w.1 == id) {
                    self.drop_warning(c);
                }
            }
            Event::CardAnswered { kind, id, button } if self.stream_card(kind, id) => {
                self.stream_card_answered(c, kind, id, button)
            }
            e => return Some(e),
        }
        self.publish_flags(c);
        None
    }

    fn stream_op(&self, op: OpId) -> bool {
        let s = &self.s;
        s.asking.as_ref().is_some_and(|a| a.op == Some(op))
            || s.invite.as_ref().is_some_and(|i| i.op == Some(op))
            || s.host
                .as_ref()
                .is_some_and(|h| h.viewers.iter().any(|v| v.op == Some(op)))
            || s.watching.iter().any(|w| w.op == Some(op))
    }

    fn stream_card(&self, kind: CardKind, id: u32) -> bool {
        match kind {
            CardKind::StreamOffer => self.s.invite.as_ref().is_some_and(|i| i.card == id),
            CardKind::CallWait => {
                self.s.asking.as_ref().is_some_and(|a| a.card == id)
                    || self.s.warning.as_ref().is_some_and(|w| w.1 == id)
            }
            _ => false,
        }
    }

    pub(super) fn call_before_answer(&self) -> bool {
        matches!(
            self.call.as_ref().map(|k| k.state),
            Some(St::Calling | St::RingingOut | St::RingingIn | St::Accepting | St::BusyHold)
        )
    }

    // ---- P.1, H.1 to H.4: asking ----

    fn stream_to(&mut self, c: &mut C, f: Friend, confirmed: bool) {
        let host = self.s.host.as_ref();
        let ask = StreamAsk {
            permit_open: self.permit,
            identity: self.identity,
            beam_on: self.beam,
            watching_already: host.is_some_and(|h| h.viewers.iter().any(|v| v.friend.key == f.key)),
            viewers: host.map_or(0, |h| h.viewers.len()),
            same_friend_waits: self
                .s
                .asking
                .as_ref()
                .is_some_and(|a| a.friend.key == f.key),
            capture_ok: self.s.share != Share::Missing,
            busy: self.busy,
            own_invitation_waits: self.s.asking.is_some(),
            call_before_answer: self.call_before_answer(),
            update_installs: self.update,
        };
        if let Err(r) = check_stream(&ask) {
            match r {
                Refusal::NeedIdentity => c.emit(Effect::Fact(CallFact::IdentityNeed)),
                Refusal::NoCapture => {
                    let id = self.id();
                    c.emit(Effect::Card(info(id, S01.0.into(), S01.1, 5 * S)));
                }
                _ => {}
            }
            if let Some(t) = r.text(true, &f.name) {
                popout(c, false, t, 4 * S);
            }
            return;
        }
        if !confirmed && self.s.share == Share::Wayland && self.s.host.is_none() {
            // H.4: a second `StreamTo` replaces a waiting warning.
            self.drop_warning(c);
            let id = self.id();
            c.emit(Effect::Card(Card {
                kind: CardKind::CallWait,
                id,
                title: format!(
                    "Only some windows will be visible to {} on this desktop",
                    f.name
                ),
                line: String::new(),
                buttons: vec!["Share", "Cancel"],
                hide_ms: None,
            }));
            self.s.warning = Some((f, id));
            return;
        }
        let key = hex(&f.key);
        let now_s = c.now.wall.0.div_euclid(1000);
        let at_s = self.pace.at(&key, SendClass::Offer, now_s);
        if at_s > now_s {
            let t = wait_text(true, &f.name, c.now.wall.0, at_s * 1000);
            popout(c, false, t, 4 * S);
            return;
        }
        self.pace.sent(&key, SendClass::Offer, now_s);
        let secret: [u8; 16] = c.seed.0[..16].try_into().expect("32-byte seed");
        let post = c.next_op();
        c.emit(Effect::SendNote {
            post,
            to: f.key.clone(),
            secret,
            stream: true,
        });
        let id = self.id();
        c.emit(Effect::Card(wait_card(
            id,
            format!("Asking {} to watch…", f.name),
            "Sending the invitation",
            "Cancel",
        )));
        c.arm(TimerKey::StreamAskEnd, after(c, 70 * S));
        self.s.asking = Some(Asking {
            friend: f,
            secret,
            op: None,
            post: Some(post),
            clicked: c.now.mono,
            card: id,
        });
    }

    fn drop_warning(&mut self, c: &mut C) {
        if let Some((_, id)) = self.s.warning.take() {
            c.emit(Effect::CardDone(CardKind::CallWait, id));
        }
    }

    fn stream_posted(&mut self, c: &mut C, answer: PostAnswer) {
        let a = self.s.asking.as_mut().expect("asking");
        a.post = None;
        let since = c.now.mono.0 - a.clicked.0;
        match answer {
            PostAnswer::Posted => {
                let op = c.next_op();
                a.op = Some(op);
                c.emit(Effect::Start {
                    op,
                    link: Link::Viewer,
                    secret: a.secret,
                    attempt: 0,
                    wait_ms: (60 * S).min((69 * S).saturating_sub(since)),
                    number: 0,
                });
                let t = format!("Waiting for {}…", a.friend.name);
                c.emit(Effect::Card(wait_card(
                    a.card,
                    t,
                    "Invitation sent · their notch shows Watch",
                    "Cancel",
                )));
            }
            PostAnswer::Later { at, status: None } => {
                if since + ((at - c.now.wall.0).max(0) as u64) < 70 * S {
                    c.arm(TimerKey::StreamRepost, Due::wall(Wall(at), 0));
                }
            }
            PostAnswer::Later {
                status: Some(code), ..
            } => self.ask_fail(c, &format!("Error HM-R{code:02}")),
            PostAnswer::Failed => self.ask_fail(c, "Error HM-R01"),
        }
    }

    /// M.2: "Couldn't stream to {name}" with its line, 10 s, and `SendFailed`.
    fn ask_fail(&mut self, c: &mut C, line: &str) {
        let Some(a) = self.s.asking.as_ref() else {
            return;
        };
        c.emit(Effect::Fact(CallFact::SendFailed(a.friend.key.clone())));
        let t = format!("Couldn't stream to {}", a.friend.name);
        self.ask_close(c, Some((t, line.to_string(), 10 * S)));
    }

    fn ask_didnt_answer(&mut self, c: &mut C, line: &str) {
        let Some(a) = self.s.asking.as_ref() else {
            return;
        };
        let (key, t) = (
            a.friend.key.clone(),
            format!("{} didn't answer", a.friend.name),
        );
        self.paced_no(c, &key);
        self.ask_close(c, Some((t, line.to_string(), 10 * S)));
    }

    /// Ends the asking: link and post cancelled, the card becomes the result or goes.
    fn ask_close(&mut self, c: &mut C, result: Option<(String, String, u64)>) {
        let Some(a) = self.s.asking.take() else {
            return;
        };
        for op in [a.op, a.post].into_iter().flatten() {
            c.cancel(op);
        }
        c.disarm(TimerKey::StreamAskEnd);
        c.disarm(TimerKey::StreamRepost);
        c.emit(Effect::CardDone(CardKind::CallWait, a.card));
        if let Some((title, line, ms)) = result {
            let id = self.id();
            c.emit(Effect::Card(info(id, title, &line, ms)));
        }
        self.stream_view(c);
        self.maybe_end(c);
    }

    fn stream_repost(&mut self, c: &mut C) {
        let Some(a) = self.s.asking.as_mut().filter(|a| a.op.is_none()) else {
            return;
        };
        let key = hex(&a.friend.key);
        let now_s = c.now.wall.0.div_euclid(1000);
        let at_s = self.pace.at(&key, SendClass::Offer, now_s);
        if at_s <= now_s {
            self.pace.sent(&key, SendClass::Offer, now_s);
            let post = c.next_op();
            a.post = Some(post);
            c.emit(Effect::SendNote {
                post,
                to: a.friend.key.clone(),
                secret: a.secret,
                stream: true,
            });
        } else if ((at_s - now_s) as u64) * S + (c.now.mono.0 - a.clicked.0) < 70 * S {
            c.arm(TimerKey::StreamRepost, Due::wall(Wall(at_s * 1000), 0));
        }
    }

    // ---- H.2, H.5, R.3: phases and ends of the links ----

    fn stream_phase(&mut self, c: &mut C, op: OpId, phase: Phase) {
        if let Some(a) = self.s.asking.as_ref().filter(|a| a.op == Some(op)) {
            match phase {
                Phase::Met => {
                    let t = format!("{}'s notch is open", a.friend.name);
                    c.emit(Effect::Card(wait_card(
                        a.card,
                        t,
                        "Waiting for them to click Watch…",
                        "Cancel",
                    )));
                }
                Phase::Watching { paced } => self.watching(c, paced),
                Phase::NotNow => {
                    let (key, t) = (
                        a.friend.key.clone(),
                        format!("{} can't watch now", a.friend.name),
                    );
                    self.paced_no(c, &key);
                    self.s.asking.as_mut().expect("asking").op = None;
                    c.forget(op);
                    let r = (t, "They clicked Not now, or are busy".into(), 5 * S);
                    self.ask_close(c, Some(r));
                }
                _ => {}
            }
            return;
        }
        if let Some(i) = self.s.invite.as_mut().filter(|i| i.op == Some(op)) {
            if phase == Phase::Met {
                i.met = true;
            }
            return;
        }
        let Some(h) = self.s.host.as_mut() else {
            return;
        };
        let Some(ix) = h.viewers.iter().position(|v| v.op == Some(op)) else {
            return;
        };
        match phase {
            Phase::Watching { paced } => {
                let v = &mut h.viewers[ix];
                v.connected = true;
                v.paced = paced;
                self.stream_view(c);
                self.activity(c);
            }
            // A reconnect whose first message is not Watch: removed for good.
            Phase::NotNow => {
                c.cancel(op);
                self.remove_viewer(c, ix);
            }
            _ => {}
        }
    }

    /// H.2, H.5: the asked friend watches.
    fn watching(&mut self, c: &mut C, paced: bool) {
        let a = self.s.asking.take().expect("asking");
        let op = a.op.expect("asking link");
        c.disarm(TimerKey::StreamAskEnd);
        c.disarm(TimerKey::StreamRepost);
        c.emit(Effect::CardDone(CardKind::CallWait, a.card));
        if self
            .s
            .host
            .as_ref()
            .is_some_and(|h| h.viewers.len() >= VIEWERS)
        {
            // H.12, X25: a 17th Watch is answered by closing its channel.
            c.cancel(op);
            self.stream_view(c);
            return;
        }
        let line = format!(
            "{} is watching your screen · Stop in the red badge",
            a.friend.name
        );
        c.emit(Effect::Card(info(
            a.card,
            "You're live".into(),
            &line,
            5 * S,
        )));
        if self.s.host.is_none() {
            let Some(screen) = self.s.screen else {
                // G.3: no `NotchScreen` when going live.
                end_link(c, Some(op));
                c.emit(Effect::Card(info(a.card, S01.0.into(), S01.1, 5 * S)));
                return;
            };
            let capture = c.next_op();
            c.emit(Effect::Fact(CallFact::ShareStarted));
            c.emit(Effect::CaptureStart {
                op: capture,
                screen,
            });
            c.emit(Effect::Fact(CallFact::WentLive));
            let badge = self.id();
            c.emit(Effect::CreateWindow(badge, WindowKind::Badge));
            self.s.host = Some(Host {
                quality: QualityKind::Stream.start(),
                viewers: Vec::new(),
                since: c.now.mono,
                capture,
                badge,
                live_card: a.card,
                measured: None,
                shown: false,
            });
        }
        let id = self.s.next_viewer;
        self.s.next_viewer += 1;
        let h = self.s.host.as_mut().expect("host");
        h.live_card = a.card;
        h.viewers.push(Viewer {
            id,
            friend: a.friend,
            secret: a.secret,
            op: Some(op),
            connected: true,
            paced,
            rtt: Rtt::default(),
            rc: StreamReconnect::default(),
        });
        self.stream_view(c);
        self.activity(c);
    }

    fn stream_ended(&mut self, c: &mut C, op: OpId, end: LinkEnd) {
        if self.s.asking.as_ref().is_some_and(|a| a.op == Some(op)) {
            self.s.asking.as_mut().expect("asking").op = None;
            match end {
                LinkEnd::NobodyCame {
                    reached_relay: true,
                } => self.ask_didnt_answer(c, R02_STREAM),
                LinkEnd::NobodyCame { .. } => self.ask_fail(c, "Error HM-R01"),
                LinkEnd::AddressRefused => self.ask_fail(c, "this relay address is not allowed"),
                _ => self.ask_fail(c, "Error HM-P01"),
            }
            return;
        }
        if self.s.invite.as_ref().is_some_and(|i| i.op == Some(op)) {
            let i = self.s.invite.as_mut().expect("invitation");
            i.op = None;
            let name = i.friend.name.clone();
            match end {
                // V.2: the streamer ended or closed; the card goes.
                LinkEnd::Clean => self.offer_gone(c, None),
                LinkEnd::Closed if i.met => self.offer_gone(c, None),
                LinkEnd::AddressRefused => {
                    self.offer_gone(c, None);
                    let id = self.id();
                    let t = format!("Couldn't stream to {name}");
                    c.emit(Effect::Card(info(
                        id,
                        t,
                        "this relay address is not allowed",
                        10 * S,
                    )));
                }
                _ => i.link_gone = true,
            }
            return;
        }
        if let Some(ix) = self.s.watching.iter().position(|w| w.op == Some(op)) {
            self.s.watching[ix].op = None;
            self.watch_ended(c, ix, end);
            return;
        }
        let Some(h) = self.s.host.as_mut() else {
            return;
        };
        let Some(ix) = h.viewers.iter().position(|v| v.op == Some(op)) else {
            return;
        };
        let v = &mut h.viewers[ix];
        v.op = None;
        match end {
            LinkEnd::Clean | LinkEnd::AddressRefused => self.remove_viewer(c, ix),
            _ => {
                // R.3: at once after a connection, 1 s after a failed attempt.
                let (id, was) = (v.id, v.connected);
                v.connected = false;
                if was {
                    self.viewer_retry(c, id);
                } else {
                    c.arm(TimerKey::ViewerRetry(id), after(c, S));
                }
                self.stream_view(c);
                self.activity(c);
            }
        }
    }

    fn viewer_retry(&mut self, c: &mut C, id: u32) {
        let Some(h) = self.s.host.as_mut() else {
            return;
        };
        let Some(ix) = h.viewers.iter().position(|v| v.id == id) else {
            return;
        };
        let v = &mut h.viewers[ix];
        match v.rc.next_attempt() {
            None => self.remove_viewer(c, ix),
            Some(attempt) => {
                let op = c.next_op();
                v.op = Some(op);
                c.emit(Effect::Start {
                    op,
                    link: Link::Viewer,
                    secret: v.secret,
                    attempt,
                    wait_ms: 12 * S,
                    number: 0,
                });
            }
        }
    }

    fn remove_viewer(&mut self, c: &mut C, ix: usize) {
        let h = self.s.host.as_mut().expect("host");
        let v = h.viewers.remove(ix);
        c.disarm(TimerKey::ViewerRetry(v.id));
        self.stream_view(c);
        self.activity(c);
        self.maybe_end(c);
    }

    /// H.11: the stream ends by itself when no viewer, invitation or reconnect is left.
    fn maybe_end(&mut self, c: &mut C) {
        if self.s.asking.is_none() && self.s.host.as_ref().is_some_and(|h| h.viewers.is_empty()) {
            self.stop_stream(c, true);
        }
    }

    fn ack(&mut self, c: &mut C, op: OpId, rtt_ms: u32) {
        let Some(h) = self.s.host.as_mut() else {
            return;
        };
        let Some(v) = h
            .viewers
            .iter_mut()
            .find(|v| v.op == Some(op) && v.connected)
        else {
            return;
        };
        // G.6: smoothed, then one step by the largest rtt of all viewers.
        v.rtt.add(f64::from(rtt_ms));
        let max = h.viewers.iter().map(|v| v.rtt.0).fold(0.0, f64::max);
        let q = QualityKind::Stream.step(h.quality, max);
        if q != h.quality {
            h.quality = q;
            c.emit(Effect::CaptureQuality(q));
        }
    }

    fn capture_failed(&mut self, c: &mut C, op: OpId, kind: CaptureFail) {
        let Some(h) = self.s.host.as_mut().filter(|h| h.capture == op) else {
            return;
        };
        match kind {
            CaptureFail::Skipped => {}
            CaptureFail::TooLarge => {
                h.quality = 30;
                c.emit(Effect::CaptureQuality(30));
            }
            CaptureFail::NoScreen => {
                // G.3: the HM-S01 card replaces "You're live"; H.11 without the pop-out.
                let id = h.live_card;
                c.emit(Effect::Card(info(id, S01.0.into(), S01.1, 5 * S)));
                self.stop_stream(c, false);
            }
        }
    }

    /// H.11 (CAL-009): *Stop*, Beam off, an update, `Ending`, or the stream ended by itself.
    fn stop_stream(&mut self, c: &mut C, popout_text: bool) {
        let Some(h) = self.s.host.take() else {
            return;
        };
        c.emit(Effect::CaptureStop(h.capture));
        c.forget(h.capture);
        for v in h.viewers {
            if v.connected {
                end_link(c, v.op);
            } else if let Some(op) = v.op {
                c.cancel(op);
            }
            c.disarm(TimerKey::ViewerRetry(v.id));
        }
        self.ask_close(c, None);
        c.emit(Effect::Fact(CallFact::ShareEnded));
        c.emit(Effect::DestroyWindow(h.badge));
        if popout_text {
            popout(c, false, "Stream ended".into(), 4 * S);
        }
        let minutes = (c.now.mono.0 - h.since.0) / 60_000;
        if minutes > 0 {
            c.emit(Effect::Fact(CallFact::StreamedMinutes(minutes)));
        }
        self.stream_view(c);
        self.activity(c);
    }

    /// H.7: `Place` once measured and anchored, `Show` the first time.
    fn place_badge(&mut self, c: &mut C) {
        let Some((cx, top, s)) = self.s.anchor else {
            return;
        };
        let Some(h) = self.s.host.as_mut() else {
            return;
        };
        let Some((w, ht)) = h.measured else {
            return;
        };
        let (w, ht) = (
            (f64::from(w) * s).round() as i32,
            (f64::from(ht) * s).round() as i32,
        );
        let y = top + (40.0 * s).round() as i32;
        c.emit(Effect::Place(h.badge, [cx - w / 2, y, w, ht]));
        if !h.shown {
            h.shown = true;
            c.emit(Effect::Show(h.badge));
        }
    }

    // ---- V: a friend's invitation and the watch windows ----

    fn stream_note(&mut self, c: &mut C, from: Friend, age_s: i64, secret: Vec<u8>, ticket: u64) {
        c.emit(Effect::Done(ticket));
        c.emit(Effect::Fact(CallFact::CallHeard(from.key.clone())));
        if note_dropped(false, age_s, &secret, &mut self.seen, c.now.mono.0) {
            return;
        }
        let secret = <[u8; 16]>::try_from(secret).ok();
        if !self.beam
            || self.busy
            || self.s.asking.is_some()
            || self.call_before_answer()
            || self.update
        {
            // V.1: automatic Not now, through a decline place (C.6).
            if let Some(secret) = secret {
                let link = Link::AutoNotNow;
                self.take_no(c, No::Auto { secret, link });
            }
            return;
        }
        if let Some(old) = self.s.invite.take() {
            c.emit(Effect::CardDone(CardKind::StreamOffer, old.card));
            self.not_now(c, old);
        }
        let id = self.id();
        c.emit(Effect::Card(offer_card(id, &from.name)));
        c.arm(TimerKey::InviteEnd, after(c, 45 * S));
        self.s.invite = Some(Invitation {
            friend: from,
            secret,
            op: None,
            met: false,
            link_gone: false,
            card: id,
            shown: false,
        });
    }

    /// Not now on the invitation's link (or an automatic one before any link), through a decline place.
    fn not_now(&mut self, c: &mut C, i: Invitation) {
        match (i.op, i.secret) {
            (Some(op), _) => self.take_no(
                c,
                No::Op {
                    op,
                    what: Send::NotNow,
                },
            ),
            (None, Some(secret)) if !i.shown => {
                let link = Link::AutoNotNow;
                self.take_no(c, No::Auto { secret, link });
            }
            _ => {}
        }
    }

    /// The invitation card goes; `no` says whether Not now is sent (`Some(declined)`: also `OfferDeclined`).
    fn offer_gone(&mut self, c: &mut C, no: Option<bool>) {
        let Some(i) = self.s.invite.take() else {
            return;
        };
        c.disarm(TimerKey::InviteEnd);
        c.emit(Effect::CardDone(CardKind::StreamOffer, i.card));
        match no {
            Some(declined) => {
                if declined {
                    c.emit(Effect::Fact(CallFact::OfferDeclined(i.friend.key.clone())));
                }
                if !i.link_gone {
                    self.not_now(c, i);
                }
            }
            None => {
                if let Some(op) = i.op {
                    c.cancel(op);
                }
            }
        }
    }

    fn offer_shown(&mut self, c: &mut C, id: u32) {
        let Some(i) = self.s.invite.as_mut().filter(|i| i.card == id && !i.shown) else {
            return;
        };
        i.shown = true;
        let Some(secret) = i.secret else {
            i.link_gone = true;
            return;
        };
        let op = c.next_op();
        i.op = Some(op);
        c.emit(Effect::Start {
            op,
            link: Link::Watch,
            secret,
            attempt: 0,
            wait_ms: 25 * S,
            number: 0,
        });
    }

    fn stream_card_refused(&mut self, c: &mut C, kind: CardKind, id: u32) {
        if kind == CardKind::StreamOffer {
            self.offer_gone(c, Some(false));
        } else if self.s.warning.as_ref().is_some_and(|w| w.1 == id) {
            self.s.warning = None;
            let t = Refusal::Busy.text(true, "").expect("text");
            popout(c, false, t, 4 * S);
        }
    }

    fn stream_card_answered(&mut self, c: &mut C, kind: CardKind, id: u32, button: u8) {
        if kind == CardKind::StreamOffer {
            if button != 1 {
                self.offer_gone(c, Some(true));
                return;
            }
            if !self.permit {
                popout(c, false, "first.not-yet".into(), 4 * S);
                return;
            }
            self.guard_until = Mono(c.now.mono.0 + 600);
            c.emit(Effect::Fact(CallFact::AcceptClicked));
            let i = self.s.invite.take().expect("invitation");
            c.disarm(TimerKey::InviteEnd);
            c.emit(Effect::CardDone(CardKind::StreamOffer, i.card));
            let window = self.id();
            c.emit(Effect::CreateWindow(window, WindowKind::Viewer));
            let mut w = Watch {
                window,
                text: format!("Connecting to {}…", i.friend.name),
                friend: i.friend,
                secret: i.secret,
                op: None,
                rc: StreamReconnect::default(),
                next: 0,
                state: WSt::Connecting,
                fps: FpsLine::default(),
                fps_text: String::new(),
                pictured: false,
                full: false,
            };
            match i.op.filter(|_| !i.link_gone) {
                Some(op) => {
                    send(c, op, Send::Watch);
                    w.op = Some(op);
                    self.s.watching.push(w);
                }
                None => {
                    // V.3: the watch link is gone; the window goes through R.2.
                    self.s.watching.push(w);
                    let ix = self.s.watching.len() - 1;
                    self.watch_ended(
                        c,
                        ix,
                        LinkEnd::NobodyCame {
                            reached_relay: true,
                        },
                    );
                }
            }
            self.stream_view(c);
        } else if self.s.warning.as_ref().is_some_and(|w| w.1 == id) {
            let (f, _) = self.s.warning.take().expect("warning");
            c.emit(Effect::CardDone(CardKind::CallWait, id));
            if button == 1 {
                self.stream_to(c, f, true);
            }
        } else if c.now.mono >= self.guard_until {
            // H.3: *Cancel* after the 600 ms guard; nothing goes to the viewer.
            self.ask_close(c, Some(("Cancelled".into(), String::new(), 5 * S)));
        }
    }

    fn watch_ended(&mut self, c: &mut C, ix: usize, end: LinkEnd) {
        let w = &mut self.s.watching[ix];
        if w.state == WSt::Over {
            return;
        }
        let name = w.friend.name.clone();
        let over = |w: &mut Watch, text: String| {
            w.state = WSt::Over;
            w.text = text;
        };
        match end {
            LinkEnd::Clean => over(w, format!("{name} stopped streaming")),
            LinkEnd::Refused => over(w, format!("Stopped watching {name}'s stream")),
            LinkEnd::AddressRefused => over(
                w,
                format!("Lost connection to {name}'s stream · this relay address is not allowed"),
            ),
            _ if w.secret.is_none() => over(
                w,
                format!(
                    "Lost connection to {name}'s stream · Error HM-P01 · unexpected data from the other side"
                ),
            ),
            _ => match w.rc.next_attempt() {
                Some(n) => {
                    w.state = WSt::Reconnecting;
                    w.next = n;
                    w.text = format!("Connection lost · Reconnecting to {name} ({n}/5)…");
                    c.arm(TimerKey::WatchRetry(w.window), after(c, S));
                }
                None => over(
                    w,
                    format!("Lost connection to {name}'s stream · {}", lost_reason(end)),
                ),
            },
        }
        self.stream_view(c);
    }

    /// R.2: after the 1 s pause, a watch link on `reconnect_secret(attempt)`, 12 s meeting, Watch first.
    fn watch_retry(&mut self, c: &mut C, window: u32) {
        let Some(w) = self
            .s
            .watching
            .iter_mut()
            .find(|w| w.window == window && w.state == WSt::Reconnecting)
        else {
            return;
        };
        let op = c.next_op();
        w.op = Some(op);
        c.emit(Effect::Start {
            op,
            link: Link::Watch,
            secret: w.secret.expect("checked before the retry"),
            attempt: w.next,
            wait_ms: 12 * S,
            number: 0,
        });
        send(c, op, Send::Watch);
    }

    fn picture(&mut self, c: &mut C, op: OpId, width: u32, height: u32) {
        let Some(w) = self
            .s
            .watching
            .iter_mut()
            .find(|w| w.op == Some(op) && w.state != WSt::Over)
        else {
            return;
        };
        if !w.pictured {
            w.pictured = true;
            c.emit(Effect::Fact(CallFact::FirstPictureWatched));
        }
        w.state = WSt::Showing;
        w.text.clear();
        if let Some(line) = w.fps.picture(c.now.mono.0, width, height) {
            w.fps_text = line;
        }
        self.stream_view(c);
    }

    /// V.7: End (finish the message, then End), shut, destroy the window.
    fn stop_watching(&mut self, c: &mut C, window: u32) {
        let Some(ix) = self.s.watching.iter().position(|w| w.window == window) else {
            return;
        };
        let w = self.s.watching.remove(ix);
        match w.state {
            WSt::Connecting | WSt::Showing => end_link(c, w.op),
            WSt::Reconnecting => {
                if let Some(op) = w.op {
                    c.cancel(op);
                }
                c.disarm(TimerKey::WatchRetry(window));
            }
            WSt::Over => {}
        }
        c.emit(Effect::DestroyWindow(window));
        self.stream_view(c);
    }

    // ---- Beam off, update, Ending, P.4 ----

    /// Beam off (`update` false) or `UpdateInstalling(true)`: H.3, H.4, H.11, V.2; watch windows stay (CAL-007).
    pub(super) fn streams_off(&mut self, c: &mut C, update: bool) {
        self.drop_warning(c);
        let cancelled = (!update).then(|| ("Cancelled".into(), String::new(), 5 * S));
        self.ask_close(c, cancelled);
        self.stop_stream(c, true);
        self.offer_gone(c, Some(false));
        self.publish_flags(c);
    }

    pub(super) fn streams_ending(&mut self, c: &mut C) {
        self.drop_warning(c);
        self.ask_close(c, None);
        self.stop_stream(c, true);
        self.offer_gone(c, None);
        let windows: Vec<u32> = self.s.watching.iter().map(|w| w.window).collect();
        for w in windows {
            self.stop_watching(c, w);
        }
    }

    /// P.4: everything with that key ends at once (`None`: every friend); no Not now, no pause.
    pub(super) fn streams_friend_gone(&mut self, c: &mut C, key: Option<&[u8]>) {
        let hit = |k: &[u8]| key.is_none_or(|x| x == k);
        if self.s.warning.as_ref().is_some_and(|w| hit(&w.0.key)) {
            self.drop_warning(c);
        }
        if self.s.asking.as_ref().is_some_and(|a| hit(&a.friend.key)) {
            self.ask_close(c, None);
        }
        if self.s.invite.as_ref().is_some_and(|i| hit(&i.friend.key)) {
            self.offer_gone(c, None);
        }
        let windows: Vec<u32> = self
            .s
            .watching
            .iter()
            .filter(|w| hit(&w.friend.key))
            .map(|w| w.window)
            .collect();
        for w in windows {
            self.stop_watching(c, w);
        }
        while let Some(ix) = self
            .s
            .host
            .as_ref()
            .and_then(|h| h.viewers.iter().position(|v| hit(&v.friend.key)))
        {
            let v = &mut self.s.host.as_mut().expect("host").viewers[ix];
            if v.connected {
                end_link(c, v.op.take());
            } else if let Some(op) = v.op.take() {
                c.cancel(op);
            }
            self.remove_viewer(c, ix);
        }
        self.publish_flags(c);
    }

    pub(super) fn stream_timer(&mut self, c: &mut C, key: TimerKey) {
        match key {
            TimerKey::StreamAskEnd => self.ask_didnt_answer(c, R02_STREAM),
            TimerKey::StreamRepost => self.stream_repost(c),
            TimerKey::InviteEnd => self.offer_gone(c, Some(true)),
            TimerKey::ViewerRetry(id) => self.viewer_retry(c, id),
            TimerKey::WatchRetry(w) => self.watch_retry(c, w),
            _ => {}
        }
    }

    // ---- Views and activity ----

    fn stream_view(&mut self, c: &mut C) {
        let badge = self.s.host.as_ref().and_then(|h| {
            let names: Vec<&str> = h
                .viewers
                .iter()
                .filter(|v| v.connected)
                .map(|v| v.friend.name.as_str())
                .collect();
            let reconnecting = h.viewers.iter().any(|v| !v.connected);
            badge_text(&names, self.s.asking.is_some(), reconnecting)
        });
        let windows = self
            .s
            .watching
            .iter()
            .map(|w| WatchView {
                window: w.window,
                title: format!("{}'s screen", w.friend.name),
                fps: w.fps_text.clone(),
                text: w.text.clone(),
                opacity: match w.state {
                    WSt::Reconnecting => 45,
                    WSt::Over => 25,
                    _ => 100,
                },
                full_screen: w.full,
            })
            .collect();
        c.emit(Effect::StreamView(StreamView { badge, windows }));
    }

    /// H.13: one `Activity` at a time, on each change.
    fn activity(&mut self, c: &mut C) {
        let n = self
            .s
            .host
            .as_ref()
            .map_or(0, |h| h.viewers.iter().filter(|v| v.connected).count());
        // shortcut: the call in another app (X.3) is not held by the Desk yet; add it when X.3 is built here.
        let a = activity(self.s.share_activity, n, None);
        if a != self.s.activity {
            self.s.activity = a.clone();
            c.emit(Effect::Fact(CallFact::Activity(a)));
        }
    }
}

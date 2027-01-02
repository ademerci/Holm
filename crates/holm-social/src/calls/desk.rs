//! Pure decisions of the Desk (`streams-and-calls.md` P, H, V, C): the order of the checks, the automatic answers,
//! texts that follow from counts, and the seen secrets.

/// H.13: one activity at a time.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Activity {
    Streaming { viewers: usize },
    InCall { app: String },
    None,
}

pub fn activity(
    share_activity: bool,
    connected_viewers: usize,
    app_call: Option<&str>,
) -> Activity {
    if share_activity && connected_viewers > 0 {
        Activity::Streaming {
            viewers: connected_viewers,
        }
    } else if let Some(app) = app_call {
        Activity::InCall {
            app: app.to_string(),
        }
    } else {
        Activity::None
    }
}

/// H.7: the badge text and tooltip. `connected` are names of connected viewers; `None` means no badge.
pub fn badge_text(
    connected: &[&str],
    inviting: bool,
    reconnecting: bool,
) -> Option<(String, String)> {
    match connected {
        [one] => Some((format!("{one} is watching"), one.to_string())),
        [] if reconnecting => Some(("Reconnecting…".into(), String::new())),
        [] if inviting => Some(("Waiting for viewers…".into(), String::new())),
        [] => None,
        many => Some((format!("{} watching", many.len()), many.join(", "))),
    }
}

/// C.10: call length as m:ss, from an hour h:mm:ss.
pub fn duration_text(secs: u64) -> String {
    let (h, m, s) = (secs / 3600, secs / 60 % 60, secs % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

/// P.1: "You can call {name} again in {n} s", `n` rounded up, at least 1.
pub fn wait_text(stream: bool, name: &str, now_ms: i64, at_ms: i64) -> String {
    let n = ((at_ms - now_ms).max(0) as u64).div_ceil(1000).max(1);
    if stream {
        format!("You can stream to {name} again in {n} s")
    } else {
        format!("You can call {name} again in {n} s")
    }
}

/// V.4: the fps line, made at the first picture 2 s or more after the last line.
#[derive(Clone, Debug, Default)]
pub struct FpsLine {
    since: Option<u64>,
    count: u32,
}

impl FpsLine {
    pub fn picture(&mut self, now: u64, w: u32, h: u32) -> Option<String> {
        let Some(since) = self.since else {
            self.since = Some(now);
            return None;
        };
        self.count += 1;
        let ms = now.saturating_sub(since);
        if ms < 2000 {
            return None;
        }
        let fps = (f64::from(self.count) * 1000.0 / ms as f64).round();
        self.since = Some(now);
        self.count = 0;
        Some(format!("{fps} fps · {w}×{h}"))
    }
}

/// Why P.1 stops a `StreamTo` or `CallFriend`, in the order checked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    NotYet,
    NeedIdentity,
    BeamOff,
    AlreadyWatching,
    Full,
    /// An invitation to the same friend waits: nothing happens.
    SameWaits,
    NoCapture,
    InCallAlready,
    Busy,
}

impl Refusal {
    pub fn text(&self, stream: bool, name: &str) -> Option<String> {
        Some(match self {
            Refusal::NotYet => "first.not-yet".into(),
            Refusal::NeedIdentity | Refusal::SameWaits | Refusal::NoCapture => return None,
            Refusal::BeamOff if stream => "Turn on Beam to stream".into(),
            Refusal::BeamOff => "Turn on Beam to call".into(),
            Refusal::AlreadyWatching => format!("{name} is watching already"),
            Refusal::Full => "The stream is full · 16 friends watch already".into(),
            Refusal::InCallAlready => "You're in a call already".into(),
            Refusal::Busy => "Busy with another transfer / Try again in a moment".into(),
        })
    }
}

/// The state P.1 reads for a `StreamTo`.
#[derive(Clone, Copy, Debug, Default)]
pub struct StreamAsk {
    pub permit_open: bool,
    pub identity: bool,
    pub beam_on: bool,
    pub watching_already: bool,
    /// Connected and reconnecting viewers.
    pub viewers: usize,
    pub same_friend_waits: bool,
    pub capture_ok: bool,
    pub busy: bool,
    pub own_invitation_waits: bool,
    pub call_before_answer: bool,
    pub update_installs: bool,
}

pub fn check_stream(a: &StreamAsk) -> Result<(), Refusal> {
    let checks = [
        (!a.permit_open, Refusal::NotYet),
        (!a.identity, Refusal::NeedIdentity),
        (!a.beam_on, Refusal::BeamOff),
        (a.watching_already, Refusal::AlreadyWatching),
        (a.viewers >= 16, Refusal::Full),
        (a.same_friend_waits, Refusal::SameWaits),
        (!a.capture_ok, Refusal::NoCapture),
        (
            a.busy || a.own_invitation_waits || a.call_before_answer || a.update_installs,
            Refusal::Busy,
        ),
    ];
    first(checks)
}

/// The state P.1 reads for a `CallFriend`.
#[derive(Clone, Copy, Debug, Default)]
pub struct CallAsk {
    pub permit_open: bool,
    pub identity: bool,
    pub beam_on: bool,
    pub call_exists: bool,
    pub busy: bool,
    pub own_invitation_waits: bool,
    pub update_installs: bool,
}

pub fn check_call(a: &CallAsk) -> Result<(), Refusal> {
    first([
        (!a.permit_open, Refusal::NotYet),
        (!a.identity, Refusal::NeedIdentity),
        (!a.beam_on, Refusal::BeamOff),
        (a.call_exists, Refusal::InCallAlready),
        (
            a.busy || a.own_invitation_waits || a.update_installs,
            Refusal::Busy,
        ),
    ])
}

fn first<const N: usize>(checks: [(bool, Refusal); N]) -> Result<(), Refusal> {
    checks
        .into_iter()
        .find(|c| c.0)
        .map_or(Ok(()), |c| Err(c.1))
}

/// C.6: the automatic answer to a call note, in the order of the chapter. `None` rings.
#[derive(Clone, Copy, Debug, Default)]
pub struct AutoAnswer {
    pub beam_on: bool,
    pub sound_missing: bool,
    pub camera_missing: bool,
    pub call_exists: bool,
    pub busy: bool,
    pub own_invitation_waits: bool,
    pub update_installs: bool,
    pub stream_invitation_waits: bool,
    pub card_refused: bool,
}

/// The Decline reason byte (`01` busy, `02` no answer), or `None` to ring.
pub fn auto_call_answer(a: &AutoAnswer) -> Option<u8> {
    if !a.beam_on || (a.sound_missing && a.camera_missing) {
        Some(0x02)
    } else if a.call_exists
        || a.busy
        || a.own_invitation_waits
        || a.update_installs
        || a.stream_invitation_waits
    {
        Some(0x01)
    } else if a.card_refused {
        Some(0x02)
    } else {
        None
    }
}

/// C.9: this side keeps its own call unless its public key (91 bytes, compared byte by byte) is the larger.
pub fn keep_own_call(own_key: &[u8], friend_key: &[u8]) -> bool {
    own_key <= friend_key
}

/// Secrets of stream and call notes taken, kept 11 minutes, at most 64 (P.2).
#[derive(Clone, Debug, Default)]
pub struct Seen(Vec<([u8; 16], u64)>);

impl Seen {
    const KEEP_MS: u64 = 11 * 60_000;

    /// Takes the secret; false when it was seen already.
    pub fn take(&mut self, secret: [u8; 16], now: u64) -> bool {
        self.0.retain(|(_, until)| *until > now);
        if self.0.iter().any(|(s, _)| *s == secret) {
            return false;
        }
        if self.0.len() == 64 {
            self.0.remove(0);
        }
        self.0.push((secret, now + Self::KEEP_MS));
        true
    }
}

/// P.2: a note dropped without answer: too old (stream 60 s, call 30 s), a call note without a whole 16-byte
/// secret, or a secret seen before. Takes the secret when the note is kept.
pub fn note_dropped(call: bool, age_s: i64, secret: &[u8], seen: &mut Seen, now: u64) -> bool {
    if age_s > if call { 30 } else { 60 } {
        return true;
    }
    let Ok(s) = <[u8; 16]>::try_from(secret) else {
        return call;
    };
    !seen.take(s, now)
}

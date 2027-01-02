//! Stream and call links (`streams-and-calls.md` *The parts*, M, R): every link meets on the transit relay with the
//! meeter of `transfer.md` M (`holm-net::beam::meet_within`), then runs the channel of `crypto.md` G.3 with the note's
//! secret on the first connection and `reconnect_secret(n)` on attempt `n`. The readers and the send order are the
//! `calls` area of `holm-social`; this module joins them to the connection, as `holm` hands functions to both sides
//! (`crates.md` E1 rule 5).
// shortcut: the app has no calls worker yet (findings-pkg-2-6.md); until it does, only the tests use this module.
#![cfg_attr(not(test), allow(dead_code))]

use holm_crypto::{
    Channel, ChannelKeys, CryptoError, ReconnectKind, Role, ShareSecret, channel_keys,
    reconnect_secret,
};
use holm_net::beam::{NotMet, ReadTimeout, meet_within};
use holm_social::calls::msg;
use std::io::{self, Read, Write};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

/// Which link, for the reconnect label of `formats-streams.md` 5.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Stream,
    Call,
}

/// The channel keys of attempt `n` (0: the note's secret, the first connection).
pub fn link_keys(secret: &ShareSecret, kind: Kind, n: u32) -> Result<ChannelKeys, CryptoError> {
    if n == 0 {
        return channel_keys(secret.channel());
    }
    let k = match kind {
        Kind::Stream => ReconnectKind::Stream,
        Kind::Call => ReconnectKind::Call,
    };
    channel_keys(reconnect_secret(secret, k, n)?)
}

/// Streams 1: streamer and caller initiate; viewer and callee do not.
pub fn role(initiates: bool) -> Role {
    if initiates {
        Role::Initiator
    } else {
        Role::Responder
    }
}

/// M.1 to M.4 for one attempt: meets within `wait` and opens the channel. `split` gives a reader and a writer of
/// one connection. M.7 (10 s for a first message) does not apply to these links (M.4).
#[allow(clippy::too_many_arguments)]
pub fn meet_link<S: Read + Write + ReadTimeout, R: Read, W: Write>(
    connect: &mut dyn FnMut(std::time::Instant) -> io::Result<S>,
    secret: &ShareSecret,
    kind: Kind,
    attempt: u32,
    initiates: bool,
    side: &[u8; 8],
    wait: Duration,
    cancel: &AtomicBool,
    split: impl FnOnce(S) -> io::Result<(R, W)>,
) -> Result<Channel<R, W>, NotMet> {
    let keys = link_keys(secret, kind, attempt).map_err(|_| NotMet::Cancelled)?;
    let token = *keys.meeting_token().ok_or(NotMet::Cancelled)?;
    let nudge = AtomicBool::new(false);
    let s = meet_within(connect, &token, side, wait, false, &nudge, cancel)?;
    // After meeting no read may time out by itself: only the silence limits of 3.4 and 4.6 end a link.
    let _ = s.read_timeout(None);
    let (r, w) = split(s).map_err(|_| NotMet::NobodyCame {
        reached_relay: true,
    })?;
    Ok(Channel::new(keys, role(initiates), r, w))
}

/// How a link's End went (H.11, C.10): the goodbye cap is the closing time of *The parts* (2 s; the viewer's 350 ms).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Goodbye {
    Sent,
    /// The cap passed while a message was still being written; the link is dropped without it.
    TooLate,
    Failed,
}

/// Sends End behind whatever is being written (the channel never interleaves two sends) and waits at most `cap`.
pub fn send_end<R: Read + Send + 'static, W: Write + Send + 'static>(
    link: &Arc<Channel<R, W>>,
    cap: Duration,
) -> Goodbye {
    let (tx, rx) = std::sync::mpsc::channel();
    let l = Arc::clone(link);
    std::thread::spawn(move || {
        let _ = tx.send(l.send(msg::END).is_ok());
    });
    match rx.recv_timeout(cap) {
        Ok(true) => Goodbye::Sent,
        Ok(false) => Goodbye::Failed,
        Err(_) => Goodbye::TooLate,
    }
}

#[cfg(test)]
mod tests;

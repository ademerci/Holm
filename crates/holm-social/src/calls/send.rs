//! Writing side of a call (`formats-streams.md` 4.3 to 4.5) and the reconnect attempt numbers of section 5.

use std::collections::VecDeque;

use super::wire::msg;

/// The Sound queue of 4.4: at most 6 pieces; a 7th pushes out the oldest.
#[derive(Clone, Debug, Default)]
pub struct SoundQueue(VecDeque<Vec<u8>>);

impl SoundQueue {
    pub const MAX: usize = 6;

    pub fn push(&mut self, piece: Vec<u8>) {
        if self.0.len() == Self::MAX {
            self.0.pop_front();
        }
        self.0.push_back(piece);
    }

    pub fn pop(&mut self) -> Option<Vec<u8>> {
        self.0.pop_front()
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Muting throws the waiting pieces away (4.5).
    pub fn clear(&mut self) {
        self.0.clear();
    }
}

/// Playing a received piece (4.5).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Play {
    Drop,
    /// Play the piece; `silence_first` puts 60 ms of silence before it.
    Play {
        silence_first: bool,
    },
}

/// `waiting_ms`: all received sound not yet played, Holm's queues and the device buffer together.
pub fn playout(waiting_ms: u32, piece_ms: u32) -> Play {
    if waiting_ms + piece_ms > 240 {
        Play::Drop
    } else {
        Play::Play {
            silence_first: waiting_ms == 0,
        }
    }
}

/// The send side of one call connection (4.3, 4.4). It never writes End; End goes before everything (4.3 step 6).
#[derive(Clone, Debug, Default)]
pub struct CallSender {
    state: Option<Vec<u8>>,
    receipt: bool,
    pub sound: SoundQueue,
    video: Option<Vec<u8>>,
    on_way: Option<u64>,
    last_taken: Option<u64>,
    /// The devices have opened or failed: State and the Alive clock may start.
    devices_ready: bool,
    /// The first message of the running call was read on this connection (4.3 step 4).
    heard: bool,
    last_done: u64,
    /// When the send now being written began (4.4: over 8 s means the connection is lost).
    sending: Option<u64>,
}

impl CallSender {
    /// A new connection starts with nothing to send and nothing on its way (4.3 step 2). Keeps `devices_ready`.
    pub fn new_connection(&mut self, now: u64) {
        *self = CallSender {
            devices_ready: self.devices_ready,
            last_done: now,
            last_taken: self.last_taken,
            ..CallSender::default()
        };
    }

    pub fn devices_ready(&mut self, now: u64) {
        if !self.devices_ready {
            self.devices_ready = true;
            self.last_done = now;
        }
    }

    /// Any message read on this connection (4.3 step 4).
    pub fn heard(&mut self) {
        self.heard = true;
    }

    /// Only the newest waiting State is sent (4.3 step 3).
    pub fn set_state(&mut self, camera: bool, mic: bool) {
        self.state = Some(msg::state(camera, mic));
    }

    /// A Video was read: one Receipt is due; several join into one.
    pub fn receipt_due(&mut self) {
        self.receipt = true;
    }

    /// A Receipt was read: frees the Video on its way; gives the round trip (4.4).
    pub fn receipt_read(&mut self, now: u64) -> Option<f64> {
        self.on_way.take().map(|t| now.saturating_sub(t) as f64)
    }

    /// Whether a camera picture may be taken for sending (4.4).
    pub fn may_take_picture(&mut self, now: u64) -> bool {
        if self.on_way.is_some_and(|t| now.saturating_sub(t) >= 4000) {
            self.on_way = None;
        }
        self.video.is_none()
            && self.on_way.is_none()
            && self.last_taken.is_none_or(|t| now.saturating_sub(t) >= 66)
    }

    /// A picture was taken (encoded); a JPEG of 1 MiB or more is not sent.
    pub fn picture_taken(&mut self, jpeg: &[u8], now: u64) {
        self.last_taken = Some(now);
        if jpeg.len() < 1_048_576 {
            self.video = Some(msg::video(jpeg));
        }
    }

    /// The next message to write, in the order State, Receipt, Sound, Video, then Alive after 2 s of nothing.
    /// `now` is when the send begins; call `sent(now)` when it has finished.
    pub fn next(&mut self, now: u64) -> Option<Vec<u8>> {
        let m = self.pick(now);
        if m.is_some() {
            self.sending = Some(now);
        }
        m
    }

    /// A send that has taken more than 8 s by `now`: the connection is lost (4.4, X33).
    pub fn send_overdue(&self, now: u64) -> bool {
        self.sending.is_some_and(|t| now.saturating_sub(t) > 8000)
    }

    fn pick(&mut self, now: u64) -> Option<Vec<u8>> {
        if !self.devices_ready {
            return None;
        }
        if let Some(s) = self.state.take() {
            return Some(s);
        }
        if std::mem::take(&mut self.receipt) {
            return Some(msg::RECEIPT.to_vec());
        }
        if self.heard {
            if let Some(s) = self.sound.pop() {
                return Some(s);
            }
            if self.on_way.is_none()
                && let Some(v) = self.video.take()
            {
                self.on_way = Some(now);
                return Some(v);
            }
        }
        (now.saturating_sub(self.last_done) >= 2000).then(|| msg::ALIVE.to_vec())
    }

    /// A send finished at `now` (the 2 s Alive clock counts from here).
    pub fn sent(&mut self, now: u64) {
        self.last_done = now;
        self.sending = None;
    }
}

/// Stream reconnect numbers (section 5), the same on both sides: the next attempt follows the last one used, or
/// the one the viewer last joined on; 5 attempts in all per viewer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StreamReconnect {
    last: u32,
    left: u8,
}

impl Default for StreamReconnect {
    fn default() -> Self {
        StreamReconnect { last: 0, left: 5 }
    }
}

impl StreamReconnect {
    /// The connection was lost or an attempt failed: the number of the next attempt, or `None` when used up.
    pub fn next_attempt(&mut self) -> Option<u32> {
        if self.left == 0 {
            return None;
        }
        self.left -= 1;
        self.last += 1;
        Some(self.last)
    }
}

/// Call reconnect tries (section 5): 3 in a row, a paired one gives 3 new; the number keeps counting.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CallTries {
    last: u32,
    left: u8,
}

impl Default for CallTries {
    fn default() -> Self {
        CallTries { last: 0, left: 3 }
    }
}

impl CallTries {
    pub fn next_attempt(&mut self) -> Option<u32> {
        if self.left == 0 {
            return None;
        }
        self.left -= 1;
        self.last += 1;
        Some(self.last)
    }

    pub fn paired(&mut self) {
        self.left = 3;
    }

    pub fn left(&self) -> u8 {
        self.left
    }
}

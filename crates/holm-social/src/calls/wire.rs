//! Messages and readers of `formats-streams.md` 3 and 4. Every reader counts in one-second windows (7.1).

/// The messages the new Holm writes (3.1, 4.1; vectors 9.2).
pub mod msg {
    pub const WATCH: &[u8] = &[0x57, 0x52];
    pub const NOT_NOW: &[u8] = &[0x4E];
    pub const PACED: &[u8] = &[0x50];
    pub const ACK: &[u8] = &[0x41];
    pub const ALIVE: &[u8] = &[0x4B];
    pub const END: &[u8] = &[0x45];
    pub const RECEIPT: &[u8] = &[0x51];
    pub const ACCEPT: &[u8] = &[0x41, 0x01];
    pub const DECLINED: u8 = 0x00;
    pub const BUSY: u8 = 0x01;
    pub const NO_ANSWER: u8 = 0x02;

    pub fn decline(reason: u8) -> Vec<u8> {
        vec![0x4E, reason]
    }
    pub fn frame(jpeg: &[u8]) -> Vec<u8> {
        [&[0x46], jpeg].concat()
    }
    pub fn video(jpeg: &[u8]) -> Vec<u8> {
        [&[0x56], jpeg].concat()
    }
    pub fn state(camera: bool, mic: bool) -> Vec<u8> {
        vec![0x4D, u8::from(camera) | u8::from(mic) << 1]
    }
    pub fn sound(samples: &[i16]) -> Vec<u8> {
        let mut v = Vec::with_capacity(1 + samples.len() * 2);
        v.push(0x53);
        for s in samples {
            v.extend(s.to_le_bytes());
        }
        v
    }
}

const WINDOW_MS: u64 = 1000;

/// The streamer's reading of the viewer's first message (3.2 step 2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum First {
    Watching { receipts: bool },
    NotNow,
}

pub fn first_message(m: &[u8]) -> First {
    match m {
        [0x57, rest @ ..] => First::Watching {
            receipts: rest.first() == Some(&0x52),
        },
        _ => First::NotNow,
    }
}

/// What one message means to a stream viewer (3.4).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ViewerRead {
    /// Bytes 1.. go to the picture check; `ack` when Paced was received.
    Frame {
        ack: bool,
    },
    Paced,
    End,
    Ignore,
    /// Stop watching for good, say nothing, no reconnect.
    Refuse,
}

/// The stream viewer's reader (3.4). Its first window and silence start when Watch has been written.
#[derive(Clone, Debug)]
pub struct ViewerReader {
    window: u64,
    last: u64,
    bytes: u64,
    control: u32,
    frames: u32,
    paced: bool,
}

impl ViewerReader {
    pub fn new(watch_written: u64) -> Self {
        ViewerReader {
            window: watch_written,
            last: watch_written,
            bytes: 0,
            control: 0,
            frames: 0,
            paced: false,
        }
    }

    pub fn paced(&self) -> bool {
        self.paced
    }

    /// No message for 20 s: lost (3.4 step 5).
    pub fn silent(&self, now: u64) -> bool {
        now.saturating_sub(self.last) >= 20_000
    }

    pub fn read(&mut self, m: &[u8], now: u64) -> ViewerRead {
        self.last = now;
        if now.saturating_sub(self.window) >= WINDOW_MS {
            *self = ViewerReader {
                window: now,
                last: now,
                paced: self.paced,
                ..ViewerReader::new(now)
            };
        }
        self.bytes += m.len() as u64;
        if self.bytes > 25_165_824 {
            return ViewerRead::Refuse;
        }
        let control = |s: &mut Self| {
            s.control += 1;
            s.control > 20
        };
        match m {
            [] => {
                if control(self) {
                    return ViewerRead::Refuse;
                }
                ViewerRead::Ignore
            }
            [0x46, _, ..] => {
                self.frames += 1;
                if self.frames > 45 {
                    return ViewerRead::Refuse;
                }
                ViewerRead::Frame { ack: self.paced }
            }
            [0x50, ..] => {
                if m.len() > 16 || control(self) {
                    return ViewerRead::Refuse;
                }
                self.paced = true;
                ViewerRead::Paced
            }
            [0x45, ..] => {
                if m.len() > 16 {
                    return ViewerRead::Refuse;
                }
                ViewerRead::End
            }
            [0x4B, ..] => {
                if m.len() > 16 || control(self) {
                    return ViewerRead::Refuse;
                }
                ViewerRead::Ignore
            }
            _ => {
                if control(self) {
                    return ViewerRead::Refuse;
                }
                ViewerRead::Ignore
            }
        }
    }
}

/// What one message of a paced viewer means to the streamer (3.5).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum StreamerRead {
    Ignore,
    /// The awaited Ack: the viewer is free; the round trip in ms.
    Free {
        rtt_ms: f64,
    },
    /// End read: clean, no reconnect.
    CleanEnd,
    /// Over a limit: drop, then the reconnect of section 5.
    Drop,
}

/// The streamer's reader of one paced viewer (3.5). Its first window starts once Paced is sent.
#[derive(Clone, Debug)]
pub struct StreamerReader {
    window: u64,
    msgs: u32,
    unasked: u32,
    /// When the outstanding send (Paced or Frame) began.
    awaited: Option<u64>,
}

impl StreamerReader {
    /// Paced is being sent at `now`; it counts as outstanding like a Frame (step 8).
    pub fn new(paced_sent: u64) -> Self {
        StreamerReader {
            window: paced_sent,
            msgs: 0,
            unasked: 0,
            awaited: None,
        }
    }

    /// A Frame's send began at `now`; an Ack is awaited.
    pub fn frame_sent(&mut self, now: u64) {
        self.awaited = Some(now);
    }

    /// An Ack or send outstanding for more than 15 s (step 8).
    pub fn overdue(&self, now: u64) -> bool {
        self.awaited.is_some_and(|t| now.saturating_sub(t) > 15_000)
    }

    pub fn read(&mut self, m: &[u8], now: u64) -> StreamerRead {
        if now.saturating_sub(self.window) >= WINDOW_MS {
            self.window = now;
            self.msgs = 0;
            self.unasked = 0;
        }
        self.msgs += 1;
        if m.len() > 16 || self.msgs > 45 {
            return StreamerRead::Drop;
        }
        let unasked = |s: &mut Self| {
            s.unasked += 1;
            if s.unasked > 15 {
                StreamerRead::Drop
            } else {
                StreamerRead::Ignore
            }
        };
        match m.first() {
            None => unasked(self),
            Some(0x45) => StreamerRead::CleanEnd,
            Some(0x41) => match self.awaited.take() {
                Some(t) => StreamerRead::Free {
                    rtt_ms: now.saturating_sub(t) as f64,
                },
                None => unasked(self),
            },
            Some(_) => unasked(self),
        }
    }
}

/// The answer the caller reads (4.2 step 4; vectors 9.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    Pending,
    Accepted,
    Busy,
    NoAnswer,
    Declined,
    HungUp,
    /// HM-P01.
    Refused,
}

impl Answer {
    /// Reads one message before the answer; `ignored` counts empty and Alive messages.
    pub fn read(m: &[u8], ignored: &mut u32) -> Answer {
        if m.is_empty() || (m[0] == 0x4B && m.len() <= 8) {
            *ignored += 1;
            return if *ignored > 60 {
                Answer::Refused
            } else {
                Answer::Pending
            };
        }
        if m.len() > 16 {
            return Answer::Refused;
        }
        match m {
            [0x41, ..] => Answer::Accepted,
            [0x45, ..] => Answer::HungUp,
            [0x4E, 0x01, ..] => Answer::Busy,
            [0x4E, 0x02, ..] => Answer::NoAnswer,
            _ => Answer::Declined,
        }
    }
}

/// Valid Sound on reading (4.5): length 3 or more, odd length, at most 8 000 samples.
pub fn sound_valid(m: &[u8]) -> bool {
    m.len() >= 3 && (m.len() - 1).is_multiple_of(2) && (m.len() - 1) / 2 <= 8000
}

/// What one message during a call means (4.6).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CallRead {
    Ignore,
    /// A Receipt is due; bytes 1.. go to the picture check.
    Video,
    /// `valid` by 4.5; an invalid one is ignored but counted.
    Sound {
        valid: bool,
    },
    State {
        camera: bool,
        mic: bool,
    },
    Receipt,
    HungUp,
    Lost,
}

#[derive(Clone, Debug, Default)]
struct CallCount {
    total: u32,
    bytes: u64,
    other: u32,
    video: u32,
    sound: u32,
    state: u32,
    receipt: u32,
    alive: u32,
}

/// One call side's reader (4.6). Starts when this side starts to read the connection.
#[derive(Clone, Debug)]
pub struct CallReader {
    window: u64,
    last: u64,
    c: CallCount,
}

impl CallReader {
    pub fn new(start: u64) -> Self {
        CallReader {
            window: start,
            last: start,
            c: CallCount::default(),
        }
    }

    /// No message for 12 s: lost.
    pub fn silent(&self, now: u64) -> bool {
        now.saturating_sub(self.last) >= 12_000
    }

    pub fn read(&mut self, m: &[u8], now: u64) -> CallRead {
        self.last = now;
        if now.saturating_sub(self.window) >= WINDOW_MS {
            self.window = now;
            self.c = CallCount::default();
        }
        let c = &mut self.c;
        c.total += 1;
        c.bytes += m.len() as u64;
        if c.total > 120 || c.bytes > 8_388_608 {
            return CallRead::Lost;
        }
        fn over(n: &mut u32, max: u32) -> bool {
            *n += 1;
            *n > max
        }
        let long = m.len() > 8;
        match m {
            [] => {
                if over(&mut c.other, 15) {
                    CallRead::Lost
                } else {
                    CallRead::Ignore
                }
            }
            [0x56, _, ..] => {
                if over(&mut c.video, 30) {
                    CallRead::Lost
                } else {
                    CallRead::Video
                }
            }
            [0x53, ..] => {
                if over(&mut c.sound, 60) {
                    CallRead::Lost
                } else {
                    CallRead::Sound {
                        valid: sound_valid(m),
                    }
                }
            }
            [0x4D, rest @ ..] => {
                if long || over(&mut c.state, 15) {
                    CallRead::Lost
                } else if let Some(f) = rest.first() {
                    CallRead::State {
                        camera: f & 1 != 0,
                        mic: f & 2 != 0,
                    }
                } else {
                    CallRead::Ignore
                }
            }
            [0x51, ..] => {
                if long || over(&mut c.receipt, 40) {
                    CallRead::Lost
                } else {
                    CallRead::Receipt
                }
            }
            [0x45, ..] => {
                if long {
                    CallRead::Lost
                } else {
                    CallRead::HungUp
                }
            }
            [0x4B, ..] => {
                if long || over(&mut c.alive, 15) {
                    CallRead::Lost
                } else {
                    CallRead::Ignore
                }
            }
            _ => {
                if over(&mut c.other, 15) {
                    CallRead::Lost
                } else {
                    CallRead::Ignore
                }
            }
        }
    }
}

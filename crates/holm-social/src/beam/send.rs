//! The sender's side of the Desk: S.1 to S.9 and C.1 as the state table *Outgoing transfer* of `transfer.md` says.
//! One `Outgoing` per send; the Desk feeds it the Session's phases, the pacer's and the relay's answers and its own
//! timers, and carries out the `Out`s. Times are the core's monotonic milliseconds.

const SEC: u64 = 1000;
/// S.3: friend and own computer wait 40 s for the partner, a code 15 minutes (M.4).
pub const WAIT_FRIEND: u64 = 40 * SEC;
pub const WAIT_CODE: u64 = 15 * 60 * SEC;
/// S.3: the own computer's second note.
pub const OWN_REPEAT: u64 = 10 * SEC;
/// S.6 (proposal of BEA-004): no Answer this long after `Met`.
pub const NO_ANSWER: u64 = 90 * SEC;
/// S.6: a relay path closed this soon after `ok` counts as nobody came.
const EARLY_CLOSE: u64 = 10 * SEC;
/// S.6 and S.8: how long the "declined" and "sent" cards stay.
const SHORT: u64 = 5 * SEC;
/// S.9: the queued card.
const QUEUED: u64 = 8 * SEC;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    Friend {
        key: String,
        name: String,
        send_later: bool,
        queued: bool,
    },
    Own {
        device: String,
        name: String,
    },
    Code,
    /// `friends`: (key, name) of every friend, for the fallback of S.4.
    Nearby {
        name: String,
        friends: Vec<(String, String)>,
        send_later: bool,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Spacing,
    Asking,
    Checking,
    CodeShown,
    Connecting,
    WaitAnswer,
    Sending,
    WaitReceived,
    Ended,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// `Relay::Ask` answered `Go` (or no asking is needed).
    Go,
    /// `Relay::Ask` answered `Wait(at)`, or `Relay::Post` answered `Later` without a status.
    Wait {
        at: u64,
    },
    /// `Timer(Pace(op))`.
    Pace,
    Posted,
    /// `PostFailed`, or `Later` with a status; `number`: the inbox's number where there is one.
    PostFailed {
        number: Option<String>,
    },
    /// The Beam code was made; `copied`: `WriteClipboard` worked.
    Code {
        code: String,
        copied: bool,
    },
    Met,
    /// The Session's meeting ended without `ok` (M.6).
    NobodyCame {
        reached_relay: bool,
    },
    /// The LAN dial failed, took 8 s or the peer hung up before the key (S.4); `wrong_key`: `HM-P01`;
    /// `after_key`: the peer hung up after the key was agreed.
    LanFailed {
        wrong_key: bool,
        after_key: bool,
    },
    /// LAN: the key was agreed; the check code for the card.
    LanKey {
        check_code: String,
    },
    Answer {
        yes: bool,
    },
    Progress {
        sent: u64,
        total: u64,
    },
    /// `04` written.
    AllWritten,
    /// `05` read.
    Received,
    /// The connection closed or failed; `line`: the S10 line, `shrunk`: the file that ended early (S.7).
    Closed {
        line: String,
        shrunk: Option<String>,
    },
    Cancel,
    BeamOff,
    Ending,
    OwnRepeat,
    NoAnswer,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Out {
    /// `Relay::Ask` with class `offer`.
    Ask,
    /// Build and seal a new `files` note and post it; `again`: the own computer's second note.
    Post {
        again: bool,
    },
    /// Start the Session's meeting: `Transit { wait }` or `LanDial`.
    Start {
        wait: Option<u64>,
    },
    /// A new Beam code; the Desk writes `Holm Beam code: <code>` to the clipboard and answers `Code`.
    MakeCode,
    /// `Stop(op)`; `cancel`: send `06` first.
    Stop {
        cancel: bool,
    },
    Card {
        title: String,
        line: String,
        percent: Option<u8>,
        cancel: bool,
        dont_send: bool,
        ms: Option<u64>,
    },
    ArmPace(u64),
    ArmOwnRepeat,
    ArmNoAnswer,
    /// S.4: start again as a friend send to this friend.
    Fallback {
        key: String,
        name: String,
    },
    /// L.2: into the waiting list.
    Queue,
    /// A queued try ended with a no: its row is Declined.
    QueueDeclined,
    /// `no(friend, now)` of `friends.md`.
    FriendNo(String),
    SentForAchievements {
        items: u32,
        mib: u64,
    },
    SendFailed(String),
    DeviceSendFailed(String),
    DevicesWanted,
}

#[derive(Debug)]
pub struct Outgoing {
    pub kind: Kind,
    pub phase: Phase,
    items: u32,
    bytes: u64,
    met_at: Option<u64>,
    /// `Progress` total of 0 shows 100 % (S.7).
    percent: u8,
    code: Option<String>,
    check_code: Option<String>,
}

fn card(title: impl Into<String>, line: impl Into<String>) -> Out {
    Out::Card {
        title: title.into(),
        line: line.into(),
        percent: None,
        cancel: true,
        dont_send: false,
        ms: None,
    }
}

fn end_card(title: impl Into<String>, line: impl Into<String>, ms: Option<u64>) -> Out {
    Out::Card {
        title: title.into(),
        line: line.into(),
        percent: None,
        cancel: false,
        dont_send: false,
        ms,
    }
}

impl Outgoing {
    /// S.1: the slot is claimed and the batch is ready; `items` counts a ZIP as one.
    pub fn start(kind: Kind, items: u32, bytes: u64) -> (Self, Vec<Out>) {
        let mut o = Outgoing {
            kind,
            phase: Phase::Asking,
            items,
            bytes,
            met_at: None,
            percent: 0,
            code: None,
            check_code: None,
        };
        let out = o.begin();
        (o, out)
    }

    fn name(&self) -> &str {
        match &self.kind {
            Kind::Friend { name, .. } | Kind::Own { name, .. } | Kind::Nearby { name, .. } => name,
            Kind::Code => "",
        }
    }

    fn begin(&mut self) -> Vec<Out> {
        let n = self.name().to_string();
        match &self.kind {
            Kind::Friend { .. } => {
                self.phase = Phase::Asking;
                vec![card(format!("Asking {n}…"), ""), Out::Ask]
            }
            Kind::Own { .. } => {
                self.phase = Phase::Asking;
                vec![card(format!("Asking {n}…"), ""), Out::Post { again: false }]
            }
            Kind::Code => {
                self.phase = Phase::CodeShown;
                vec![Out::MakeCode]
            }
            Kind::Nearby { .. } => {
                self.phase = Phase::Connecting;
                vec![
                    card(
                        format!("Checking if {n} is available…"),
                        "Waiting for their notch to answer",
                    ),
                    Out::Start { wait: None },
                ]
            }
        }
    }

    fn end(&mut self, out: Vec<Out>) -> Vec<Out> {
        self.phase = Phase::Ended;
        out
    }

    fn queued(&self) -> bool {
        matches!(self.kind, Kind::Friend { queued: true, .. })
    }

    fn cancelled(&mut self, offer_out: bool) -> Vec<Out> {
        self.end(vec![
            Out::Stop { cancel: offer_out },
            end_card("Cancelled", "", None),
        ])
    }

    /// S.9 (and M.6 for `reached_relay: false`).
    fn nobody(&mut self, reached_relay: bool) -> Vec<Out> {
        let n = self.name().to_string();
        let blocked = "This network blocks the connection that transfers need; try another network, or send to someone nearby (HM-R01)";
        let mut out = vec![Out::Stop { cancel: false }];
        match self.kind.clone() {
            Kind::Friend {
                key, send_later, ..
            } => {
                out.push(Out::SendFailed(key));
                if send_later || !reached_relay {
                    let line = if reached_relay {
                        "It goes once you're both online"
                    } else {
                        blocked
                    };
                    if send_later && !self.queued() {
                        out.push(Out::Queue);
                    }
                    out.push(Out::Card {
                        title: format!("Couldn't reach {n} right now"),
                        line: line.into(),
                        percent: None,
                        cancel: false,
                        dont_send: send_later,
                        ms: Some(QUEUED),
                    });
                } else {
                    out.push(end_card(
                        format!("{n} isn't available"),
                        "They're offline or Holm is closed",
                        None,
                    ));
                }
            }
            Kind::Own { device, .. } => {
                out.push(Out::DeviceSendFailed(device));
                out.push(Out::DevicesWanted);
                let line = if reached_relay {
                    "Holm isn't open there right now (HM-R02)"
                } else {
                    blocked
                };
                out.push(end_card(format!("{n} isn't available"), line, None));
            }
            Kind::Code => {
                let line = if reached_relay {
                    "No one used it within 15 minutes"
                } else {
                    blocked
                };
                out.push(end_card("The code expired", line, None));
            }
            Kind::Nearby { .. } => out.push(end_card("Couldn't send", "Error HM-R03", None)),
        }
        self.end(out)
    }

    /// Code and LAN end a nobody-came as `HM-R03` (S.6).
    fn gone(&mut self, now: u64, relay_close: bool) -> Vec<Out> {
        match self.kind {
            Kind::Friend { .. } | Kind::Own { .. }
                if relay_close || now >= self.met_at.unwrap_or(0) + NO_ANSWER =>
            {
                self.nobody(true)
            }
            _ => self.end(vec![
                Out::Stop { cancel: false },
                end_card("Couldn't send", "Error HM-R03", None),
            ]),
        }
    }

    fn fallback(&mut self, wrong_key: bool, after_key: bool) -> Vec<Out> {
        let Kind::Nearby {
            name,
            friends,
            send_later,
        } = self.kind.clone()
        else {
            return vec![];
        };
        if wrong_key {
            return self.end(vec![
                Out::Stop { cancel: false },
                end_card("Couldn't send", "Error HM-P01", None),
            ]);
        }
        if after_key {
            return self.end(vec![
                Out::Stop { cancel: false },
                end_card("Couldn't send", "Error HM-R03", None),
            ]);
        }
        let want = name.trim().to_lowercase();
        let mut hits = friends
            .iter()
            .filter(|(_, f)| !want.is_empty() && f.trim().to_lowercase() == want);
        match (hits.next(), hits.next()) {
            (Some((key, fname)), None) => {
                let (key, fname) = (key.clone(), fname.clone());
                self.kind = Kind::Friend {
                    key: key.clone(),
                    name: fname.clone(),
                    send_later,
                    queued: false,
                };
                let mut out = vec![
                    Out::Stop { cancel: false },
                    Out::Fallback { key, name: fname },
                ];
                out.extend(self.begin());
                out
            }
            _ => self.end(vec![
                Out::Stop { cancel: false },
                end_card(
                    format!("{name} isn't available"),
                    "Offline, Holm closed, or the offer didn't reach them (HM-R02)",
                    None,
                ),
            ]),
        }
    }

    fn wait_answer_card(&self) -> Out {
        let n = self.name();
        match (&self.kind, &self.check_code) {
            (Kind::Code, _) => card("Your friend is connected", "Waiting for them to accept…"),
            (Kind::Nearby { .. }, Some(c)) => card(
                format!("{n}'s notch is open"),
                format!("Check code {c} · waiting for them to accept…"),
            ),
            _ => card(
                format!("{n}'s notch is open"),
                "Waiting for them to accept…",
            ),
        }
    }

    fn sending_card(&self) -> Out {
        let title = match self.kind {
            Kind::Code => format!("Sending · {}%", self.percent),
            _ => format!("Sending to {} · {}%", self.name(), self.percent),
        };
        Out::Card {
            title,
            line: String::new(),
            percent: Some(self.percent),
            cancel: true,
            dont_send: false,
            ms: None,
        }
    }

    pub fn on(&mut self, now: u64, ev: Event) -> Vec<Out> {
        use Phase as P;
        let n = self.name().to_string();
        match (self.phase, ev) {
            (P::Ended, _) => vec![],
            // Cancel, Beam off and Ending: C.1 and the last three columns.
            (P::Spacing | P::Asking, Event::Cancel | Event::BeamOff | Event::Ending) => {
                self.cancelled(false)
            }
            (
                P::Checking | P::CodeShown | P::Connecting,
                Event::Cancel | Event::BeamOff | Event::Ending,
            ) => self.cancelled(false),
            (
                P::WaitAnswer | P::Sending | P::WaitReceived,
                Event::Cancel | Event::BeamOff | Event::Ending,
            ) => self.cancelled(true),
            // S.2 spacing.
            (P::Asking | P::Spacing, Event::Wait { at }) => {
                self.phase = P::Spacing;
                vec![
                    card(
                        format!("Waiting to send to {n}"),
                        "Holm sends it in a moment",
                    ),
                    Out::ArmPace(at),
                ]
            }
            (P::Spacing, Event::Pace) => match self.kind {
                Kind::Friend { .. } => {
                    self.phase = P::Asking;
                    vec![Out::Ask]
                }
                _ => {
                    self.phase = P::Asking;
                    vec![Out::Post { again: false }]
                }
            },
            (P::Asking, Event::Go) => vec![Out::Post { again: false }],
            (P::Asking, Event::PostFailed { number }) => {
                let line = match number {
                    Some(x) => format!("Error HM-I01 · {x}"),
                    None => "Error HM-I01".into(),
                };
                self.end(vec![end_card("Couldn't send", line, None)])
            }
            (P::Asking, Event::Posted) => {
                self.phase = P::Checking;
                let mut out = vec![
                    card(format!("Checking if {n} is available…"), ""),
                    Out::Start {
                        wait: Some(WAIT_FRIEND),
                    },
                ];
                if matches!(self.kind, Kind::Own { .. }) {
                    out.push(Out::ArmOwnRepeat);
                }
                out
            }
            (P::Checking, Event::OwnRepeat) => vec![Out::Post { again: true }],
            // The second post of an own computer: its answers are dropped (S.2, S.3).
            (
                P::Checking | P::WaitAnswer | P::Sending | P::WaitReceived,
                Event::Posted | Event::PostFailed { .. } | Event::Wait { .. },
            ) => vec![],
            (P::CodeShown, Event::Code { code, copied }) => {
                let title = if copied {
                    "Code copied – paste it to your friend"
                } else {
                    "Send this code to your friend"
                };
                let out = vec![
                    card(title, code.clone()),
                    Out::Start {
                        wait: Some(WAIT_CODE),
                    },
                ];
                self.code = Some(code);
                out
            }
            (P::Connecting, Event::LanKey { check_code }) => {
                self.check_code = Some(check_code);
                vec![]
            }
            (
                P::Connecting,
                Event::LanFailed {
                    wrong_key,
                    after_key,
                },
            ) => self.fallback(wrong_key, after_key),
            (P::Checking | P::CodeShown | P::Connecting, Event::Met) => {
                self.phase = P::WaitAnswer;
                self.met_at = Some(now);
                vec![self.wait_answer_card(), Out::ArmNoAnswer]
            }
            (P::Checking | P::CodeShown, Event::NobodyCame { reached_relay }) => {
                self.nobody(reached_relay)
            }
            (P::WaitAnswer, Event::NoAnswer) if now >= self.met_at.unwrap_or(0) + NO_ANSWER => {
                self.gone(now, false)
            }
            (P::WaitAnswer, Event::Answer { yes: true }) => {
                self.phase = P::Sending;
                vec![self.sending_card()]
            }
            (P::WaitAnswer, Event::Answer { yes: false }) => {
                let title = if self.kind == Kind::Code {
                    "Your friend declined".into()
                } else {
                    format!("{n} declined")
                };
                let mut out = vec![end_card(title, "", Some(SHORT))];
                if let Kind::Friend { key, queued, .. } = &self.kind {
                    out.push(Out::FriendNo(key.clone()));
                    if *queued {
                        out.push(Out::QueueDeclined);
                    }
                }
                self.end(out)
            }
            (P::WaitAnswer, Event::Closed { line, .. }) => {
                let relay = !matches!(self.kind, Kind::Nearby { .. });
                if relay && now < self.met_at.unwrap_or(0) + EARLY_CLOSE {
                    self.gone(now, true)
                } else {
                    self.end(vec![
                        Out::Stop { cancel: false },
                        end_card("Couldn't send", line, None),
                    ])
                }
            }
            (P::Sending, Event::Progress { sent, total }) => {
                let p = (sent.min(total) * 100).checked_div(total).unwrap_or(100) as u8;
                if p == self.percent {
                    return vec![];
                }
                self.percent = p;
                vec![self.sending_card()]
            }
            (P::Sending, Event::AllWritten) => {
                self.phase = P::WaitReceived;
                self.percent = 100;
                vec![self.sending_card()]
            }
            (P::Sending | P::WaitReceived, Event::Closed { line, shrunk }) => {
                let line = match shrunk {
                    Some(f) => format!("{f} changed while it was sent"),
                    None => line,
                };
                self.end(vec![
                    Out::Stop { cancel: false },
                    end_card("Couldn't send", line, None),
                ])
            }
            (P::WaitReceived, Event::Received) => {
                let title = if self.kind == Kind::Code {
                    "Sent".into()
                } else {
                    format!("Sent to {n}")
                };
                let out = vec![
                    end_card(title, "", Some(SHORT)),
                    Out::SentForAchievements {
                        items: self.items,
                        mib: self.bytes / 1_048_576,
                    },
                ];
                self.end(out)
            }
            // Anything the table marks n/a: a broken partner (`HM-P01`) once the channel is up, else dropped.
            (
                P::WaitAnswer | P::Sending | P::WaitReceived,
                Event::Answer { .. } | Event::Received,
            ) => self.end(vec![
                Out::Stop { cancel: false },
                end_card("Couldn't send", "Error HM-P01", None),
            ]),
            _ => vec![],
        }
    }
}

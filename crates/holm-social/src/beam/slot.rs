//! State table *Slot* of `transfer.md`: the one transfer of the whole app (BEA-013). The Desk decides; `SlotOut`
//! names what it asks of the Session, the Packer and the notch. "n/a" and "late" cells drop the event and count it
//! in `late` (`events-and-effects.md` A.1).

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Free,
    Preparing,
    Spacing,
    Meeting,
    Deciding,
    Moving,
    Completing,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Sender,
    Receiver,
}

/// The columns of the table.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    SendIntent,
    /// `ok`: R.2 lets it ask (else an automatic no). `lan`: a LAN connection.
    IncomingOffer {
        ok: bool,
        lan: bool,
    },
    /// Job answer. `Checked` is the receiver's R.8 check; `Refused` a Packer refusal with its message.
    JobOk {
        phone: bool,
        spacing: bool,
    },
    JobRefused(String),
    Checked,
    /// `Met` (sender) or the Offer read (receiver); `auto_accept`: own computer accepts without asking.
    Met {
        auto_accept: bool,
    },
    AnswerYes,
    /// Answer no, or the 60 s question ran out.
    AnswerNo,
    Progress(u8),
    EndedOk,
    /// `cancelled`: the receiver got `06`.
    EndedFailed {
        cancelled: bool,
    },
    UserCancel,
    /// `Pace` due (Spacing), `NobodyCame` (Meeting), the sender's 90 s (Deciding).
    WaitOver,
    BeamOff,
    Ending,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SlotOut {
    Prepare,
    Refused,
    AutoNo,
    /// A LAN connection is closed without an answer (A.1, or the slot is a LAN receive).
    CloseLan,
    Receive,
    CancelJob,
    /// Delete the prepared ZIP or items (not when queued).
    DeleteItems,
    OpenPhoneLink,
    /// `Pace` requested: wait for the pacer.
    Pace,
    /// Start (or post again and start) the Session's meeting.
    Meet,
    SendOffer,
    ShowQuestion,
    /// R.5: the receiver accepts and starts writing.
    Accept,
    SendNo,
    /// `06`.
    SendCancel,
    /// C.1 / C.2.
    Cancel,
    Stop,
    DeleteHelpers,
    DeleteBatch,
    /// R.8 check of a received batch.
    Check,
    /// S.4 fallback, S.9 or M.6 texts: handed to the error mapping.
    Failed,
    /// S.6: the sender's 90 s without an Answer.
    NoAnswer,
    NobodyCame,
    Card(u8),
    SavedCard,
    Say(String),
    Exit,
}

#[derive(Clone, Debug)]
pub struct Slot {
    pub state: State,
    pub role: Role,
    /// The slot is a LAN receive.
    pub lan: bool,
    /// A queued send (Later): its items stay on cancel.
    pub queued: bool,
    /// Who is on the other side, for "X declined".
    pub peer: String,
    /// Dropped late or impossible events.
    pub late: u32,
    exit_after: bool,
}

impl Default for Slot {
    fn default() -> Self {
        Slot {
            state: State::Free,
            role: Role::Sender,
            lan: false,
            queued: false,
            peer: String::new(),
            late: 0,
            exit_after: false,
        }
    }
}

impl Slot {
    pub fn is_free(&self) -> bool {
        self.state == State::Free
    }

    fn free(&mut self) {
        let late = self.late;
        *self = Slot {
            late,
            ..Slot::default()
        };
    }

    fn drop_late(&mut self) -> Vec<SlotOut> {
        self.late += 1;
        vec![]
    }

    /// One event; returns what the Desk asks for.
    pub fn on(&mut self, ev: Event) -> Vec<SlotOut> {
        use Event as E;
        use SlotOut as O;
        use State as S;
        let sender = self.role == Role::Sender;
        // Columns that are alike in every busy row.
        if self.state != S::Free {
            match &ev {
                E::SendIntent => return vec![O::Refused],
                E::IncomingOffer { lan, .. } => {
                    return if *lan && self.state == S::Meeting && self.lan && !sender {
                        vec![O::CloseLan]
                    } else {
                        vec![O::AutoNo]
                    };
                }
                _ => {}
            }
        }
        match (self.state, ev) {
            (S::Free, E::SendIntent) => {
                self.state = S::Preparing;
                self.role = Role::Sender;
                vec![O::Prepare]
            }
            (S::Free, E::IncomingOffer { ok, lan }) => {
                if ok {
                    self.state = S::Meeting;
                    self.role = Role::Receiver;
                    self.lan = lan;
                    vec![O::Receive]
                } else if lan {
                    vec![O::CloseLan]
                } else {
                    vec![O::AutoNo]
                }
            }
            (S::Free, E::UserCancel | E::WaitOver | E::BeamOff) => vec![],
            (S::Free, E::Ending) => vec![O::Exit],
            (S::Free, _) => self.drop_late(),

            (S::Preparing, E::JobOk { phone, spacing }) => {
                if phone {
                    self.free();
                    vec![O::OpenPhoneLink]
                } else if spacing {
                    self.state = S::Spacing;
                    vec![O::Pace]
                } else {
                    self.state = S::Meeting;
                    vec![O::Meet]
                }
            }
            (S::Preparing, E::JobRefused(m)) => {
                self.free();
                vec![O::Say(m)]
            }
            (S::Preparing, E::Progress(p)) => vec![O::Card(p)],
            (S::Preparing, E::EndedFailed { .. }) => {
                self.free();
                vec![O::Failed]
            }
            (S::Preparing, E::UserCancel) => {
                self.free();
                vec![O::CancelJob, O::DeleteItems]
            }
            (S::Preparing, E::BeamOff | E::Ending) => {
                self.free();
                vec![O::CancelJob]
            }
            (S::Preparing, _) => self.drop_late(),

            (S::Spacing, E::UserCancel) => {
                let q = self.queued;
                self.free();
                if q { vec![] } else { vec![O::DeleteItems] }
            }
            (S::Spacing, E::WaitOver) => {
                self.state = S::Meeting;
                vec![O::Meet]
            }
            (S::Spacing, E::BeamOff | E::Ending) => {
                self.free();
                vec![]
            }
            (S::Spacing, _) => self.drop_late(),

            (S::Meeting, E::Met { auto_accept }) => {
                if sender {
                    self.state = S::Deciding;
                    vec![O::SendOffer]
                } else if auto_accept {
                    self.state = S::Moving;
                    vec![O::Accept]
                } else {
                    self.state = S::Deciding;
                    vec![O::ShowQuestion]
                }
            }
            (S::Meeting, E::EndedFailed { .. }) => {
                self.free();
                vec![O::Failed]
            }
            (S::Meeting, E::UserCancel) => {
                self.free();
                vec![O::Stop, O::Say("Cancelled".into())]
            }
            (S::Meeting, E::WaitOver) => {
                self.free();
                vec![O::NobodyCame]
            }
            (S::Meeting, E::BeamOff) => {
                self.free();
                vec![O::Stop]
            }
            (S::Meeting | S::Deciding | S::Moving, E::Ending) => {
                let st = self.state;
                self.free();
                if st == S::Moving {
                    vec![O::Stop, O::DeleteHelpers]
                } else {
                    vec![O::Stop]
                }
            }
            (S::Meeting, _) => self.drop_late(),

            (S::Deciding, E::AnswerYes) => {
                self.state = S::Moving;
                if sender { vec![] } else { vec![O::Accept] }
            }
            (S::Deciding, E::AnswerNo) => {
                let p = self.peer.clone();
                self.free();
                if sender {
                    vec![O::Say(format!("{p} declined"))]
                } else {
                    vec![O::SendNo]
                }
            }
            (S::Deciding, E::EndedFailed { cancelled }) => {
                self.free();
                if !sender && cancelled {
                    vec![O::Say("Sender cancelled".into())]
                } else {
                    vec![O::Failed]
                }
            }
            (S::Deciding, E::UserCancel) => {
                self.free();
                if sender {
                    vec![O::SendCancel]
                } else {
                    vec![O::SendNo]
                }
            }
            (S::Deciding, E::WaitOver) if sender => vec![O::NoAnswer],
            (S::Deciding | S::Moving, E::BeamOff) => {
                self.free();
                vec![O::Stop]
            }
            (S::Deciding, _) => self.drop_late(),

            (S::Moving, E::Progress(p)) => vec![O::Card(p)],
            (S::Moving, E::EndedOk) => {
                if sender {
                    self.free();
                    vec![O::Say("Sent".into())]
                } else {
                    self.state = S::Completing;
                    vec![]
                }
            }
            (S::Moving, E::EndedFailed { .. }) => {
                self.free();
                vec![O::Failed, O::DeleteHelpers]
            }
            (S::Moving, E::UserCancel) => {
                self.free();
                vec![O::Cancel]
            }
            (S::Moving, _) => self.drop_late(),

            (S::Completing, E::Checked) => {
                let exit = self.exit_after;
                self.free();
                if exit {
                    vec![O::SavedCard, O::Exit]
                } else {
                    vec![O::SavedCard]
                }
            }
            (S::Completing, E::EndedOk) => vec![O::Check],
            (S::Completing, E::EndedFailed { .. }) => {
                self.free();
                vec![
                    O::DeleteBatch,
                    O::Say("Couldn't save the files (HM-F01)".into()),
                ]
            }
            (S::Completing, E::UserCancel) => vec![],
            // Finishes the renames; `Checked` frees the slot.
            (S::Completing, E::BeamOff) => vec![],
            (S::Completing, E::Ending) => {
                self.exit_after = true;
                vec![]
            }
            (S::Completing, _) => self.drop_late(),
        }
    }
}

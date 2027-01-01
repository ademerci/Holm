//! `transfer.md` *Tests*: "Slot table: every cell as an event list" (BEA-013 "one at a time").

use holm_social::beam::slot::{Event as E, Role, Slot, SlotOut as O, State as S};

/// Reaches a state by the events of the protocol.
fn at(state: S, role: Role) -> Slot {
    let mut s = Slot::default();
    let sender = role == Role::Sender;
    let path: Vec<E> = match (state, sender) {
        (S::Free, _) => vec![],
        (S::Preparing, _) => vec![E::SendIntent],
        (S::Spacing, _) => vec![
            E::SendIntent,
            E::JobOk {
                phone: false,
                spacing: true,
            },
        ],
        (S::Meeting, true) => vec![
            E::SendIntent,
            E::JobOk {
                phone: false,
                spacing: false,
            },
        ],
        (S::Meeting, false) => vec![E::IncomingOffer {
            ok: true,
            lan: false,
        }],
        (S::Deciding, true) => vec![
            E::SendIntent,
            E::JobOk {
                phone: false,
                spacing: false,
            },
            E::Met { auto_accept: false },
        ],
        (S::Deciding, false) => vec![
            E::IncomingOffer {
                ok: true,
                lan: false,
            },
            E::Met { auto_accept: false },
        ],
        (S::Moving, true) => vec![
            E::SendIntent,
            E::JobOk {
                phone: false,
                spacing: false,
            },
            E::Met { auto_accept: false },
            E::AnswerYes,
        ],
        (S::Moving, false) => vec![
            E::IncomingOffer {
                ok: true,
                lan: false,
            },
            E::Met { auto_accept: true },
        ],
        (S::Completing, _) => vec![
            E::IncomingOffer {
                ok: true,
                lan: false,
            },
            E::Met { auto_accept: true },
            E::EndedOk,
        ],
    };
    for e in path {
        s.on(e);
    }
    s.peer = "Lena".into();
    assert_eq!(s.state, state);
    assert_eq!(s.late, 0);
    s
}

fn events() -> Vec<E> {
    vec![
        E::SendIntent,
        E::IncomingOffer {
            ok: true,
            lan: false,
        },
        E::JobOk {
            phone: false,
            spacing: false,
        },
        E::JobRefused("Nothing to send".into()),
        E::Checked,
        E::Met { auto_accept: false },
        E::AnswerYes,
        E::AnswerNo,
        E::Progress(40),
        E::EndedOk,
        E::EndedFailed { cancelled: false },
        E::UserCancel,
        E::WaitOver,
        E::BeamOff,
        E::Ending,
    ]
}

/// Expected (next state, outs) of one cell, or `None` for a dropped (late / n/a) event.
fn expect(st: S, sender: bool, e: &E) -> Option<(S, Vec<O>)> {
    let busy_common = |e: &E| match e {
        E::SendIntent => Some((st, vec![O::Refused])),
        E::IncomingOffer { .. } => Some((st, vec![O::AutoNo])),
        _ => None,
    };
    if st != S::Free
        && let Some(r) = busy_common(e)
    {
        return Some(r);
    }
    let role_send = sender;
    Some(match (st, e) {
        (S::Free, E::SendIntent) => (S::Preparing, vec![O::Prepare]),
        (S::Free, E::IncomingOffer { .. }) => (S::Meeting, vec![O::Receive]),
        (S::Free, E::UserCancel | E::WaitOver | E::BeamOff) => (S::Free, vec![]),
        (S::Free, E::Ending) => (S::Free, vec![O::Exit]),
        (S::Free, _) => return None,

        (S::Preparing, E::JobOk { .. }) => (S::Meeting, vec![O::Meet]),
        (S::Preparing, E::JobRefused(m)) => (S::Free, vec![O::Say(m.clone())]),
        (S::Preparing, E::Progress(p)) => (S::Preparing, vec![O::Card(*p)]),
        (S::Preparing, E::EndedFailed { .. }) => (S::Free, vec![O::Failed]),
        (S::Preparing, E::UserCancel) => (S::Free, vec![O::CancelJob, O::DeleteItems]),
        (S::Preparing, E::BeamOff | E::Ending) => (S::Free, vec![O::CancelJob]),
        (S::Preparing, _) => return None,

        (S::Spacing, E::UserCancel) => (S::Free, vec![O::DeleteItems]),
        (S::Spacing, E::WaitOver) => (S::Meeting, vec![O::Meet]),
        (S::Spacing, E::BeamOff | E::Ending) => (S::Free, vec![]),
        (S::Spacing, _) => return None,

        (S::Meeting, E::Met { .. }) if role_send => (S::Deciding, vec![O::SendOffer]),
        (S::Meeting, E::Met { .. }) => (S::Deciding, vec![O::ShowQuestion]),
        (S::Meeting, E::EndedFailed { .. }) => (S::Free, vec![O::Failed]),
        (S::Meeting, E::UserCancel) => (S::Free, vec![O::Stop, O::Say("Cancelled".into())]),
        (S::Meeting, E::WaitOver) => (S::Free, vec![O::NobodyCame]),
        (S::Meeting | S::Deciding, E::BeamOff | E::Ending) => (S::Free, vec![O::Stop]),
        (S::Meeting, _) => return None,

        (S::Deciding, E::AnswerYes) if role_send => (S::Moving, vec![]),
        (S::Deciding, E::AnswerYes) => (S::Moving, vec![O::Accept]),
        (S::Deciding, E::AnswerNo) if role_send => (S::Free, vec![O::Say("Lena declined".into())]),
        (S::Deciding, E::AnswerNo) => (S::Free, vec![O::SendNo]),
        (S::Deciding, E::EndedFailed { .. }) => (S::Free, vec![O::Failed]),
        (S::Deciding, E::UserCancel) if role_send => (S::Free, vec![O::SendCancel]),
        (S::Deciding, E::UserCancel) => (S::Free, vec![O::SendNo]),
        (S::Deciding, E::WaitOver) if role_send => (S::Deciding, vec![O::NoAnswer]),
        (S::Deciding, _) => return None,

        (S::Moving, E::Progress(p)) => (S::Moving, vec![O::Card(*p)]),
        (S::Moving, E::EndedOk) if role_send => (S::Free, vec![O::Say("Sent".into())]),
        (S::Moving, E::EndedOk) => (S::Completing, vec![]),
        (S::Moving, E::EndedFailed { .. }) => (S::Free, vec![O::Failed, O::DeleteHelpers]),
        (S::Moving, E::UserCancel) => (S::Free, vec![O::Cancel]),
        (S::Moving, E::BeamOff) => (S::Free, vec![O::Stop]),
        (S::Moving, E::Ending) => (S::Free, vec![O::Stop, O::DeleteHelpers]),
        (S::Moving, _) => return None,

        (S::Completing, E::Checked) => (S::Free, vec![O::SavedCard]),
        (S::Completing, E::EndedOk) => (S::Completing, vec![O::Check]),
        (S::Completing, E::EndedFailed { .. }) => (
            S::Free,
            vec![
                O::DeleteBatch,
                O::Say("Couldn't save the files (HM-F01)".into()),
            ],
        ),
        (S::Completing, E::UserCancel | E::BeamOff | E::Ending) => (S::Completing, vec![]),
        (S::Completing, _) => return None,
    })
}

#[test]
fn every_cell() {
    let states = [
        S::Free,
        S::Preparing,
        S::Spacing,
        S::Meeting,
        S::Deciding,
        S::Moving,
        S::Completing,
    ];
    for st in states {
        for role in [Role::Sender, Role::Receiver] {
            if matches!(st, S::Preparing | S::Spacing) && role == Role::Receiver
                || st == S::Completing && role == Role::Sender
            {
                continue;
            }
            for e in events() {
                let mut s = at(st, role);
                let out = s.on(e.clone());
                match expect(st, role == Role::Sender, &e) {
                    Some((next, want)) => {
                        assert_eq!((s.state, out), (next, want), "{st:?} {role:?} {e:?}");
                        assert_eq!(s.late, 0, "{st:?} {role:?} {e:?}");
                    }
                    None => {
                        assert_eq!(
                            (s.state, out),
                            (st, vec![]),
                            "{st:?} {role:?} {e:?} is dropped"
                        );
                        assert_eq!(s.late, 1, "{st:?} {role:?} {e:?} counted late");
                    }
                }
            }
        }
    }
}

#[test]
fn variants_of_cells() {
    // Free: R.2 refuses → automatic no; a refused LAN connection is closed.
    let mut s = Slot::default();
    assert_eq!(
        s.on(E::IncomingOffer {
            ok: false,
            lan: false
        }),
        [O::AutoNo]
    );
    assert_eq!(
        s.on(E::IncomingOffer {
            ok: false,
            lan: true
        }),
        [O::CloseLan]
    );
    assert!(s.is_free());
    // Preparing: Phone chip opens the link and frees; spacing goes to the pacer.
    let mut s = at(S::Preparing, Role::Sender);
    assert_eq!(
        s.on(E::JobOk {
            phone: true,
            spacing: false
        }),
        [O::OpenPhoneLink]
    );
    assert!(s.is_free());
    let mut s = at(S::Preparing, Role::Sender);
    assert_eq!(
        s.on(E::JobOk {
            phone: false,
            spacing: true
        }),
        [O::Pace]
    );
    assert_eq!(s.state, S::Spacing);
    // Spacing cancel of a queued send keeps its items.
    let mut s = at(S::Spacing, Role::Sender);
    s.queued = true;
    assert_eq!(s.on(E::UserCancel), []);
    // Meeting as a LAN receive: another LAN offer is closed, a relay one gets an automatic no.
    let mut s = Slot::default();
    s.on(E::IncomingOffer {
        ok: true,
        lan: true,
    });
    assert_eq!(
        s.on(E::IncomingOffer {
            ok: true,
            lan: true
        }),
        [O::CloseLan]
    );
    assert_eq!(
        s.on(E::IncomingOffer {
            ok: true,
            lan: false
        }),
        [O::AutoNo]
    );
    // Receiver: own computer accepts without a question.
    let mut s = at(S::Meeting, Role::Receiver);
    assert_eq!(s.on(E::Met { auto_accept: true }), [O::Accept]);
    assert_eq!(s.state, S::Moving);
    // Deciding receiver: `06` → "Sender cancelled".
    let mut s = at(S::Deciding, Role::Receiver);
    assert_eq!(
        s.on(E::EndedFailed { cancelled: true }),
        [O::Say("Sender cancelled".into())]
    );
    // Completing: Ending waits for the renames, then exits after the card.
    let mut s = at(S::Completing, Role::Receiver);
    assert_eq!(s.on(E::Ending), []);
    assert_eq!(s.on(E::Checked), [O::SavedCard, O::Exit]);
}

#[test]
fn one_at_a_time() {
    let mut s = at(S::Moving, Role::Sender);
    assert_eq!(s.on(E::SendIntent), [O::Refused]);
    assert_eq!(
        s.on(E::IncomingOffer {
            ok: true,
            lan: false
        }),
        [O::AutoNo]
    );
    assert_eq!(s.on(E::EndedOk), [O::Say("Sent".into())]);
    assert_eq!(s.on(E::SendIntent), [O::Prepare]);
}

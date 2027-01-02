//! B (LNX-002): the state table of one bus connection and its retry pauses, free of any bus.

use std::time::Duration;

/// The states of the table in B.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum State {
    #[default]
    Closed,
    /// `close` is true when the last topic went while connecting ("mark to close").
    Connecting {
        close: bool,
    },
    Open,
    Waiting,
}

/// The events of the table: W, U (`last` = no topic is left), O, F, L, T, E.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    Want,
    Unwant { last: bool },
    Connected,
    Failed,
    Lost,
    Timer,
    Ending,
}

/// What the caller does after a step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Nothing,
    Connect,
    /// Add the topic to the list (its match rule is added once connected).
    AddToList,
    /// Open: add the topic's match rule and read its state.
    AddMatch,
    /// Remove the topic's match rules (and its list entry).
    RemoveMatch,
    /// Subscribe every rule of the list and read each topic's state once.
    SubscribeAll,
    StartTimer,
    StopTimer,
    Close,
}

/// One cell of the table; `None` is "not possible" (the caller's bug, the state stays).
pub fn step(s: State, e: Event) -> Option<(State, &'static [Action])> {
    use Action::*;
    use Event::*;
    use State::*;
    Some(match (s, e) {
        (Closed, Want) => (Connecting { close: false }, &[Connect]),
        (Closed, Unwant { .. } | Timer | Ending) => (Closed, &[Nothing]),
        (Connecting { .. }, Want) => (Connecting { close: false }, &[AddToList]),
        (Connecting { close }, Unwant { last }) => (
            Connecting {
                close: close || last,
            },
            &[RemoveMatch],
        ),
        (Connecting { close: false }, Connected) => (Open, &[SubscribeAll]),
        (Connecting { close: true }, Connected) => (Closed, &[Close]),
        (Connecting { .. }, Failed) => (Waiting, &[StartTimer]),
        (Connecting { .. }, Timer) => (s, &[Nothing]),
        (Connecting { .. }, Ending) => (Closed, &[Close]),
        (Open, Want) => (Open, &[AddMatch]),
        (Open, Unwant { last: false }) => (Open, &[RemoveMatch]),
        (Open, Unwant { last: true }) => (Closed, &[RemoveMatch, Close]),
        (Open, Lost) => (Waiting, &[StartTimer]),
        (Open, Timer) => (Open, &[Nothing]),
        (Open, Ending) => (Closed, &[Close]),
        (Waiting, Want) => (Waiting, &[AddToList]),
        (Waiting, Unwant { last: false }) => (Waiting, &[RemoveMatch]),
        (Waiting, Unwant { last: true }) => (Closed, &[RemoveMatch, StopTimer]),
        (Waiting, Timer) => (Connecting { close: false }, &[Connect]),
        (Waiting, Ending) => (Closed, &[StopTimer]),
        _ => return None,
    })
}

/// The restart pauses of `events-and-effects.md` part E: at once, 2, 4, 8, 16, 32, then every 60 s; a connection that
/// worked 10 minutes starts again from the front.
#[derive(Default)]
pub struct Backoff {
    tries: usize,
}

impl Backoff {
    /// The pause before the next try; `worked` is how long the last connection was open.
    pub fn next(&mut self, worked: Duration) -> Duration {
        if worked >= Duration::from_secs(600) {
            self.tries = 0;
        }
        const P: [u64; 7] = [0, 2, 4, 8, 16, 32, 60];
        let p = P[self.tries.min(P.len() - 1)];
        self.tries += 1;
        Duration::from_secs(p)
    }
}

#[cfg(test)]
mod tests {
    use super::Action::*;
    use super::Event::*;
    use super::State::*;
    use super::*;

    #[test]
    fn lnx_002_state_table_every_cell() {
        let c = Connecting { close: false };
        let m = Connecting { close: true };
        type Cell = (State, Event, Option<(State, &'static [Action])>);
        let cells: &[Cell] = &[
            (Closed, Want, Some((c, &[Connect]))),
            (Closed, Unwant { last: true }, Some((Closed, &[Nothing]))),
            (Closed, Connected, None),
            (Closed, Failed, None),
            (Closed, Lost, None),
            (Closed, Timer, Some((Closed, &[Nothing]))),
            (Closed, Ending, Some((Closed, &[Nothing]))),
            (c, Want, Some((c, &[AddToList]))),
            (c, Unwant { last: true }, Some((m, &[RemoveMatch]))),
            (c, Unwant { last: false }, Some((c, &[RemoveMatch]))),
            (c, Connected, Some((Open, &[SubscribeAll]))),
            (m, Connected, Some((Closed, &[Close]))),
            (c, Failed, Some((Waiting, &[StartTimer]))),
            (c, Lost, None),
            (c, Timer, Some((c, &[Nothing]))),
            (m, Ending, Some((Closed, &[Close]))),
            (Open, Want, Some((Open, &[AddMatch]))),
            (Open, Unwant { last: false }, Some((Open, &[RemoveMatch]))),
            (
                Open,
                Unwant { last: true },
                Some((Closed, &[RemoveMatch, Close])),
            ),
            (Open, Connected, None),
            (Open, Failed, None),
            (Open, Lost, Some((Waiting, &[StartTimer]))),
            (Open, Timer, Some((Open, &[Nothing]))),
            (Open, Ending, Some((Closed, &[Close]))),
            (Waiting, Want, Some((Waiting, &[AddToList]))),
            (
                Waiting,
                Unwant { last: false },
                Some((Waiting, &[RemoveMatch])),
            ),
            (
                Waiting,
                Unwant { last: true },
                Some((Closed, &[RemoveMatch, StopTimer])),
            ),
            (Waiting, Connected, None),
            (Waiting, Failed, None),
            (Waiting, Lost, None),
            (Waiting, Timer, Some((c, &[Connect]))),
            (Waiting, Ending, Some((Closed, &[StopTimer]))),
        ];
        for (s, e, want) in cells {
            assert_eq!(step(*s, *e), *want, "{s:?} {e:?}");
        }
        // A topic that comes back while marked to close clears the mark.
        assert_eq!(step(m, Want), Some((c, &[AddToList][..])));
    }

    #[test]
    fn lnx_002_retry_pauses() {
        let mut b = Backoff::default();
        let s = |n| Duration::from_secs(n);
        let got: Vec<_> = (0..9).map(|_| b.next(s(1))).collect();
        assert_eq!(got, [0, 2, 4, 8, 16, 32, 60, 60, 60].map(s));
        assert_eq!(b.next(s(599)), s(60));
        assert_eq!(b.next(s(600)), s(0));
        assert_eq!(b.next(s(0)), s(2));
    }
}

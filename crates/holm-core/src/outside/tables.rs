//! The remaining state tables of `tools-outside.md` *State tables*: *Place field*, *Position*, *Scan*, *Dictation*,
//! *Screenshot card* and *Code store*. Each is a pure `step(state, event) -> (state, actions)` that follows its table
//! cell by cell; `State::handle` wires them to effects (gap in `docs/findings-pkg-2-10.md` until then).
//! A cell that reads "not possible" keeps the state and gives `Act::NotPossible`.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    NotPossible,
    /// Arm (again) the 250 ms suggest timer.
    Arm,
    Disarm,
    ClearSuggestions,
    /// Place search; `first_only` is the count-1 search after Enter.
    Search {
        first_only: bool,
    },
    Cancel,
    TakeHighlighted,
    ShowSuggestions,
    /// The first found place is chosen (Enter while searching).
    ChooseFirst,
    Message(&'static str),
    Ask,
    SavePosition,
    /// W4 with the new place.
    Weather,
    Noted,
    Grab,
    CreateWindow,
    ReadQr,
    /// Q3 with the answer.
    Code,
    /// The *every end* of Q2.
    End,
    /// D2: find (and start) Handy.
    FindHandy,
    NeedsClick,
    StartHandy,
    HandyCard,
    ViewUp,
    ViewDown,
    CardAsk,
    ReplaceFile,
    StartTimer4s,
    /// S4 (Send, Shelf, picture or empty spot).
    S4,
    ReadText,
    ButtonOff,
    ShowText,
    CardDone,
    Write,
    Queue,
    RememberFailure,
    ApplyAgain,
    RestoreOld,
    Refreshed,
    Refused,
}
use Act::*;

const CANT_REACH: &str = "Can't reach the weather service – try again";
pub const NO_QR: &str = "No QR code found in the selected area.";

// ---------- Place field ----------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    Closed,
    Typing,
    /// `enter`: the search was started (or Enter pressed) by Enter, so its first place is chosen.
    Searching {
        enter: bool,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlaceEv {
    /// A key changed the text; the count of characters after it.
    Key(usize),
    Suggest,
    Found,
    Failed,
    Enter {
        highlighted: bool,
        suggestions: bool,
        text: usize,
    },
    Escape,
}

pub fn place(s: Place, e: PlaceEv) -> (Place, Vec<Act>) {
    use Place::*;
    use PlaceEv::*;
    match (s, e) {
        (Closed, Key(_) | Enter { .. }) => (s, vec![NotPossible]),
        (Closed, Suggest) => (s, vec![Disarm]),
        (Closed | Typing, Found | Failed) => (s, vec![]),
        (Closed, Escape) => (s, vec![]),
        (Typing, Key(n)) if n >= 2 => (Typing, vec![Arm]),
        (Typing, Key(_)) => (Typing, vec![Disarm, ClearSuggestions]),
        (Typing, Suggest) => (
            Searching { enter: false },
            vec![Search { first_only: false }],
        ),
        (
            Typing,
            Enter {
                highlighted: true, ..
            },
        ) => (Closed, vec![TakeHighlighted]),
        (
            Typing,
            Enter {
                suggestions: false,
                text,
                ..
            },
        ) if text > 0 => (Searching { enter: true }, vec![Search { first_only: true }]),
        (Typing, Enter { .. }) => (Typing, vec![]),
        (Typing, Escape) => (Closed, vec![]),
        (Searching { enter }, Key(n)) if n >= 2 => (Searching { enter }, vec![Arm]),
        (Searching { .. }, Key(_)) => (Typing, vec![Cancel, Disarm, ClearSuggestions]),
        (Searching { enter }, Suggest) => (
            Searching { enter },
            vec![Cancel, Search { first_only: false }],
        ),
        (Searching { enter: false }, Found) => (Typing, vec![ShowSuggestions]),
        (Searching { enter: true }, Found) => (Closed, vec![ChooseFirst]),
        (Searching { .. }, Failed) => (Typing, vec![Message(CANT_REACH)]),
        (
            Searching { .. },
            Enter {
                highlighted: true, ..
            },
        ) => (Closed, vec![Cancel, TakeHighlighted]),
        (
            Searching { .. },
            Enter {
                suggestions: false,
                text,
                ..
            },
        ) if text > 0 => (
            Searching { enter: true },
            vec![Cancel, Search { first_only: true }],
        ),
        (Searching { enter }, Enter { .. }) => (Searching { enter }, vec![]),
        (Searching { .. }, Escape) => (Closed, vec![Cancel]),
    }
}

// ---------- Position ----------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Position {
    NotAsked,
    Asking,
    Failed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PosEv {
    Ask,
    Found { valid: bool },
    Failed,
    PlaceOrField,
    Off,
}

pub fn position(s: Position, e: PosEv) -> (Position, Vec<Act>) {
    use PosEv as E;
    use Position::*;
    match (s, e) {
        (NotAsked | Failed, E::Ask) => (Asking, vec![Ask]),
        (Asking, E::Ask) => (Asking, vec![]),
        (NotAsked | Failed, E::Found { .. } | E::Failed) => (s, vec![]),
        (Asking, E::Found { valid: true }) => (NotAsked, vec![SavePosition, Weather]),
        (Asking, E::Found { valid: false } | E::Failed) => (Failed, vec![]),
        (NotAsked, E::PlaceOrField | E::Off) => (NotAsked, vec![]),
        (Asking, E::PlaceOrField | E::Off) => (NotAsked, vec![Cancel]),
        (Failed, E::PlaceOrField | E::Off) => (NotAsked, vec![]),
    }
}

// ---------- Scan ----------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scan {
    Idle,
    Waiting,
    Grabbing,
    Opening,
    Selecting,
    Reading,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScanEv {
    ScanQr,
    Delay,
    Grabbed {
        ok: bool,
    },
    WindowCreated {
        ok: bool,
    },
    /// `small`: the box is too small to read.
    Box {
        small: bool,
    },
    QrRead,
    /// `escape`: the cancel came from Escape (only that ends *Reading*).
    Cancel {
        escape: bool,
    },
    KeyboardGone,
    WindowLost,
    Ending,
    PickerOpen,
    WorkerDied,
}

pub fn scan(s: Scan, e: ScanEv) -> (Scan, Vec<Act>) {
    use Scan::*;
    use ScanEv as E;
    let end = || (Idle, vec![End]);
    let msg_end = |m| (Idle, vec![Message(m), End]);
    match (s, e) {
        (Idle, E::ScanQr) => (Waiting, vec![]),
        (_, E::ScanQr) => (s, vec![]),
        (Idle, E::Cancel { .. } | E::KeyboardGone | E::WindowLost | E::Ending | E::WorkerDied) => {
            (Idle, vec![])
        }
        (Idle, E::PickerOpen) => (Idle, vec![Noted]),
        (_, E::PickerOpen) => end(),
        (Waiting, E::Delay) => (Grabbing, vec![Grab]),
        (Grabbing, E::Grabbed { ok: true }) => (Opening, vec![CreateWindow]),
        (Grabbing, E::Grabbed { ok: false }) => msg_end("Couldn't take a picture of the screen."),
        (Opening, E::WindowCreated { ok: true }) => (Selecting, vec![]),
        (Opening, E::WindowCreated { ok: false }) => msg_end("Couldn't open the scan window."),
        (Selecting, E::Box { small: true }) => (Selecting, vec![]),
        (Selecting, E::Box { small: false }) => (Reading, vec![ReadQr]),
        (Reading, E::QrRead) => (Idle, vec![Code, End]),
        (Reading, E::Cancel { escape: false }) => (Reading, vec![]),
        (_, E::Cancel { .. }) => end(),
        (Selecting, E::KeyboardGone) => end(),
        (_, E::KeyboardGone) => (s, vec![]),
        (Waiting | Grabbing, E::WindowLost) => (s, vec![]),
        (_, E::WindowLost) => end(),
        (Grabbing | Reading, E::Ending) => (Idle, vec![Cancel]),
        (_, E::Ending) => (Idle, vec![]),
        (Grabbing, E::WorkerDied) => msg_end("Couldn't take a picture of the screen."),
        (Opening, E::WorkerDied) => msg_end("Couldn't open the scan window."),
        (Reading, E::WorkerDied) => msg_end(NO_QR),
        (_, E::WorkerDied) => (s, vec![]),
        // Every other answer in a state that does not wait for it is dropped.
        _ => (s, vec![]),
    }
}

// ---------- Dictation ----------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dictation {
    Off,
    /// On, but the answer is *no*.
    Unconfirmed,
    On,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SwitchOn {
    User,
    SyncNo,
    SyncYes,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DictEv {
    SwitchOn(SwitchOn),
    /// `Loaded(Holm3)`: the switch and `Answers.handy` as they are then.
    Loaded {
        switch: bool,
        yes: bool,
    },
    HandyFound(bool),
    Listening(bool),
    SwitchOff,
}

pub fn dictation(s: Dictation, e: DictEv) -> (Dictation, Vec<Act>) {
    use DictEv as E;
    use Dictation::*;
    match (s, e) {
        (Off, E::SwitchOn(SwitchOn::User)) => (On, vec![FindHandy]),
        (Off, E::SwitchOn(SwitchOn::SyncNo)) => (Unconfirmed, vec![]),
        (Off, E::SwitchOn(SwitchOn::SyncYes)) => (On, vec![]),
        (Off, E::Loaded { switch: false, .. }) => (Off, vec![]),
        (Off, E::Loaded { yes: false, .. }) => (Unconfirmed, vec![NeedsClick]),
        (Off, E::Loaded { .. }) => (On, vec![FindHandy]),
        (Off, _) => (Off, vec![]),
        (Unconfirmed, E::SwitchOn(SwitchOn::User)) => (On, vec![FindHandy]),
        (Unconfirmed, E::SwitchOn(SwitchOn::SyncNo)) => (Unconfirmed, vec![]),
        (Unconfirmed, E::SwitchOn(SwitchOn::SyncYes)) => (Unconfirmed, vec![NotPossible]),
        (Unconfirmed, E::Loaded { .. }) => (Unconfirmed, vec![NeedsClick]),
        (Unconfirmed, E::HandyFound(_)) => (s, vec![]),
        (On, E::SwitchOn(SwitchOn::User)) => (On, vec![FindHandy]),
        (On, E::SwitchOn(_)) => (On, vec![]),
        (On, E::Loaded { .. }) => (On, vec![FindHandy]),
        (On, E::HandyFound(true)) => (On, vec![StartHandy]),
        (On, E::HandyFound(false)) => (On, vec![HandyCard]),
        (_, E::Listening(true)) => (s, vec![ViewUp]),
        (_, E::Listening(false)) => (s, vec![ViewDown]),
        (Unconfirmed, E::SwitchOff) => (Off, vec![]),
        (On, E::SwitchOff) => (Off, vec![ViewDown]),
    }
}

// ---------- Screenshot card ----------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Card {
    None,
    Asked,
    Shown,
    Reading,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CardEv {
    /// A picture as S3; `allowed`: S3 lets a card come; `within_4s`: of the card's start.
    Picture {
        allowed: bool,
        within_4s: bool,
    },
    Shown,
    Refused,
    /// `CardTimedOut`, `CardDismissed` or replaced.
    Gone,
    /// *Send*, *Shelf*, the picture or an empty spot.
    Action,
    CopyText,
    TextDone,
    Off,
}

pub fn card(s: Card, e: CardEv) -> (Card, Vec<Act>) {
    use Card::*;
    use CardEv as E;
    match (s, e) {
        (None, E::Picture { allowed: true, .. }) => (Asked, vec![CardAsk]),
        (
            None,
            E::Picture { .. }
            | E::Shown
            | E::Refused
            | E::Gone
            | E::Action
            | E::CopyText
            | E::TextDone
            | E::Off,
        ) => (None, vec![]),
        (Asked, E::Picture { .. }) => (Asked, vec![ReplaceFile]),
        (Asked, E::Shown) => (Shown, vec![StartTimer4s]),
        (Asked, E::Refused | E::Gone) => (None, vec![]),
        (Asked, E::Action | E::CopyText) => (Asked, vec![NotPossible]),
        (Asked | Shown, E::TextDone) => (s, vec![]),
        (Asked | Shown, E::Off) => (None, vec![CardDone]),
        (
            Shown | Reading,
            E::Picture {
                within_4s: true,
                allowed,
            },
        ) => {
            if allowed {
                (Asked, vec![CardAsk])
            } else {
                (s, vec![])
            }
        }
        (Shown | Reading, E::Picture { .. }) => (s, vec![]),
        (Shown | Reading, E::Shown | E::Refused) => (s, vec![NotPossible]),
        (Shown, E::Gone) => (None, vec![]),
        (Shown, E::Action) => (None, vec![S4]),
        (Shown, E::CopyText) => (Reading, vec![ReadText]),
        (Reading, E::Gone) => (None, vec![Cancel]),
        (Reading, E::Action) => (None, vec![S4, Cancel]),
        (Reading, E::CopyText) => (Reading, vec![ButtonOff]),
        (Reading, E::TextDone) => (Shown, vec![ShowText, StartTimer4s]),
        (Reading, E::Off) => (None, vec![Cancel, CardDone]),
    }
}

// ---------- Code store ----------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    Busy,
    Unreadable,
    Locked,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Store {
    NotRead,
    Reading,
    Open,
    /// `before`: the state the write started in (*Open* or *Unreadable*); `failed_load`: a `LoadFailed` came during it.
    Writing {
        before: Before,
        failed_load: bool,
    },
    Failed(Failure),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Before {
    Open,
    Unreadable,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StoreEv {
    Load,
    Loaded,
    LoadFailed(Failure),
    Change,
    Written,
    /// `changed`: the file changed under the write (A2).
    SaveFailed {
        changed: bool,
    },
}

pub fn store(s: Store, e: StoreEv) -> (Store, Vec<Act>) {
    use Store::*;
    use StoreEv as E;
    match (s, e) {
        (NotRead, E::Load) => (Reading, vec![]),
        (_, E::Load) => (s, vec![]),
        (NotRead, E::Change) => (s, vec![Refused]),
        (NotRead, _) => (s, vec![NotPossible]),
        (Reading | Failed(_), E::Loaded) => (Open, vec![]),
        (Reading, E::LoadFailed(f)) => (Failed(f), vec![]),
        (Failed(Failure::Busy), E::LoadFailed(f)) => (Failed(f), vec![]),
        (Failed(_), E::LoadFailed(_)) => (s, vec![]),
        (Reading | Failed(Failure::Busy | Failure::Locked), E::Change) => (s, vec![Refused]),
        (Failed(Failure::Unreadable), E::Change) => (
            Writing {
                before: Before::Unreadable,
                failed_load: false,
            },
            vec![Write],
        ),
        (Reading | Failed(_) | Open, E::Written | E::SaveFailed { .. }) => (s, vec![NotPossible]),
        (Open, E::Loaded) => (Open, vec![]),
        (Open, E::LoadFailed(_)) => (Open, vec![]),
        (Open, E::Change) => (
            Writing {
                before: Before::Open,
                failed_load: false,
            },
            vec![Write],
        ),
        (Writing { .. }, E::Loaded) => (s, vec![Refreshed]),
        (Writing { before, .. }, E::LoadFailed(_)) => (
            Writing {
                before,
                failed_load: true,
            },
            vec![RememberFailure],
        ),
        (Writing { .. }, E::Change) => (s, vec![Queue]),
        (Writing { .. }, E::Written) => (Open, vec![Refreshed]),
        (Writing { .. }, E::SaveFailed { changed: true }) => (s, vec![ApplyAgain]),
        (Writing { before, .. }, E::SaveFailed { changed: false }) => (
            match before {
                Before::Open => Open,
                Before::Unreadable => Failed(Failure::Unreadable),
            },
            vec![RestoreOld, Message("Couldn't save the codes.")],
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn place_field_every_cell() {
        use Place::*;
        use PlaceEv as E;
        let s = |enter| Searching { enter };
        let en = |h, sg, t| E::Enter {
            highlighted: h,
            suggestions: sg,
            text: t,
        };
        let rows: &[(Place, PlaceEv, Place, &[Act])] = &[
            (Closed, E::Key(3), Closed, &[NotPossible]),
            (Closed, E::Suggest, Closed, &[Disarm]),
            (Closed, E::Found, Closed, &[]),
            (Closed, E::Failed, Closed, &[]),
            (Closed, en(false, false, 3), Closed, &[NotPossible]),
            (Closed, E::Escape, Closed, &[]),
            (Typing, E::Key(2), Typing, &[Arm]),
            (Typing, E::Key(1), Typing, &[Disarm, ClearSuggestions]),
            (
                Typing,
                E::Suggest,
                s(false),
                &[Search { first_only: false }],
            ),
            (Typing, E::Found, Typing, &[]),
            (Typing, E::Failed, Typing, &[]),
            (Typing, en(true, true, 3), Closed, &[TakeHighlighted]),
            (
                Typing,
                en(false, false, 3),
                s(true),
                &[Search { first_only: true }],
            ),
            (Typing, en(false, false, 0), Typing, &[]),
            (Typing, E::Escape, Closed, &[]),
            (s(false), E::Key(2), s(false), &[Arm]),
            (
                s(false),
                E::Key(1),
                Typing,
                &[Cancel, Disarm, ClearSuggestions],
            ),
            (
                s(false),
                E::Suggest,
                s(false),
                &[Cancel, Search { first_only: false }],
            ),
            (s(false), E::Found, Typing, &[ShowSuggestions]),
            (s(true), E::Found, Closed, &[ChooseFirst]),
            (s(false), E::Failed, Typing, &[Message(CANT_REACH)]),
            (
                s(false),
                en(true, true, 3),
                Closed,
                &[Cancel, TakeHighlighted],
            ),
            (
                s(false),
                en(false, false, 3),
                s(true),
                &[Cancel, Search { first_only: true }],
            ),
            (s(false), en(false, false, 0), s(false), &[]),
            (s(true), E::Escape, Closed, &[Cancel]),
        ];
        for (st, ev, to, acts) in rows {
            assert_eq!(place(*st, *ev), (*to, acts.to_vec()), "{st:?} {ev:?}");
        }
    }

    #[test]
    fn position_every_cell() {
        use PosEv as E;
        use Position::*;
        let rows: &[(Position, PosEv, Position, &[Act])] = &[
            (NotAsked, E::Ask, Asking, &[Ask]),
            (NotAsked, E::Found { valid: true }, NotAsked, &[]),
            (NotAsked, E::Failed, NotAsked, &[]),
            (NotAsked, E::PlaceOrField, NotAsked, &[]),
            (NotAsked, E::Off, NotAsked, &[]),
            (Asking, E::Ask, Asking, &[]),
            (
                Asking,
                E::Found { valid: true },
                NotAsked,
                &[SavePosition, Weather],
            ),
            (Asking, E::Found { valid: false }, Failed, &[]),
            (Asking, E::Failed, Failed, &[]),
            (Asking, E::PlaceOrField, NotAsked, &[Cancel]),
            (Asking, E::Off, NotAsked, &[Cancel]),
            (Failed, E::Ask, Asking, &[Ask]),
            (Failed, E::Found { valid: true }, Failed, &[]),
            (Failed, E::Failed, Failed, &[]),
            (Failed, E::PlaceOrField, NotAsked, &[]),
            (Failed, E::Off, NotAsked, &[]),
        ];
        for (st, ev, to, acts) in rows {
            assert_eq!(position(*st, *ev), (*to, acts.to_vec()), "{st:?} {ev:?}");
        }
    }

    #[test]
    fn scan_every_cell() {
        use Scan::*;
        use ScanEv as E;
        let grab_fail = "Couldn't take a picture of the screen.";
        let win_fail = "Couldn't open the scan window.";
        let evs = [
            E::ScanQr,
            E::Delay,
            E::Grabbed { ok: true },
            E::Grabbed { ok: false },
            E::WindowCreated { ok: true },
            E::WindowCreated { ok: false },
            E::Box { small: false },
            E::Box { small: true },
            E::QrRead,
            E::Cancel { escape: true },
            E::Cancel { escape: false },
            E::KeyboardGone,
            E::WindowLost,
            E::Ending,
            E::PickerOpen,
            E::WorkerDied,
        ];
        let end = (Idle, vec![End]);
        let expect = |s: Scan, e: ScanEv| -> (Scan, Vec<Act>) {
            match (s, e) {
                (Idle, E::ScanQr) => (Waiting, vec![]),
                (Idle, E::PickerOpen) => (Idle, vec![Noted]),
                (Idle, _) => (Idle, vec![]),
                (_, E::ScanQr) => (s, vec![]),
                (_, E::PickerOpen) => end.clone(),
                (Reading, E::Cancel { escape: false }) => (Reading, vec![]),
                (_, E::Cancel { .. }) => end.clone(),
                (Waiting, E::Delay) => (Grabbing, vec![Grab]),
                (Waiting, E::Ending) => (Idle, vec![]),
                (Waiting, _) => (Waiting, vec![]),
                (Grabbing, E::Grabbed { ok: true }) => (Opening, vec![CreateWindow]),
                (Grabbing, E::Grabbed { ok: false } | E::WorkerDied) => {
                    (Idle, vec![Message(grab_fail), End])
                }
                (Grabbing, E::Ending) => (Idle, vec![Cancel]),
                (Grabbing, _) => (Grabbing, vec![]),
                (Opening, E::WindowCreated { ok: true }) => (Selecting, vec![]),
                (Opening, E::WindowCreated { ok: false } | E::WorkerDied) => {
                    (Idle, vec![Message(win_fail), End])
                }
                (Opening, E::WindowLost) => end.clone(),
                (Opening, E::Ending) => (Idle, vec![]),
                (Opening, _) => (Opening, vec![]),
                (Selecting, E::Box { small: false }) => (Reading, vec![ReadQr]),
                (Selecting, E::KeyboardGone | E::WindowLost) => end.clone(),
                (Selecting, E::Ending) => (Idle, vec![]),
                (Selecting, _) => (Selecting, vec![]),
                (Reading, E::QrRead) => (Idle, vec![Code, End]),
                (Reading, E::WindowLost) => end.clone(),
                (Reading, E::Ending) => (Idle, vec![Cancel]),
                (Reading, E::WorkerDied) => (Idle, vec![Message(NO_QR), End]),
                (Reading, _) => (Reading, vec![]),
            }
        };
        for s in [Idle, Waiting, Grabbing, Opening, Selecting, Reading] {
            for e in evs {
                assert_eq!(scan(s, e), expect(s, e), "{s:?} {e:?}");
            }
        }
    }

    #[test]
    fn dictation_every_cell() {
        use DictEv as E;
        use Dictation::*;
        let rows: &[(Dictation, DictEv, Dictation, &[Act])] = &[
            (Off, E::SwitchOn(SwitchOn::User), On, &[FindHandy]),
            (Off, E::SwitchOn(SwitchOn::SyncNo), Unconfirmed, &[]),
            (Off, E::SwitchOn(SwitchOn::SyncYes), On, &[]),
            (
                Off,
                E::Loaded {
                    switch: false,
                    yes: true,
                },
                Off,
                &[],
            ),
            (
                Off,
                E::Loaded {
                    switch: true,
                    yes: false,
                },
                Unconfirmed,
                &[NeedsClick],
            ),
            (
                Off,
                E::Loaded {
                    switch: true,
                    yes: true,
                },
                On,
                &[FindHandy],
            ),
            (Off, E::HandyFound(true), Off, &[]),
            (Off, E::Listening(true), Off, &[]),
            (Off, E::SwitchOff, Off, &[]),
            (Unconfirmed, E::SwitchOn(SwitchOn::User), On, &[FindHandy]),
            (Unconfirmed, E::SwitchOn(SwitchOn::SyncNo), Unconfirmed, &[]),
            (
                Unconfirmed,
                E::SwitchOn(SwitchOn::SyncYes),
                Unconfirmed,
                &[NotPossible],
            ),
            (
                Unconfirmed,
                E::Loaded {
                    switch: true,
                    yes: false,
                },
                Unconfirmed,
                &[NeedsClick],
            ),
            (Unconfirmed, E::HandyFound(true), Unconfirmed, &[]),
            (Unconfirmed, E::Listening(true), Unconfirmed, &[ViewUp]),
            (Unconfirmed, E::Listening(false), Unconfirmed, &[ViewDown]),
            (Unconfirmed, E::SwitchOff, Off, &[]),
            (On, E::SwitchOn(SwitchOn::User), On, &[FindHandy]),
            (On, E::SwitchOn(SwitchOn::SyncNo), On, &[]),
            (On, E::SwitchOn(SwitchOn::SyncYes), On, &[]),
            (
                On,
                E::Loaded {
                    switch: true,
                    yes: true,
                },
                On,
                &[FindHandy],
            ),
            (On, E::HandyFound(true), On, &[StartHandy]),
            (On, E::HandyFound(false), On, &[HandyCard]),
            (On, E::Listening(true), On, &[ViewUp]),
            (On, E::Listening(false), On, &[ViewDown]),
            (On, E::SwitchOff, Off, &[ViewDown]),
        ];
        for (st, ev, to, acts) in rows {
            assert_eq!(dictation(*st, *ev), (*to, acts.to_vec()), "{st:?} {ev:?}");
        }
    }

    #[test]
    fn screenshot_card_every_cell() {
        use Card::*;
        use CardEv as E;
        let p = |allowed, within_4s| E::Picture { allowed, within_4s };
        let rows: &[(Card, CardEv, Card, &[Act])] = &[
            (None, p(true, false), Asked, &[CardAsk]),
            (None, p(false, false), None, &[]),
            (None, E::Shown, None, &[]),
            (None, E::Gone, None, &[]),
            (None, E::Action, None, &[]),
            (None, E::CopyText, None, &[]),
            (None, E::TextDone, None, &[]),
            (None, E::Off, None, &[]),
            (Asked, p(true, false), Asked, &[ReplaceFile]),
            (Asked, E::Shown, Shown, &[StartTimer4s]),
            (Asked, E::Refused, None, &[]),
            (Asked, E::Gone, None, &[]),
            (Asked, E::Action, Asked, &[NotPossible]),
            (Asked, E::CopyText, Asked, &[NotPossible]),
            (Asked, E::TextDone, Asked, &[]),
            (Asked, E::Off, None, &[CardDone]),
            (Shown, p(true, true), Asked, &[CardAsk]),
            (Shown, p(true, false), Shown, &[]),
            (Shown, E::Shown, Shown, &[NotPossible]),
            (Shown, E::Gone, None, &[]),
            (Shown, E::Action, None, &[S4]),
            (Shown, E::CopyText, Reading, &[ReadText]),
            (Shown, E::TextDone, Shown, &[]),
            (Shown, E::Off, None, &[CardDone]),
            (Reading, p(true, true), Asked, &[CardAsk]),
            (Reading, p(true, false), Reading, &[]),
            (Reading, E::Shown, Reading, &[NotPossible]),
            (Reading, E::Gone, None, &[Cancel]),
            (Reading, E::Action, None, &[S4, Cancel]),
            (Reading, E::CopyText, Reading, &[ButtonOff]),
            (Reading, E::TextDone, Shown, &[ShowText, StartTimer4s]),
            (Reading, E::Off, None, &[Cancel, CardDone]),
        ];
        for (st, ev, to, acts) in rows {
            assert_eq!(card(*st, *ev), (*to, acts.to_vec()), "{st:?} {ev:?}");
        }
    }

    #[test]
    fn code_store_every_cell() {
        use Failure::*;
        use Store::*;
        use StoreEv as E;
        let w = |before, failed_load| Writing {
            before,
            failed_load,
        };
        let wo = w(Before::Open, false);
        let msg = Message("Couldn't save the codes.");
        let rows: &[(Store, StoreEv, Store, &[Act])] = &[
            (NotRead, E::Load, Reading, &[]),
            (NotRead, E::Loaded, NotRead, &[NotPossible]),
            (NotRead, E::LoadFailed(Busy), NotRead, &[NotPossible]),
            (NotRead, E::Change, NotRead, &[Refused]),
            (NotRead, E::Written, NotRead, &[NotPossible]),
            (
                NotRead,
                E::SaveFailed { changed: false },
                NotRead,
                &[NotPossible],
            ),
            (Reading, E::Loaded, Open, &[]),
            (Reading, E::LoadFailed(Busy), Failed(Busy), &[]),
            (Reading, E::LoadFailed(Unreadable), Failed(Unreadable), &[]),
            (Reading, E::LoadFailed(Locked), Failed(Locked), &[]),
            (Reading, E::Change, Reading, &[Refused]),
            (Reading, E::Written, Reading, &[NotPossible]),
            (
                Reading,
                E::SaveFailed { changed: true },
                Reading,
                &[NotPossible],
            ),
            (Open, E::Loaded, Open, &[]),
            (Open, E::LoadFailed(Locked), Open, &[]),
            (Open, E::Change, wo, &[Write]),
            (Open, E::Written, Open, &[NotPossible]),
            (Open, E::SaveFailed { changed: false }, Open, &[NotPossible]),
            (wo, E::Loaded, wo, &[Refreshed]),
            (
                wo,
                E::LoadFailed(Locked),
                w(Before::Open, true),
                &[RememberFailure],
            ),
            (wo, E::Change, wo, &[Queue]),
            (wo, E::Written, Open, &[Refreshed]),
            (wo, E::SaveFailed { changed: true }, wo, &[ApplyAgain]),
            (
                wo,
                E::SaveFailed { changed: false },
                Open,
                &[RestoreOld, msg],
            ),
            (
                w(Before::Unreadable, false),
                E::SaveFailed { changed: false },
                Failed(Unreadable),
                &[RestoreOld, msg],
            ),
            (Failed(Busy), E::Loaded, Open, &[]),
            (Failed(Busy), E::LoadFailed(Locked), Failed(Locked), &[]),
            (Failed(Busy), E::Change, Failed(Busy), &[Refused]),
            (Failed(Busy), E::Written, Failed(Busy), &[NotPossible]),
            (Failed(Unreadable), E::Loaded, Open, &[]),
            (
                Failed(Unreadable),
                E::LoadFailed(Busy),
                Failed(Unreadable),
                &[],
            ),
            (
                Failed(Unreadable),
                E::Change,
                w(Before::Unreadable, false),
                &[Write],
            ),
            (
                Failed(Unreadable),
                E::Written,
                Failed(Unreadable),
                &[NotPossible],
            ),
            (Failed(Locked), E::Loaded, Open, &[]),
            (Failed(Locked), E::LoadFailed(Busy), Failed(Locked), &[]),
            (Failed(Locked), E::Change, Failed(Locked), &[Refused]),
            (
                Failed(Locked),
                E::SaveFailed { changed: false },
                Failed(Locked),
                &[NotPossible],
            ),
        ];
        for (st, ev, to, acts) in rows {
            assert_eq!(store(*st, *ev), (*to, acts.to_vec()), "{st:?} {ev:?}");
        }
    }
}

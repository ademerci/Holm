//! The switch (`transfer.md` O, BEA-001), the `Partial` list (R.5, R.9, H.10), the meeting waits (M.4) and the
//! progress pace (architecture 4.3: at most 10 events a second).

use holm_wire::transfer::PartialEntry;
use std::time::Duration;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SwitchOut {
    /// `Stop` the slot's op (goodbye first, whatever its state).
    StopSlot,
    /// `Cancel` each running automatic no.
    CancelAutoNos,
    NearbyStop,
    NearbyStart,
    PhoneClose,
    /// Facts heard by relay, friends and chat.
    BeamOff,
    BeamOn,
    QueueResume,
}

/// O.1 to O.3: the setting `AirDrop` and `UpdateInstalling`; Beam runs when the setting is on and no update installs.
#[derive(Clone, Copy, Debug)]
pub struct Switch {
    pub setting: bool,
    pub updating: bool,
}

impl Switch {
    pub fn new(setting: bool) -> Switch {
        Switch {
            setting,
            updating: false,
        }
    }

    pub fn on(&self) -> bool {
        self.setting && !self.updating
    }

    fn turn(&mut self, f: impl FnOnce(&mut Switch)) -> Vec<SwitchOut> {
        let was = self.on();
        f(self);
        match (was, self.on()) {
            (true, false) => vec![
                SwitchOut::StopSlot,
                SwitchOut::CancelAutoNos,
                SwitchOut::NearbyStop,
                SwitchOut::PhoneClose,
                SwitchOut::BeamOff,
            ],
            (false, true) => vec![
                SwitchOut::NearbyStart,
                SwitchOut::BeamOn,
                SwitchOut::QueueResume,
            ],
            _ => vec![],
        }
    }

    /// The user set *Beam*.
    pub fn set(&mut self, on: bool) -> Vec<SwitchOut> {
        self.turn(|s| s.setting = on)
    }

    /// `UpdateInstalling(b)`; the setting is not changed.
    pub fn update_installing(&mut self, b: bool) -> Vec<SwitchOut> {
        self.turn(|s| s.updating = b)
    }
}

/// What the Desk may start (O.4).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Start {
    Nearby,
    PhoneLink,
    Code,
    FileOffer,
    Shelf,
}

/// O.4: with the write permit not `Open`, only the Shelf works; the others show `first.not-yet` and claim nothing.
pub fn may_start(permit_open: bool, what: Start) -> Result<(), &'static str> {
    if permit_open || what == Start::Shelf {
        Ok(())
    } else {
        Err("first.not-yet")
    }
}

/// O.4: a queued send that was due while the permit was shut tries again after this.
pub const PERMIT_RETRY: Duration = Duration::from_secs(30);

/// M.4: how long a meeting keeps trying (the wait limits the tries until `ok`, never the transfer).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Meeter {
    FriendOrOwnSender,
    FriendOrOwnReceiver,
    CodeSender,
    CodeReceiver,
}

pub fn wait(m: Meeter) -> Duration {
    Duration::from_secs(match m {
        Meeter::FriendOrOwnSender => 40,
        Meeter::FriendOrOwnReceiver => 25,
        Meeter::CodeSender => 15 * 60,
        Meeter::CodeReceiver => 3 * 60,
    })
}

/// At most 10 progress events a second; the last one (bytes equal total) always passes.
#[derive(Clone, Debug, Default)]
pub struct Pace {
    last_ms: Option<i64>,
}

impl Pace {
    pub fn pass(&mut self, now_ms: i64, bytes: u64, total: u64) -> bool {
        let due = match self.last_ms {
            None => true,
            Some(l) => now_ms - l >= 100,
        };
        if due || bytes >= total {
            self.last_ms = Some(now_ms);
            true
        } else {
            false
        }
    }
}

/// `Partial` in memory. Entries are added before the yes goes out and removed when the batch or link ends;
/// `CleanStart` takes a copy and `Cleaned` removes exactly those entries (R.9).
#[derive(Clone, Debug, Default)]
pub struct Partial {
    pub list: Vec<PartialEntry>,
}

impl Partial {
    /// Add an entry; the caller saves `holm3.json` at once and waits for `Written` (or `SaveFailed`, then goes on).
    pub fn add(&mut self, e: PartialEntry) {
        self.list.push(e);
    }

    /// The batch or link with this token ended; true when something left (save).
    pub fn end(&mut self, token: &str) -> bool {
        let n = self.list.len();
        self.list.retain(|e| e.token != token);
        n != self.list.len()
    }

    /// R.9 at start: the entries to hand to `CleanStart`.
    pub fn clean_start(&self) -> Vec<PartialEntry> {
        self.list.clone()
    }

    /// `Cleaned`: exactly the cleaned entries leave; one added meanwhile stays.
    pub fn cleaned(&mut self, done: &[PartialEntry]) {
        self.list.retain(|e| !done.contains(e));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use holm_base::time::{Time, Zone};

    #[test]
    fn off_and_on() {
        let mut s = Switch::new(true);
        assert_eq!(s.set(true), vec![]);
        let off = s.set(false);
        assert_eq!(off.len(), 5);
        assert_eq!(off[0], SwitchOut::StopSlot);
        assert!(off.contains(&SwitchOut::PhoneClose) && off.contains(&SwitchOut::BeamOff));
        assert_eq!(s.set(false), vec![]);
        assert_eq!(
            s.set(true),
            vec![
                SwitchOut::NearbyStart,
                SwitchOut::BeamOn,
                SwitchOut::QueueResume
            ]
        );
    }

    #[test]
    fn update_acts_as_off_without_changing_the_setting() {
        let mut s = Switch::new(true);
        assert!(s.update_installing(true).contains(&SwitchOut::BeamOff));
        assert!(s.setting && !s.on());
        assert_eq!(s.set(true), vec![]);
        assert!(s.update_installing(false).contains(&SwitchOut::BeamOn));
        let mut s = Switch::new(false);
        assert_eq!(s.update_installing(true), vec![]);
        assert_eq!(s.update_installing(false), vec![]);
    }

    #[test]
    fn permit_gate() {
        assert_eq!(may_start(false, Start::PhoneLink), Err("first.not-yet"));
        assert_eq!(may_start(false, Start::FileOffer), Err("first.not-yet"));
        assert!(may_start(false, Start::Shelf).is_ok());
        assert!(may_start(true, Start::Code).is_ok());
    }

    #[test]
    fn waits() {
        assert_eq!(wait(Meeter::FriendOrOwnSender).as_secs(), 40);
        assert_eq!(wait(Meeter::FriendOrOwnReceiver).as_secs(), 25);
        assert_eq!(wait(Meeter::CodeSender).as_secs(), 900);
        assert_eq!(wait(Meeter::CodeReceiver).as_secs(), 180);
    }

    #[test]
    fn pace_ten_a_second_last_always() {
        let mut p = Pace::default();
        let passed = (0..1000).filter(|ms| p.pass(*ms, 1, 100)).count();
        assert_eq!(passed, 10);
        assert!(p.pass(1000 - 1 + 1, 100, 100));
        assert!(p.pass(1001, 100, 100));
    }

    fn e(t: &str) -> PartialEntry {
        PartialEntry {
            folder: "D".into(),
            token: t.into(),
            since: Time {
                ticks: 0,
                zone: Zone::Utc,
            },
        }
    }

    #[test]
    fn partial_clean_keeps_new_entries() {
        let mut p = Partial::default();
        p.add(e("000000000001"));
        p.add(e("000000000002"));
        let taken = p.clean_start();
        p.add(e("000000000003"));
        p.cleaned(&taken);
        assert_eq!(p.list, vec![e("000000000003")]);
        assert!(p.end("000000000003"));
        assert!(!p.end("000000000003"));
    }
}

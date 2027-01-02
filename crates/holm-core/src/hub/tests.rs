//! Core tests of `hub.md` *Tests*: fake clock, fake disk and fake platform (the effects are read, nothing runs).

use super::*;
use crate::common::{Mono, Now, Ops, Out, Seed, Wall};
use crate::facts::AreaId;
use crate::scheduler::Time;
use holm_tools::achievements::Fact as F;

const WORK: Rect = Rect {
    x: 0,
    y: 0,
    width: 1920,
    height: 1040,
};
/// 2027-01-02 12:00 UTC.
const NOON: i64 = 1_798_891_200_000;

struct H {
    st: State,
    ops: Ops,
    t: u64,
    wall: i64,
    timers: BTreeMap<TimerKey, u64>,
    logs: Vec<&'static str>,
}

impl H {
    fn bare() -> H {
        H {
            st: State::default(),
            ops: Ops::default(),
            t: 0,
            wall: NOON,
            timers: BTreeMap::new(),
            logs: Vec::new(),
        }
    }
    /// Started, settings and `holm3.json` loaded, a screen: ready to open.
    fn new(s: Settings) -> H {
        let mut h = H::bare();
        h.ev(Event::Started {
            version: "3.0.0".into(),
            island: Some("X".into()),
            offset_min: 0,
            sign_in: true,
        });
        h.ev(Event::SettingsLoaded(Some(Box::new(s))));
        h.ev(Event::Holm3Loaded(Some((LockWait::default(), true))));
        h.ev(Event::NotchScreen {
            work: WORK,
            scaling: 1000,
        });
        h.ev(Event::PermitOpen);
        h
    }
    fn locked(hash: &str) -> H {
        H::new(Settings {
            lock_enabled: true,
            lock_hash: Some(hash.into()),
            ..Default::default()
        })
    }
    fn run(&mut self, input: Input<'_, Event, TimerKey>) -> Vec<Effect> {
        let now = Now {
            mono: Mono(self.t),
            wall: Wall(self.wall),
        };
        let mut c = Ctx::new(AreaId::Hub, now, Seed([1; 32]), &mut self.ops);
        self.st.handle(&mut c, input);
        let (eff, timers, _) = c.into_parts();
        for (k, d) in timers {
            match d {
                Some(Due::Once {
                    at: Time::Mono(m), ..
                }) => {
                    self.timers.insert(k, m.0);
                }
                _ => {
                    self.timers.remove(&k);
                }
            }
        }
        let mut own = Vec::new();
        for e in eff {
            match e {
                Out::Own(e) => own.push(e),
                Out::System(SystemEffect::Log(Log::Error { cause, .. })) => self.logs.push(cause),
                Out::System(_) => {}
            }
        }
        own
    }
    fn ev(&mut self, e: Event) -> Vec<Effect> {
        self.run(Input::Own(e))
    }
    fn sys(&mut self, s: SystemEvent) -> Vec<Effect> {
        self.run(Input::System(&s))
    }
    /// Moves both clocks by `ms`, firing due timers.
    fn wait(&mut self, ms: u64) -> Vec<Effect> {
        self.t += ms;
        self.wall += ms as i64;
        let due: Vec<_> = self
            .timers
            .iter()
            .filter(|(_, at)| **at <= self.t)
            .map(|(k, _)| *k)
            .collect();
        let mut out = Vec::new();
        for k in due {
            self.timers.remove(&k);
            out.extend(self.run(Input::Timer(k)));
        }
        out
    }
    fn open(&mut self, p: PageKey) -> Vec<Effect> {
        let out = self.ev(Event::OpenWindow(p));
        if let Some(op) = out.iter().find_map(|e| {
            if let Effect::Create(op) = e {
                Some(*op)
            } else {
                None
            }
        }) {
            self.ev(Event::WindowCreated { op, ok: true });
        }
        out
    }
    fn checked(&mut self, out: &[Effect], ok: bool) -> Vec<Effect> {
        let op = out
            .iter()
            .find_map(|e| {
                if let Effect::LockMatches { op, .. } = e {
                    Some(*op)
                } else {
                    None
                }
            })
            .expect("a check job");
        self.ev(Event::LockChecked { op, result: Ok(ok) })
    }
}

fn raised(out: &[Effect]) -> Vec<Raised> {
    out.iter()
        .filter_map(|e| {
            if let Effect::Raise(r) = e {
                Some(r.clone())
            } else {
                None
            }
        })
        .collect()
}

fn has(out: &[Effect], r: Raised) -> bool {
    raised(out).contains(&r)
}

/// H1: minimized on Chat, `OpenWindow(general)`: no new window, restored, raised, on General.
#[test]
fn h1_open_again() {
    let mut h = H::new(Settings::default());
    h.open(PageKey::Chat);
    h.ev(Event::WindowState {
        minimized: true,
        maximized: false,
    });
    let out = h.open(PageKey::General);
    assert!(!out.iter().any(|e| matches!(e, Effect::Create(_))));
    let pos = |e: &Effect| out.iter().position(|x| x == e).unwrap();
    assert!(pos(&Effect::SetMinimized(false)) < pos(&Effect::Activate));
    assert!(
        has(&out, Raised::PageLeft(PageKey::Chat))
            && has(&out, Raised::PageShown(PageKey::General))
    );
    assert!(has(&out, Raised::CloseNotch));
}

/// H4: work area 700 high at scale 1: 676 high; 900 wide: inside; the two toggles ask the system.
#[test]
fn h4_size() {
    let (r, min) = place(
        Rect {
            x: 0,
            y: 0,
            width: 900,
            height: 700,
        },
        1000,
    );
    assert_eq!((r.width, r.height), (900, 676));
    assert!(r.x >= 0 && r.y >= 0 && r.x + r.width <= 900);
    assert_eq!(min, (720, 520));
    let (r, _) = place(
        Rect {
            x: 100,
            y: 0,
            width: 3840,
            height: 2080,
        },
        2000,
    );
    assert_eq!(
        (r.x, r.width, r.height),
        (100 + (3840 - 1960) / 2, 1960, 1480)
    );
    let mut h = H::new(Settings::default());
    h.open(PageKey::General);
    assert_eq!(
        h.ev(Event::ToggleMaximize),
        vec![Effect::SetMaximized(true)]
    );
    h.ev(Event::WindowState {
        minimized: false,
        maximized: true,
    });
    assert!(h.st.view().maximized);
    assert_eq!(
        h.ev(Event::ToggleMaximize),
        vec![Effect::SetMaximized(false)]
    );
}

/// H5: "3.0.0 • X"; no island: "3.0.0".
#[test]
fn h5_brand() {
    let h = H::new(Settings::default());
    assert_eq!(h.st.view().brand, "3.0.0 • X");
    let mut h = H::bare();
    h.ev(Event::Started {
        version: "3.0.0".into(),
        island: None,
        offset_min: 0,
        sign_in: false,
    });
    assert_eq!(h.st.view().brand, "3.0.0");
}

/// H6: 120 unread: "99+"; 0: none; leaving a page raises `PageLeft` for its owner.
#[test]
fn h6_badges() {
    let mut h = H::new(Settings::default());
    h.ev(Event::ChatUnread(120));
    assert_eq!(h.st.view().chat_badge.as_deref(), Some("99+"));
    h.ev(Event::ChatUnread(0));
    assert_eq!(h.st.view().chat_badge, None);
    h.open(PageKey::Activity);
    let out = h.ev(Event::Go(PageKey::General));
    assert!(has(&out, Raised::PageLeft(PageKey::Activity)));
}

/// H7: General then Beam, back twice: General, then closed; the hint names the page.
#[test]
fn h7_history() {
    let mut h = H::new(Settings::default());
    h.open(PageKey::General);
    assert_eq!(h.st.view().back_hint, "Close (Esc)");
    h.ev(Event::Go(PageKey::Beam));
    assert_eq!(h.st.view().back_hint, "Back to General (Alt+Left)");
    h.ev(Event::Back);
    assert_eq!(h.st.view().page, PageKey::General);
    let out = h.ev(Event::Back);
    assert!(out.contains(&Effect::Destroy));
    assert!(has(&out, Raised::HubWindow(Win::Closed, false)));
}

/// H12, H22, H41: three switches applied and the sign-in entry refused: two saved, the row back, the line with the
/// cause; after *Apply and close* it shows at the next opening; `Ok(false)` after "on": row off with a line.
#[test]
fn h12_sign_in_refused() {
    let mut h = H::new(Settings::default());
    h.open(PageKey::General);
    h.ev(Event::AutostartState(false));
    let out = h.ev(Event::Apply(
        vec![
            (SettingName::Autostart, true),
            (SettingName::Lyrics, true),
            (SettingName::MiniIdle, true),
        ],
        None,
    ));
    assert!(out.contains(&Effect::Set("Lyrics", "true".into())));
    assert!(out.contains(&Effect::Set("MiniIdle", "true".into())));
    assert!(has(
        &out,
        Raised::SettingsChanged(vec!["Lyrics".into(), "MiniIdle".into()], Origin::User)
    ));
    let op = out
        .iter()
        .find_map(|e| {
            if let Effect::Autostart { op, on: true } = e {
                Some(*op)
            } else {
                None
            }
        })
        .unwrap();
    assert!(
        h.st.real(SettingName::Autostart),
        "shows the asked value while it runs"
    );
    h.ev(Event::Close);
    let out = h.ev(Event::AutostartDone {
        op,
        result: Err("access denied".into()),
    });
    assert!(out.contains(&Effect::AutostartRead));
    assert!(!h.st.real(SettingName::Autostart));
    assert_eq!(h.logs, vec!["hub.autostart"]);
    h.open(PageKey::General);
    assert_eq!(
        h.st.view().apply_error.as_deref(),
        Some("Holm could not change the start at sign-in: access denied.")
    );
    // H41: the system says off after "on".
    let out = h.ev(Event::Apply(vec![(SettingName::Autostart, true)], None));
    assert_eq!(
        h.st.view().apply_error,
        None,
        "a footer Apply empties the line first"
    );
    let op = out
        .iter()
        .find_map(|e| {
            if let Effect::Autostart { op, .. } = e {
                Some(*op)
            } else {
                None
            }
        })
        .unwrap();
    h.ev(Event::AutostartDone {
        op,
        result: Ok(false),
    });
    assert!(!h.st.real(SettingName::Autostart));
    assert!(
        h.st.view()
            .apply_error
            .unwrap()
            .contains("switched off in the system's settings")
    );
}

/// S5.6: without the write permit the change waits and is sent on `PermitOpen`; a self-test run never touches it.
#[test]
fn sign_in_waits_for_permit() {
    let mut h = H::bare();
    h.ev(Event::Started {
        version: "3".into(),
        island: None,
        offset_min: 0,
        sign_in: true,
    });
    let out = h.ev(Event::Apply(vec![(SettingName::Autostart, true)], None));
    assert!(!out.iter().any(|e| matches!(e, Effect::Autostart { .. })));
    assert!(h.st.real(SettingName::Autostart));
    let out = h.ev(Event::PermitOpen);
    assert!(
        out.iter()
            .any(|e| matches!(e, Effect::Autostart { on: true, .. }))
    );
    let mut h = H::bare();
    h.ev(Event::Started {
        version: "3".into(),
        island: None,
        offset_min: 0,
        sign_in: false,
    });
    h.ev(Event::PermitOpen);
    assert!(
        h.ev(Event::Apply(vec![(SettingName::Autostart, true)], None))
            .is_empty()
    );
}

/// H14: ten open/close cycles: 5 s after the last no hub timer is left; the trim waits for a closed notch.
#[test]
fn h14_trim() {
    let mut h = H::new(Settings::default());
    for _ in 0..10 {
        h.open(PageKey::Chat);
        h.ev(Event::Close);
        h.wait(1000);
    }
    let out = h.wait(5000);
    assert_eq!(out, vec![Effect::TrimMemory]);
    assert!(h.timers.is_empty());
    h.ev(Event::NotchOpened);
    h.open(PageKey::Chat);
    h.ev(Event::Close);
    assert!(h.wait(5000).is_empty(), "notch open: the trim waits");
    assert_eq!(h.ev(Event::NotchClosed), vec![Effect::TrimMemory]);
    // Reopened meanwhile: nothing.
    h.open(PageKey::Chat);
    h.ev(Event::Close);
    h.open(PageKey::Chat);
    assert!(h.wait(5000).is_empty());
}

/// H16, H39: lock on, closed, a request before the settings are loaded: nothing, then `Locked`; back does nothing;
/// the right password opens the wanted page.
#[test]
fn h16_h39_lock_screen() {
    let mut h = H::bare();
    h.ev(Event::Started {
        version: "3".into(),
        island: None,
        offset_min: 0,
        sign_in: false,
    });
    assert!(h.ev(Event::OpenWindow(PageKey::Chat)).is_empty());
    h.ev(Event::Holm3Loaded(Some((LockWait::default(), true))));
    h.ev(Event::NotchScreen {
        work: WORK,
        scaling: 1000,
    });
    let out = h.ev(Event::SettingsLoaded(Some(Box::new(Settings {
        lock_enabled: true,
        lock_hash: Some("h".into()),
        ..Default::default()
    }))));
    assert!(out.iter().any(|e| matches!(e, Effect::Create(_))));
    assert!(has(&out, Raised::HubWindow(Win::Locked, false)));
    assert!(
        !raised(&out)
            .iter()
            .any(|r| matches!(r, Raised::PageShown(_)))
    );
    assert!(h.ev(Event::Back).is_empty());
    let out = h.ev(Event::Unlock("test".into()));
    let out = h.checked(&out, true);
    assert!(has(&out, Raised::PageShown(PageKey::Chat)));
    assert!(!h.st.view().locked);
}

/// H17, H18: five wrong tries start a wait that survives a restart and reopening; a sixth "current password" is
/// refused with the wait text without a job.
#[test]
fn h17_h18_wait() {
    let mut h = H::locked("h");
    h.open(PageKey::General);
    let mut saved = LockWait::default();
    for _ in 0..5 {
        let out = h.ev(Event::Unlock("nope".into()));
        let out = h.checked(&out, false);
        if let Some(Effect::SaveHolm3(w, _)) =
            out.iter().find(|e| matches!(e, Effect::SaveHolm3(..)))
        {
            saved = *w;
        }
    }
    assert_eq!(saved.tries, 5);
    assert_eq!(saved.until, NOON + 5000);
    assert_eq!(
        h.st.view().lock.message.as_deref(),
        Some("Incorrect password.")
    );
    // Restart: a new core with the saved holm3.json.
    let mut h2 = H::bare();
    h2.ev(Event::SettingsLoaded(Some(Box::new(Settings {
        lock_enabled: true,
        lock_hash: Some("h".into()),
        ..Default::default()
    }))));
    h2.ev(Event::Holm3Loaded(Some((saved, true))));
    h2.ev(Event::NotchScreen {
        work: WORK,
        scaling: 1000,
    });
    h2.open(PageKey::General);
    h2.wall += 1200;
    assert!(
        h2.ev(Event::Unlock("test".into())).is_empty(),
        "no job while waiting"
    );
    assert_eq!(
        h2.st.view().lock.message.as_deref(),
        Some("Too many attempts. Try again in 4s.")
    );
    // Close and open again: the wait still applies; so for the Change form.
    h2.ev(Event::Close);
    h2.open(PageKey::General);
    assert!(
        h2.ev(Event::LockChange("x".into(), "abcd".into(), "abcd".into()))
            .is_empty()
    );
    assert!(
        h2.st
            .view()
            .lock
            .message
            .unwrap()
            .starts_with("Too many attempts.")
    );
    // The sixth wrong try doubles the wait.
    h2.wall += 5000;
    let out = h2.ev(Event::Unlock("nope".into()));
    let out = h2.checked(&out, false);
    assert!(out.contains(&Effect::SaveHolm3(
        LockWait {
            until: h2.wall + 10_000,
            tries: 6
        },
        true
    )));
    assert_eq!(lock::wait_secs(10), 160);
    assert_eq!(lock::wait_secs(11), 300);
    assert_eq!(lock::wait_secs(40), 300);
}

/// S7.3: a wait more than 300 s ahead is cut at load and on `ClockChanged`.
#[test]
fn wait_cut() {
    let mut h = H::bare();
    let out = h.ev(Event::Holm3Loaded(Some((
        LockWait {
            until: NOON + 3_600_000,
            tries: 9,
        },
        true,
    ))));
    assert!(out.contains(&Effect::SaveHolm3(
        LockWait {
            until: NOON + 300_000,
            tries: 9
        },
        true
    )));
    h.wall -= 1_000_000;
    let out = h.sys(SystemEvent::ClockChanged);
    assert!(out.contains(&Effect::SaveHolm3(
        LockWait {
            until: NOON - 700_000,
            tries: 9
        },
        true
    )));
}

/// H20, H43: an empty password matches nothing without a job; a damaged hash shows the line and counts tries;
/// with `holm3.json` failed five wrong tries still start a wait, and a later load merges the higher values.
#[test]
fn h20_h43_damaged_and_failed() {
    let mut h = H::bare();
    h.ev(Event::SettingsLoaded(Some(Box::new(Settings {
        lock_enabled: true,
        lock_hash: Some("broken".into()),
        lock_damaged: true,
        ..Default::default()
    }))));
    h.ev(Event::NotchScreen {
        work: WORK,
        scaling: 1000,
    });
    assert!(
        h.ev(Event::OpenWindow(PageKey::General)).is_empty(),
        "waits for holm3.json"
    );
    h.ev(Event::Holm3Loaded(None));
    h.open(PageKey::General);
    assert!(h.st.view().lock.damaged.is_some());
    let out = h.ev(Event::Unlock(String::new()));
    assert!(!out.iter().any(|e| matches!(e, Effect::LockMatches { .. })));
    for _ in 0..4 {
        let out = h.ev(Event::Unlock("test".into()));
        h.checked(&out, false);
    }
    assert!(h.ev(Event::Unlock("test".into())).is_empty());
    assert!(
        h.st.view()
            .lock
            .message
            .unwrap()
            .starts_with("Too many attempts.")
    );
    let out = h.ev(Event::Holm3Loaded(Some((
        LockWait { until: 0, tries: 2 },
        true,
    ))));
    assert!(out.contains(&Effect::SaveHolm3(
        LockWait {
            until: NOON + 5000,
            tries: 5
        },
        true
    )));
}

/// H37: window closed while a check runs: a wrong answer counts; a pending *Disable lock* changes nothing; a new
/// window's *Unlock* is ignored until the orphaned job answered.
#[test]
fn h37_orphaned() {
    let mut h = H::locked("h");
    h.open(PageKey::General);
    let job = h.ev(Event::Unlock("nope".into()));
    h.ev(Event::Close);
    h.open(PageKey::General);
    assert!(h.st.view().lock.busy);
    assert!(h.ev(Event::Unlock("test".into())).is_empty());
    let out = h.checked(&job, false);
    assert!(
        out.iter()
            .any(|e| matches!(e, Effect::SaveHolm3(LockWait { tries: 1, .. }, _)))
    );
    assert_eq!(h.st.view().lock.message, None);
    // Unlocked, the Disable form, closed before the answer: nothing changes.
    let out = h.ev(Event::Unlock("test".into()));
    h.checked(&out, true);
    let job = h.ev(Event::LockDisable("test".into()));
    h.ev(Event::Close);
    let out = h.checked(&job, true);
    assert!(!out.iter().any(|e| matches!(e, Effect::Set(..))));
    assert!(h.st.lock_on());
}

/// S7.4: the forms' checks and successes.
#[test]
fn lock_forms() {
    let mut h = H::new(Settings::default());
    h.open(PageKey::Lock);
    h.ev(Event::LockEnable("abc".into(), "abc".into()));
    assert_eq!(
        h.st.view().lock.message.as_deref(),
        Some("Use at least 4 characters.")
    );
    h.ev(Event::LockEnable("abcd".into(), "abce".into()));
    assert_eq!(
        h.st.view().lock.message.as_deref(),
        Some("Passwords do not match.")
    );
    let out = h.ev(Event::LockEnable("abcd".into(), "abcd".into()));
    let op = out
        .iter()
        .find_map(|e| {
            if let Effect::LockHash { op, .. } = e {
                Some(*op)
            } else {
                None
            }
        })
        .unwrap();
    let out = h.ev(Event::LockHashed {
        op,
        result: Ok("HASH".into()),
    });
    assert!(out.contains(&Effect::Set("SettingsLockHash", "\"HASH\"".into())));
    assert!(out.contains(&Effect::SaveSettings));
    let v = h.st.view().lock;
    assert!(v.status_on && v.taken == 1);
    // Change: right current, new too short: the wait is reset, the length line shows.
    let out = h.ev(Event::LockChange("abcd".into(), "xy".into(), "xy".into()));
    h.checked(&out, true);
    assert_eq!(
        h.st.view().lock.message.as_deref(),
        Some("Use at least 4 characters.")
    );
    let out = h.ev(Event::LockChange(
        "abcd".into(),
        "wxyz".into(),
        "wxyz".into(),
    ));
    let out = h.checked(&out, true);
    let op = out
        .iter()
        .find_map(|e| {
            if let Effect::LockHash { op, .. } = e {
                Some(*op)
            } else {
                None
            }
        })
        .unwrap();
    h.ev(Event::LockHashed {
        op,
        result: Err(()),
    });
    assert_eq!(
        h.st.view().lock.message.as_deref(),
        Some("Couldn't save the password.")
    );
    let out = h.ev(Event::LockDisable("bad".into()));
    h.checked(&out, false);
    assert_eq!(
        h.st.view().lock.message.as_deref(),
        Some("Enter your current password to disable the lock.")
    );
    let out = h.ev(Event::LockDisable("abcd".into()));
    let out = h.checked(&out, true);
    assert!(out.contains(&Effect::Set("SettingsLockHash", "null".into())));
    assert!(!h.st.view().lock.status_on);
    // A job whose worker died: nothing counted.
    let out = h.ev(Event::LockEnable("abcd".into(), "abcd".into()));
    let op = out
        .iter()
        .find_map(|e| {
            if let Effect::LockHash { op, .. } = e {
                Some(*op)
            } else {
                None
            }
        })
        .unwrap();
    h.sys(SystemEvent::WorkerDied {
        worker: crate::common::WorkerId::Job,
        ops: vec![op],
    });
    assert!(!h.st.view().lock.busy);
    assert_eq!(h.logs.last(), Some(&"hub.lock-job"));
}

fn loaded(h: &mut H, t: Trophies) -> Vec<Effect> {
    h.ev(Event::TrophiesLoaded(Some(t)))
}

fn unlocked(out: &[Effect]) -> Vec<&'static str> {
    raised(out)
        .into_iter()
        .filter_map(|r| {
            if let Raised::AchievementUnlocked(id) = r {
                Some(id)
            } else {
                None
            }
        })
        .collect()
}

/// H32: streak 6 with yesterday, `NotchOpened` today: `streak-7`; at 02:30 `night-owl`; at 04:00 not.
#[test]
fn h32_streak_in_core() {
    let mut h = H::bare();
    let yesterday = holm_base::time::day_text(NOON / 86_400_000 - 1);
    h.ev(Event::Started {
        version: "3".into(),
        island: None,
        offset_min: 0,
        sign_in: false,
    });
    loaded(
        &mut h,
        Trophies {
            counters: vec![("streak".into(), 6)],
            unlocked: vec![],
            streak_day: Some(yesterday),
        },
    );
    // Started already counted today; so the loud unlock came with the load.
    assert_eq!(h.st.trophies.as_ref().unwrap().counter("streak"), 7);
    let mut h = H::bare();
    let yesterday = holm_base::time::day_text(NOON / 86_400_000 - 1);
    loaded(
        &mut h,
        Trophies {
            counters: vec![("streak".into(), 6)],
            unlocked: vec![],
            streak_day: Some(yesterday),
        },
    );
    let out = h.ev(Event::NotchOpened);
    assert_eq!(unlocked(&out), vec!["streak-7"]);
    h.wall = NOON - 12 * 3_600_000 + 4 * 3_600_000;
    assert!(unlocked(&h.ev(Event::NotchOpened)).is_empty());
    h.wall = NOON - 12 * 3_600_000 + 2 * 3_600_000 + 1_800_000;
    assert_eq!(unlocked(&h.ev(Event::NotchOpened)), vec!["night-owl"]);
}

/// H33, H40: at its goal at start: unlocked, no card; facts before `Loaded` counted after; a quiet friends count
/// gives no card; a damaged file is never written.
#[test]
fn h33_h40_load() {
    let mut h = H::bare();
    h.ev(Event::NotchReady);
    h.ev(Event::Counter(F::FriendsCount { n: 5, quiet: true }));
    h.ev(Event::Counter(F::MessageCounted));
    let out = loaded(
        &mut h,
        Trophies {
            counters: vec![("songs".into(), 100)],
            ..Default::default()
        },
    );
    assert_eq!(unlocked(&out), vec!["chat-1"]);
    let cards: Vec<_> = out
        .iter()
        .filter(|e| matches!(e, Effect::Card(_)))
        .collect();
    assert_eq!(cards.len(), 1);
    assert_eq!(h.st.view().achievements.count, 4);
    assert!(has(&out, Raised::AchievementCount(4)));
    // A damaged file: no save ever.
    let mut h = H::bare();
    h.ev(Event::TrophiesLoaded(None));
    h.ev(Event::Counter(F::MessageCounted));
    assert!(h.wait(10_000).is_empty());
    assert!(h.st.view().achievements.failed);
    assert_eq!(h.st.view().achievements.header, "0 of 22 unlocked");
}

/// H34, H40: notch open, two unlocks: one card "2 achievements unlocked"; after it ended the next names only the
/// new one; 22 of 22: "You have them all."; sharing off: no claim.
#[test]
fn h34_card_and_page() {
    let mut h = H::new(Settings::default());
    loaded(&mut h, Trophies::default());
    h.ev(Event::Counter(F::MessageCounted));
    let out = h.ev(Event::Counter(F::WaveCounted));
    assert!(
        !out.iter().any(|e| matches!(e, Effect::Card(_))),
        "before NotchReady: collected"
    );
    let out = h.ev(Event::NotchReady);
    let Some(Effect::Card(card)) = out.iter().find(|e| matches!(e, Effect::Card(_))) else {
        panic!()
    };
    assert_eq!(card.heading(), "2 achievements unlocked");
    assert_eq!(card.body(), "Say hi · Send your first chat message");
    h.ev(Event::CardEnded { show: false });
    let out = h.ev(Event::Counter(F::Counted("notes".into(), 1)));
    let Some(Effect::Card(card)) = out.iter().find(|e| matches!(e, Effect::Card(_))) else {
        panic!()
    };
    assert_eq!((card.count, card.first), (1, "notes-1"));
    let out = h.ev(Event::CardEnded { show: true });
    assert!(has(&out, Raised::PageShown(PageKey::Achievements)));
    assert_eq!(
        h.st.view().achievements.line,
        Some("Your friends see how many you have.")
    );
    let mut s = Settings::default();
    s.bools.insert("ShareActivity".into(), false);
    let mut h = H::new(s);
    let all = Trophies {
        unlocked: holm_tools::achievements::TABLE
            .iter()
            .map(|d| (d.id.to_owned(), 1))
            .collect(),
        ..Default::default()
    };
    assert_eq!(h.st.view().achievements.line, None);
    loaded(&mut h, all);
    assert_eq!(h.st.view().achievements.line, Some("You have them all."));
    assert_eq!(
        h.st.view().achievements.tiles[0].line,
        "Unlocked 1 Jan 1970"
    );
}

/// `AchievementPopups` off: no card, but still `AchievementUnlocked`.
#[test]
fn popups_off() {
    let mut s = Settings::default();
    s.bools.insert("AchievementPopups".into(), false);
    let mut h = H::new(s);
    h.ev(Event::NotchReady);
    loaded(&mut h, Trophies::default());
    let out = h.ev(Event::Counter(F::MessageCounted));
    assert_eq!(unlocked(&out), vec!["chat-1"]);
    assert!(!out.iter().any(|e| matches!(e, Effect::Card(_))));
}

/// H36: A1 of `formats-files.md` read and written back with the same members.
#[test]
fn h36_a1_roundtrip() {
    let a1 = r#"{"Counters":{"streak":3,"mb-sent":5000000000},"Unlocked":{"friend-1":1798000000},"StreakDay":"2026-12-27"}"#;
    let read = || match holm_account::section::read_trophies(a1.as_bytes()) {
        holm_account::section::Read::Opened(t) => t,
        _ => panic!("A1 reads"),
    };
    let mut h = H::bare();
    loaded(&mut h, from_file(read()));
    let out = h.wait(5000);
    let Some(Effect::SaveTrophies(text)) = out.first() else {
        panic!("saved")
    };
    let holm_account::section::Read::Opened(back) =
        holm_account::section::read_trophies(text.as_bytes())
    else {
        panic!()
    };
    let orig = read();
    assert_eq!(back.counters, orig.counters);
    assert_eq!(back.unlocked[0], orig.unlocked[0]);
    assert!(
        back.unlocked.iter().any(|(k, _)| k == "beam-gb"),
        "5000000000 MiB reaches its goal at load"
    );
    assert_eq!(back.streak_day, orig.streak_day);
}

/// H38: a count not yet saved, then `TrophiesSynced`: the higher value stays.
#[test]
fn h38_sync() {
    let mut h = H::bare();
    loaded(&mut h, Trophies::default());
    for _ in 0..3 {
        h.ev(Event::Counter(F::MessageCounted));
    }
    let out = h.ev(Event::TrophiesSynced(Trophies {
        counters: vec![("messages".into(), 1)],
        ..Default::default()
    }));
    assert!(has(&out, Raised::TrophiesChanged { kept: false }));
    let out = h.wait(5000);
    let Some(Effect::SaveTrophies(text)) = out.first() else {
        panic!()
    };
    assert!(text.contains("\"messages\":3"));
}

/// H45: a counter changes without an unlock: saved and `TrophiesChanged`; the friends counter alone keeps no
/// `KeptChanged`.
#[test]
fn h45_change_saved() {
    let mut h = H::bare();
    loaded(
        &mut h,
        Trophies {
            counters: vec![("songs".into(), 5)],
            ..Default::default()
        },
    );
    h.wait(5000);
    let out = h.ev(Event::Counter(F::Counted("songs".into(), 1)));
    assert_eq!(raised(&out), vec![Raised::TrophiesChanged { kept: true }]);
    assert!(matches!(
        h.wait(5000).first(),
        Some(Effect::SaveTrophies(_))
    ));
    let out = h.ev(Event::Counter(F::FriendsCount { n: 0, quiet: false }));
    assert_eq!(raised(&out), vec![Raised::TrophiesChanged { kept: false }]);
}

/// H46: moved, `HideHub` on and off: `Show` with the moved rectangle; a second `Loaded` with an unsaved count keeps it.
#[test]
fn h46_hide_and_second_load() {
    let mut h = H::new(Settings::default());
    h.open(PageKey::Color);
    let moved = Rect {
        x: 5,
        y: 6,
        width: 980,
        height: 740,
    };
    h.ev(Event::WindowBounds(Some(moved)));
    assert_eq!(h.ev(Event::HideHub(true)), vec![Effect::Hide]);
    let out = h.ev(Event::HideHub(false));
    assert_eq!(out[0], Effect::Show(moved));
    assert!(has(&out, Raised::WindowShowing(moved)));
    loaded(&mut h, Trophies::default());
    h.ev(Event::Counter(F::MessageCounted));
    loaded(
        &mut h,
        Trophies {
            counters: vec![("songs".into(), 2)],
            ..Default::default()
        },
    );
    let t = h.st.trophies.as_ref().unwrap();
    assert_eq!((t.counter("songs"), t.counter("messages")), (2, 1));
    assert!(t.unlocked_at("chat-1").is_some());
}

/// H42: `Animations` stored on, in force off, flipped on and applied: `SettingsChanged` names it; a Start page check
/// box applied keeps `ApplyError`.
#[test]
fn h42_animations_and_check_box() {
    let mut h = H::new(Settings::default());
    h.ev(Event::AnimationsInForce(false));
    assert!(!h.st.real(SettingName::Animations));
    let out = h.ev(Event::Apply(vec![(SettingName::Animations, true)], None));
    assert!(has(
        &out,
        Raised::SettingsChanged(vec!["Animations".into()], Origin::User)
    ));
    h.st.apply_error = Some("x".into());
    h.ev(Event::Apply(vec![(SettingName::AiUsage, false)], None));
    assert_eq!(h.st.apply_error.as_deref(), Some("x"));
}

/// H44, S5.5: several settings in one call give one save; a `WindowLost` sends `PageLeft` and no `Destroy`; the
/// winter bit and the Beam tool are written where they are stored.
#[test]
fn h44_apply_and_lost() {
    let mut h = H::new(Settings {
        winter: 0xFFFF,
        ..Default::default()
    });
    h.open(PageKey::Winter);
    let out = h.ev(Event::Apply(
        vec![
            (SettingName::Winter(8), false),
            (SettingName::BeamInToolBar, false),
            (SettingName::Calls, false),
        ],
        None,
    ));
    assert_eq!(
        out.iter().filter(|e| **e == Effect::SaveSettings).count(),
        1
    );
    assert!(out.contains(&Effect::Set("WinterFeatures", (0xFFFF - 8).to_string())));
    assert!(out.contains(&Effect::Set("HomeHiddenTools", "[\"beam\"]".into())));
    assert!(has(
        &out,
        Raised::SettingsChanged(
            vec![
                "WinterFeatures".into(),
                "Calls".into(),
                "HomeHiddenTools".into()
            ],
            Origin::User
        )
    ));
    let out = h.ev(Event::WindowLost);
    assert!(has(&out, Raised::PageLeft(PageKey::Winter)));
    assert!(!out.contains(&Effect::Destroy));
}

/// H24 (core part), S5.7: the media row is absent without media keys and skipped by *Apply*; `SettingsSynced` gives
/// one `SettingsChanged(.., Synced)`.
#[test]
fn h24_rows_and_sync() {
    let mut h = H::new(Settings::default());
    h.ev(Event::Capabilities {
        media_keys: false,
        location: false,
    });
    let v = h.st.view();
    assert!(
        !v.rows
            .iter()
            .any(|r| r.name == SettingName::NotchOnlyPopups)
    );
    assert_eq!(
        v.rows
            .iter()
            .any(|r| r.name == SettingName::WeatherAutoLocation),
        cfg!(not(windows))
    );
    assert!(
        h.ev(Event::Apply(
            vec![(SettingName::NotchOnlyPopups, true)],
            None
        ))
        .is_empty()
    );
    let out = h.ev(Event::SettingsSynced(vec![("Calls".into(), false)]));
    assert_eq!(
        raised(&out),
        vec![Raised::SettingsChanged(
            vec!["Calls".into()],
            Origin::Synced
        )]
    );
    assert!(!h.st.real(SettingName::Calls));
    let v = h.st.view();
    let hot = v
        .rows
        .iter()
        .find(|r| r.name == SettingName::HotKey)
        .unwrap();
    assert!(hot.help.starts_with("Press Ctrl+H anywhere"));
    assert!(
        v.rows
            .iter()
            .find(|r| r.name == SettingName::Jelly)
            .unwrap()
            .hidden
    );
}

/// S6.7 and S4.6: a restart right after applying the sign-in waits for its answer; the design question is answered
/// "no" at the end of the program.
#[test]
fn restart_and_replace() {
    let mut h = H::new(Settings::default());
    let out = h.ev(Event::Apply(vec![(SettingName::Autostart, true)], None));
    let op = out
        .iter()
        .find_map(|e| {
            if let Effect::Autostart { op, .. } = e {
                Some(*op)
            } else {
                None
            }
        })
        .unwrap();
    assert!(h.ev(Event::Restart).is_empty());
    let out = h.ev(Event::AutostartDone {
        op,
        result: Ok(true),
    });
    assert!(has(&out, Raised::RestartRequested));
    h.open(PageKey::Language);
    h.ev(Event::RestartFailed);
    assert!(h.st.view().restart_line.is_some());
    h.ev(Event::Go(PageKey::General));
    assert!(h.st.view().restart_line.is_none());
    let out = h.ev(Event::SetLanguage("de".into()));
    assert!(out.contains(&Effect::Set("Language", "\"de\"".into())));
    h.ev(Event::AskReplace("Neon".into()));
    assert_eq!(h.st.view().ask_replace.as_deref(), Some("Neon"));
    let out = h.sys(SystemEvent::Ending {
        reason: crate::common::EndReason::Quit,
    });
    assert!(has(&out, Raised::ReplaceAnswered(false)));
}

#[test]
fn h28_start_page() {
    let mut h = H::new(Settings {
        hidden_tools: vec!["beam".into()],
        ..Default::default()
    });
    let out = h.ev(Event::StartLayout(Change::HideSection(
        "today".into(),
        true,
    )));
    let changed: Vec<_> = out
        .iter()
        .filter_map(|e| match e {
            Effect::Raise(Raised::SettingsChanged(n, Origin::User)) => Some(n.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(changed, vec![vec!["HomeHidden".to_string()]]);
    assert!(out.contains(&Effect::Set("HomeHidden", "[\"today\"]".into())));
    assert!(out.contains(&Effect::SaveSettings));
    // Showing the Beam tool with Beam off also switches `AirDrop` on, in the same `SettingsChanged`.
    let out = h.ev(Event::StartLayout(Change::ShowTool("beam".into(), true)));
    assert!(out.contains(&Effect::Set("AirDrop", "true".into())));
    assert!(out.contains(&Effect::Raise(Raised::SettingsChanged(
        vec!["HomeHiddenTools".into(), "AirDrop".into()],
        Origin::User
    ))));
    // AI usage has no switch-on here (its hint shows instead); reset gives the usual layout as empty lists.
    let out = h.ev(Event::StartLayout(Change::ShowTool("ai".into(), false)));
    assert!(!out.iter().any(|e| matches!(e, Effect::Set("AiUsage", _))));
    h.ev(Event::StartLayout(Change::Reset));
    assert!(h.st.layout().is_usual());
    // No change, nothing saved.
    assert!(h.ev(Event::StartLayout(Change::Reset)).is_empty());
}

fn row(h: &H, n: SettingName) -> holm_view::hub::RowView {
    h.st.view().rows.into_iter().find(|r| r.name == n).unwrap()
}

/// `motion.md` M7.5: "jelly" typed on General shows the row; a held Ctrl or another key empties the letters; a new
/// window hides it again while `Jelly` is off.
#[test]
fn typed_jelly() {
    let mut h = H::new(Settings::default());
    h.open(PageKey::General);
    for k in "xJel".chars() {
        h.ev(Event::TypedKey(Some(k), false));
    }
    h.ev(Event::TypedKey(Some('l'), true));
    for k in "jelly".chars() {
        h.ev(Event::TypedKey(Some(k), false));
    }
    assert!(!row(&h, SettingName::Jelly).hidden, "shown");
    h.ev(Event::Close);
    h.open(PageKey::General);
    assert!(row(&h, SettingName::Jelly).hidden);
    for k in "jel".chars() {
        h.ev(Event::TypedKey(Some(k), false));
    }
    h.ev(Event::TypedKey(None, false));
    for k in "ly".chars() {
        h.ev(Event::TypedKey(Some(k), false));
    }
    assert!(
        row(&h, SettingName::Jelly).hidden,
        "a lost focus emptied the letters"
    );
    // Not on another page.
    h.ev(Event::Go(PageKey::Beam));
    for k in "jelly".chars() {
        h.ev(Event::TypedKey(Some(k), false));
    }
    assert!(row(&h, SettingName::Jelly).hidden);
}

/// S3.5, S5.7, S6.5: own card, keys line, Beam's name line, Sky colours disabled without a wash, the look at creation.
#[test]
fn view_lines_and_look() {
    let mut h = H::new(Settings::default());
    h.ev(Event::RunningLook {
        wash: false,
        backdrop: Backdrop::Acrylic,
        window_corners: Some(8),
    });
    let out = h.open(PageKey::Beam);
    let at = |e: &Effect| out.iter().position(|x| x == e).unwrap();
    assert!(at(&Effect::SetBackdrop(Backdrop::Acrylic)) < at(&Effect::Place(place(WORK, 1000).0)));
    assert!(out.contains(&Effect::SetCorners(Some(8))));
    assert_eq!(
        row(&h, SettingName::SkyColors).disabled,
        Some("Sky colours need a design with cover colours.")
    );
    let v = h.st.view();
    assert!(v.beam_name_line.is_some() && v.keys_line.is_none() && v.own_card.is_none());
    h.ev(Event::ProfileName("Anna".into()));
    h.ev(Event::KeysHeld(Some(5)));
    h.ev(Event::OwnCard(OwnCard {
        name: "Anna".into(),
        ..Default::default()
    }));
    let v = h.st.view();
    assert!(v.beam_name_line.is_none());
    assert_eq!(
        v.keys_line.as_deref(),
        Some("Holm got 5 of the 7 keys. The others are held by another program.")
    );
    assert_eq!(v.own_card.unwrap().status_line(), "Set a status");
}

/// S6.9: data lines stand on their page only; the settings question's rows are labelled by their row; its *Apply* and
/// the Store answer are passed on once.
#[test]
fn data_lines_and_answers() {
    let mut h = H::new(Settings::default());
    h.open(PageKey::General);
    h.ev(Event::DataLines(
        PageKey::General,
        vec!["Settings could not be read.".into()],
    ));
    h.ev(Event::DataLines(
        PageKey::Chat,
        vec!["Chats could not be read.".into()],
    ));
    assert_eq!(
        h.st.view().data_lines,
        vec!["Settings could not be read.".to_string()]
    );
    h.ev(Event::SettingsQuestion(vec![
        ("Animations".into(), "false".into(), "true".into()),
        (
            "HotKeyCombo".into(),
            "\"Ctrl+J\"".into(),
            "\"Ctrl+H\"".into(),
        ),
    ]));
    let q = h.st.view().settings_question;
    assert_eq!(q[0].label, "Animations");
    assert_eq!(q[1].label, "HotKeyCombo");
    let choice = vec![("Animations".to_string(), true)];
    assert!(has(
        &h.ev(Event::SettingsChoice(choice.clone())),
        Raised::SettingsChoice(choice.clone())
    ));
    assert!(
        raised(&h.ev(Event::SettingsChoice(choice))).is_empty(),
        "once"
    );
    h.ev(Event::StoreOffer(true));
    assert!(h.st.view().store_offer);
    assert!(has(
        &h.ev(Event::StoreAnswer(false)),
        Raised::StoreAnswer(false)
    ));
    assert!(!h.st.view().store_offer);
    h.ev(Event::Go(PageKey::Chat));
    assert_eq!(
        h.st.view().data_lines,
        vec!["Chats could not be read.".to_string()]
    );
}

/// H11: no draft, Authenticator shown from the Start page: saved at once, the row shows on.
#[test]
fn h11_start_check_shows_on() {
    let mut s = Settings::default();
    s.bools.insert("Totp".into(), false);
    s.hidden_tools = vec!["totp".into()];
    let mut h = H::new(s);
    h.open(PageKey::Start);
    let out = h.ev(Event::StartLayout(Change::ShowTool("totp".into(), true)));
    assert!(out.contains(&Effect::SaveSettings));
    assert!(h.st.real(SettingName::Totp));
    let v = h.st.view();
    assert!(!v.start.tools.iter().find(|t| t.name == "totp").unwrap().off);
}

/// H21: a sync from a second computer carries no lock: the window opens unlocked.
#[test]
fn h21_lock_not_synced() {
    let mut h = H::new(Settings::default());
    h.ev(Event::SettingsSynced(vec![(
        "SettingsLockEnabled".into(),
        true,
    )]));
    h.open(PageKey::General);
    assert!(!h.st.view().locked);
}

/// H23 (hub half): while the shortcut dialog is open the hub takes no input; the help texts name the new combo.
#[test]
fn h23_shortcut_dialog() {
    let mut h = H::new(Settings::default());
    h.open(PageKey::General);
    h.ev(Event::ShortcutDialog(true));
    assert!(h.st.view().disabled);
    h.ev(Event::ShortcutDialog(false));
    assert!(!h.st.view().disabled);
    h.st.settings.hotkey = "Ctrl+Alt+N".into();
    assert!(row(&h, SettingName::HotKey).help.contains("Ctrl+Alt+N"));
}

/// H25, H26 (hub half): applied by the user the owner hears `User`; from a sync only `Synced`, and "Allow here"
/// sends `User` without changing the value.
#[test]
fn h25_h26_needs_click() {
    let mut h = H::new(Settings::default());
    h.open(PageKey::Popouts);
    let out = h.ev(Event::Apply(
        vec![(SettingName::AllNotifications, true)],
        None,
    ));
    assert!(has(
        &out,
        Raised::SettingsChanged(vec!["AllNotifications".into()], Origin::User)
    ));
    let out = h.ev(Event::SettingsSynced(vec![("Dictation".into(), true)]));
    assert_eq!(
        raised(&out),
        vec![Raised::SettingsChanged(
            vec!["Dictation".into()],
            Origin::Synced
        )]
    );
    h.ev(Event::NeedsClick(SettingName::Dictation, true));
    let r = row(&h, SettingName::Dictation);
    assert!(r.needs_click && r.real);
    let out = h.ev(Event::ConfirmHere(SettingName::Dictation));
    assert_eq!(
        raised(&out),
        vec![Raised::SettingsChanged(
            vec!["Dictation".into()],
            Origin::User
        )]
    );
    assert!(!out.iter().any(|e| matches!(e, Effect::Set(..))));
}

/// H27 (hub half): the Weather page has two rows on Linux.
#[test]
fn h27_weather_rows() {
    let h = H::new(Settings::default());
    let n =
        h.st.view()
            .rows
            .iter()
            .filter(|r| holm_view::rows::row(r.name).is_some_and(|d| d.page == PageKey::Weather))
            .count();
    if cfg!(not(windows)) {
        assert_eq!(n, 2);
    }
    assert!(n >= 1);
}

/// H29 (core half): Deutsch chosen: saved and announced at once, the tick moves; `Restart` asks for the restart.
#[test]
fn h29_language() {
    let mut h = H::new(Settings::default());
    h.open(PageKey::Language);
    assert!(h.st.view().languages[0].ticked);
    let out = h.ev(Event::SetLanguage("de".into()));
    assert!(has(
        &out,
        Raised::SettingsChanged(vec!["Language".into()], Origin::User)
    ));
    h.st.settings.language = "de".into();
    let l = h.st.view().languages;
    assert_eq!(
        l.iter()
            .filter(|x| x.ticked)
            .map(|x| x.label)
            .collect::<Vec<_>>(),
        vec!["Deutsch"]
    );
    assert_eq!(l.len(), 7);
    assert!(has(&h.ev(Event::Restart), Raised::RestartRequested));
}

/// H30 (hub half): the Updates page's title and its check box, applied at once.
#[test]
fn h30_updates_shell() {
    let mut h = H::new(Settings::default());
    h.open(PageKey::Updates);
    assert_eq!(h.st.view().updates_title, "Holm 3.0.0");
    let out = h.ev(Event::Apply(
        vec![(SettingName::CheckForUpdatesAutomatically, false)],
        None,
    ));
    assert!(out.contains(&Effect::SaveSettings));
    assert!(!row(&h, SettingName::CheckForUpdatesAutomatically).real);
}

/// H31 (hub half): `Account`'s `OpenWindow(Hub(profile))` on a fresh start opens the hub on Profile.
#[test]
fn h31_offer_opens_profile() {
    let mut h = H::new(Settings::default());
    let out = h.open(PageKey::Profile);
    assert!(has(&out, Raised::PageShown(PageKey::Profile)));
    assert_eq!(h.st.view().page, PageKey::Profile);
}

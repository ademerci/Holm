//! S7: the settings lock, its wait and its jobs (state table S7.5).

use super::{C, Effect, LockWait, Raised, State, Win, json_text, log, raise};
use crate::common::OpId;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Form {
    Unlock,
    Enable,
    Change,
    Disable,
}

#[derive(Debug)]
struct Job {
    op: OpId,
    form: Form,
    hashing: bool,
    new: String,
    confirm: String,
    orphaned: bool,
}

#[derive(Debug, Default)]
pub(super) struct Lock {
    pub(super) wait: LockWait,
    job: Option<Job>,
    pub(super) message: Option<String>,
    pub(super) taken: u32,
}

const MAX_WAIT_S: i64 = 300;

/// S7.3: 5, 10, 20, 40, 80, 160, then 300 s.
pub fn wait_secs(tries: u32) -> i64 {
    if tries < 5 {
        return 0;
    }
    let shift = (tries - 5).min(7);
    (5i64 << shift).min(MAX_WAIT_S)
}

fn utf16_len(s: &str) -> usize {
    s.encode_utf16().count()
}

impl Lock {
    pub(super) fn closed(&mut self) {
        if let Some(j) = &mut self.job {
            j.orphaned = true;
        }
        self.message = None;
    }

    pub(super) fn busy(&self) -> bool {
        self.job.is_some()
    }
}

impl State {
    fn save_wait(&self, c: &mut C) {
        c.emit(Effect::SaveHolm3(self.lock.wait, self.gif_auto));
    }

    fn waiting_secs(&self, now: i64) -> Option<i64> {
        let left = self.lock.wait.until - now;
        (left > 0).then(|| (left + 999) / 1000)
    }

    fn wrong_try(&mut self, c: &mut C) {
        let w = &mut self.lock.wait;
        w.tries = w.tries.saturating_add(1);
        if w.tries >= 5 {
            w.until = c.now.wall.0 + wait_secs(w.tries) * 1000;
        }
        self.save_wait(c);
    }

    fn reset_wait(&mut self, c: &mut C) {
        self.lock.wait = LockWait::default();
        self.save_wait(c);
    }

    /// S7.3 at the load of `holm3.json`; `merge` when the part had failed before and counted in memory.
    pub(super) fn lock_loaded(&mut self, c: &mut C, file: LockWait, merge: bool) {
        let mut save = false;
        if merge {
            let w = self.lock.wait;
            self.lock.wait = LockWait {
                until: w.until.max(file.until),
                tries: w.tries.max(file.tries),
            };
            save = true;
        } else {
            self.lock.wait = file;
        }
        save |= self.cut_wait(c);
        if save {
            self.save_wait(c);
        }
    }

    fn cut_wait(&mut self, c: &mut C) -> bool {
        let limit = c.now.wall.0 + MAX_WAIT_S * 1000;
        if self.lock.wait.until > limit {
            self.lock.wait.until = limit;
            true
        } else {
            false
        }
    }

    pub(super) fn lock_clock(&mut self, c: &mut C) {
        if self.cut_wait(c) {
            self.save_wait(c);
        }
    }

    fn stored_hash(&self) -> String {
        self.settings.lock_hash.clone().unwrap_or_default()
    }

    fn start_job(
        &mut self,
        c: &mut C,
        form: Form,
        hashing: bool,
        password: String,
        new: String,
        confirm: String,
    ) {
        let op = c.next_op();
        if hashing {
            c.emit(Effect::LockHash { op, password });
        } else {
            c.emit(Effect::LockMatches {
                op,
                stored: self.stored_hash(),
                password,
            });
        }
        self.lock.job = Some(Job {
            op,
            form,
            hashing,
            new,
            confirm,
            orphaned: false,
        });
    }

    /// The checks of S7.2 and S7.4 for every form.
    pub(super) fn lock_intent(
        &mut self,
        c: &mut C,
        form: Form,
        current: String,
        new: String,
        confirm: String,
    ) {
        if self.lock.job.is_some() {
            return;
        }
        self.lock.message = None;
        if form == Form::Enable {
            if let Some(m) = new_password_fault(&new, &confirm, "Passwords do not match.") {
                self.lock.message = Some(m.into());
            } else {
                self.start_job(c, form, true, new.clone(), new, confirm);
            }
            return;
        }
        if let Some(n) = self.waiting_secs(c.now.wall.0) {
            self.lock.message = Some(format!("Too many attempts. Try again in {n}s."));
            return;
        }
        if current.is_empty() {
            self.wrong_try(c);
            self.lock.message = Some(wrong_text(form).into());
            return;
        }
        self.start_job(c, form, false, current, new, confirm);
    }

    pub(super) fn lock_checked(&mut self, c: &mut C, op: OpId, result: Result<bool, ()>) {
        let Some(job) = self.lock.job.take_if(|j| j.op == op && !j.hashing) else {
            return;
        };
        match result {
            Err(()) => log(c, "hub.lock-job"),
            Ok(false) => {
                self.wrong_try(c);
                if !job.orphaned {
                    self.lock.message = Some(wrong_text(job.form).into());
                }
            }
            Ok(true) => {
                self.reset_wait(c);
                if job.orphaned {
                    return;
                }
                match job.form {
                    Form::Unlock => {
                        if self.win == Win::Locked {
                            self.win = Win::Open;
                            raise(c, Raised::PageShown(self.page));
                            raise(c, Raised::HubWindow(Win::Open, self.minimized));
                        }
                    }
                    Form::Disable => {
                        self.set_lock(c, false, None);
                        self.lock.message = Some("Settings lock disabled.".into());
                        self.lock.taken += 1;
                    }
                    Form::Change => match new_password_fault(
                        &job.new,
                        &job.confirm,
                        "New passwords do not match.",
                    ) {
                        Some(m) => self.lock.message = Some(m.into()),
                        None => {
                            let new = job.new.clone();
                            self.start_job(c, Form::Change, true, new, job.new, job.confirm);
                        }
                    },
                    Form::Enable => {}
                }
            }
        }
    }

    pub(super) fn lock_hashed(&mut self, c: &mut C, op: OpId, result: Result<String, ()>) {
        let Some(job) = self.lock.job.take_if(|j| j.op == op && j.hashing) else {
            return;
        };
        if job.orphaned {
            return;
        }
        match result {
            Err(()) => self.lock.message = Some("Couldn't save the password.".into()),
            Ok(hash) => {
                self.set_lock(c, true, Some(hash));
                self.lock.taken += 1;
                self.lock.message = Some(
                    if job.form == Form::Enable {
                        "Settings lock enabled. It will ask for your password next time you open Settings."
                    } else {
                        "Password updated."
                    }
                    .into(),
                );
            }
        }
    }

    /// `WorkerDied` naming the job: `Idle`, nothing counted, nothing saved.
    pub(super) fn lock_died(&mut self, c: &mut C, op: OpId) {
        if self.lock.job.take_if(|j| j.op == op).is_some() {
            log(c, "hub.lock-job");
        }
    }

    fn set_lock(&mut self, c: &mut C, on: bool, hash: Option<String>) {
        self.settings.lock_enabled = on;
        self.settings.lock_damaged = false;
        c.emit(Effect::Set("SettingsLockEnabled", on.to_string()));
        c.emit(Effect::Set(
            "SettingsLockHash",
            hash.as_deref().map_or("null".into(), json_text),
        ));
        self.settings.lock_hash = hash;
        c.emit(Effect::SaveSettings);
    }
}

fn wrong_text(form: Form) -> &'static str {
    match form {
        Form::Unlock | Form::Enable => "Incorrect password.",
        Form::Change => "Current password is incorrect.",
        Form::Disable => "Enter your current password to disable the lock.",
    }
}

fn new_password_fault(new: &str, confirm: &str, mismatch: &'static str) -> Option<&'static str> {
    if utf16_len(new) < 4 {
        Some("Use at least 4 characters.")
    } else if new != confirm {
        Some(mismatch)
    } else {
        None
    }
}

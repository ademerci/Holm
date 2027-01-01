//! The helper's phases as pure functions (`update.md` D, S6, tables T4 and T6). The program crate `holm` does
//! the file and process work each answer orders, and reports back what it found.

use crate::plan::Plan;
use crate::version::Version;

/// The helper's phase (S6).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Plan,
    WaitOld,
    Recheck,
    Backup,
    Swap,
    Verify,
    Launch,
    Watch,
    Done,
    Restore,
    Report,
}

impl Phase {
    /// The phase named as in S6 (`HOLM_UPDATE_TEST_STOP`, W3).
    pub fn from_name(name: &str) -> Option<Phase> {
        use Phase::*;
        [
            Plan, WaitOld, Recheck, Backup, Swap, Verify, Launch, Watch, Done, Restore, Report,
        ]
        .into_iter()
        .find(|p| format!("{p:?}") == name)
    }
}

/// Limits of D (table Limits).
pub const WAIT_OLD_MS: u64 = 90_000;
pub const RETRY_EVERY_MS: u64 = 250;
pub const RETRY_FOR_MS: u64 = 10_000;
pub const WATCH_MS: u64 = 5_000;
/// Room kept on the volume beyond the size of `P` (D.4, *proposal*).
pub const ROOM_EXTRA: u64 = 1024 * 1024;

/// The first sentence of row 5 (T4).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cause {
    /// D.7: `P` is not the new program after the swap.
    Changed,
    /// D.8: the new program could not be started.
    NotStarted,
    /// D.9: it ended within 5 s.
    Closed,
}

/// A failing row of T4: what to write, start and show (D.12).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Report {
    /// The row of T4.
    pub row: u8,
    /// The message (`error.txt` line 2 and the box); `None` for row 1, which writes nothing.
    pub message: Option<String>,
    /// Start `P` again if it passes [`may_start_old`] (rows 3 and 4), or the restored `P` (row 5).
    pub start_old: bool,
    /// Show the message box titled "Holm update" (rows 3 to 6).
    pub show_box: bool,
    /// Delete `T`.
    pub delete_staged: bool,
    /// Delete `B` if this run created it (row 3).
    pub delete_backup: bool,
}

/// What comes after a phase.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    Next(Phase),
    /// Go to `Restore` (D.11) with the first sentence of row 5.
    Restore(Cause),
    Report(Report),
    /// End. `delete_staged`: delete `T` first (no `go`, D.2).
    End {
        delete_staged: bool,
    },
}

fn report(row: u8, message: Option<String>, start_old: bool, delete_backup: bool) -> Step {
    Step::Report(Report {
        row,
        show_box: row >= 3,
        delete_staged: matches!(row, 2..=4),
        message,
        start_old,
        delete_backup,
    })
}

/// D.1: the plan read (`None` when refused) and the start time of process `ParentPid` (`None` when it cannot be
/// opened or read). Else T4 row 1: nothing touched, no box.
pub fn after_plan(plan: Option<&Plan>, parent_start: Option<u64>) -> Step {
    match (plan, parent_start) {
        (Some(p), Some(t)) if t == p.parent_start() => Step::Next(Phase::WaitOld),
        _ => report(1, None, false, false),
    }
}

/// D.2: after the wait of at most 90 s, did the old Holm end and is there a `go` mark?
pub fn after_wait(plan: &Plan, ended: bool, go: bool) -> Step {
    match (go, ended) {
        (false, _) => Step::End {
            delete_staged: true,
        },
        (true, false) => report(2, Some(plan.texts().not_closed.clone()), false, false),
        (true, true) => Step::Next(Phase::Recheck),
    }
}

/// What the helper found for D.3.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Found {
    /// `P`, `T` or their folder is a link.
    pub link: bool,
    pub program_sha256: [u8; 32],
    pub staged_sha256: [u8; 32],
    /// The numeric file version of `T`.
    pub staged_version: Version,
    pub backup_exists: bool,
}

/// D.3: against the plan and the helper's own version (the old program's).
pub fn recheck(plan: &Plan, own: Version, found: &Found) -> Step {
    let ok = !found.link
        && found.program_sha256 == *plan.old_sha256()
        && found.staged_sha256 == *plan.new_sha256()
        && found.staged_version == plan.version()
        && plan.version() > own
        && !found.backup_exists;
    if ok {
        Step::Next(Phase::Backup)
    } else {
        report(3, Some(plan.texts().changed.clone()), true, false)
    }
}

/// D.4: room for `B` on the volume of `P`.
pub fn room(free: u64, program_size: u64) -> bool {
    free >= program_size.saturating_add(ROOM_EXTRA)
}

/// D.4 and D.5: room, copy, flush and compare. `created`: this run created `B` ("create new" succeeded).
pub fn after_backup(plan: &Plan, room_ok: bool, copied_ok: bool, created: bool) -> Step {
    if room_ok && copied_ok {
        Step::Next(Phase::Swap)
    } else {
        report(3, Some(plan.texts().no_backup.clone()), true, created)
    }
}

/// A failed rename (D.6, D.10, D.11).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RenameError {
    /// A sharing violation or access denied: retried.
    Locked,
    Other,
}

/// D.6: retry after 250 ms while locked and 10 s have not passed.
pub fn retry(error: RenameError, elapsed_ms: u64) -> bool {
    error == RenameError::Locked && elapsed_ms + RETRY_EVERY_MS <= RETRY_FOR_MS
}

/// D.6: did the replacing rename succeed (after its retries)?
pub fn after_swap(plan: &Plan, renamed: bool) -> Step {
    if renamed {
        Step::Next(Phase::Verify)
    } else {
        report(4, Some(plan.texts().not_replaced.clone()), true, false)
    }
}

/// D.7: SHA-256 of `P` after the swap.
pub fn after_verify(plan: &Plan, program_sha256: &[u8; 32]) -> Step {
    if program_sha256 == plan.new_sha256() {
        Step::Next(Phase::Launch)
    } else {
        Step::Restore(Cause::Changed)
    }
}

/// D.8: a program that cannot be started counts as ended.
pub fn after_launch(started: bool) -> Step {
    if started {
        Step::Next(Phase::Watch)
    } else {
        Step::Restore(Cause::NotStarted)
    }
}

/// D.9: did exactly that process end within 5 s, for any reason?
pub fn after_watch(ended_within_5s: bool) -> Step {
    if ended_within_5s {
        Step::Restore(Cause::Closed)
    } else {
        Step::Next(Phase::Done)
    }
}

/// D.10: `B` is deleted (with retries); if that fails it stays. Either way the helper ends.
pub fn after_done() -> Step {
    Step::End {
        delete_staged: false,
    }
}

/// D.11: `renamed`: `B` was renamed onto `P`; `compare_ok`: `P` then has `OldSha256`.
pub fn after_restore(plan: &Plan, cause: Cause, renamed: bool, compare_ok: bool) -> Step {
    let t = plan.texts();
    let first = match cause {
        Cause::Changed => &t.changed,
        Cause::NotStarted => &t.not_started,
        Cause::Closed => &t.closed,
    };
    if !renamed {
        let path = plan.backup().to_string_lossy();
        let msg = format!("{first}{}{path}", t.available_at);
        return report(6, Some(msg), false, false);
    }
    let msg = if compare_ok {
        format!("{first}{}", t.restored)
    } else {
        first.clone()
    };
    report(5, Some(msg), compare_ok, false)
}

/// D.12: `P` may be started again only as a regular file, no link, with `OldSha256`.
pub fn may_start_old(plan: &Plan, regular_not_link: bool, program_sha256: &[u8; 32]) -> bool {
    regular_not_link && program_sha256 == plan.old_sha256()
}

/// `error.txt` (S3): line 1 the row as a digit, line 2 the message.
pub fn error_txt(row: u8, message: &str) -> String {
    format!("{row}\n{message}\n")
}

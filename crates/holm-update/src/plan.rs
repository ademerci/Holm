//! The id of one update and the plan (`update.md` S3, S5). The plan's form is private to one version.

use std::path::{Path, PathBuf};

use holm_base::json::{self, Encoder, Record, Source, Writer, kind};

use crate::version::Version;

/// `<id>`: 32 lower-case hex digits, 128 random bits (S3). The random bytes come from the job (C.3).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Id(String);

impl Id {
    pub fn from_random(bytes: [u8; 16]) -> Id {
        Id(crate::hex(&bytes))
    }
    /// Reads an id: exactly 32 lower-case hex digits.
    pub fn parse(text: &str) -> Option<Id> {
        is_id(text).then(|| Id(text.to_owned()))
    }
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// 32 lower-case hex digits (Limits).
pub fn is_id(text: &str) -> bool {
    text.len() == 32 && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// The texts of table T4, already in the user's language (S5).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HelperTexts {
    /// Row 2 (to `error.txt` only).
    pub not_closed: String,
    /// Row 3 (changed or a link) and the first sentence of row 5 after a failed verify.
    pub changed: String,
    /// Row 3 (no room, no backup).
    pub no_backup: String,
    /// Row 4.
    pub not_replaced: String,
    /// Row 5, start failed.
    pub not_started: String,
    /// Row 5, closed during the watch.
    pub closed: String,
    /// Row 5 ending, with its leading space.
    pub restored: String,
    /// Row 6 ending before the path of `B`, with its leading space.
    pub available_at: String,
}

impl HelperTexts {
    /// The English texts of T4.
    pub fn english() -> HelperTexts {
        HelperTexts {
            not_closed: "Holm did not close in time. The original app was kept.".into(),
            changed: "An update file changed unexpectedly. Nothing else will be replaced.".into(),
            no_backup: "Holm could not make a backup of the program. The original app was kept."
                .into(),
            not_replaced: "Holm could not replace the program. The original app was kept.".into(),
            not_started: "The new version could not be started.".into(),
            closed: "The new version closed during startup.".into(),
            restored: " The previous version was restored.".into(),
            available_at: " The previous version is available at: ".into(),
        }
    }
}

/// Largest plan (S5, Limits).
pub const MAX_PLAN: usize = 16 * 1024;

/// The plan (S5). Only [`Plan::new`] and [`Plan::read`] make one; both refuse paths not of the form of S3.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    id: Id,
    program: PathBuf,
    staged: PathBuf,
    backup: PathBuf,
    old_sha256: [u8; 32],
    new_sha256: [u8; 32],
    version: Version,
    parent_pid: u32,
    parent_start: u64,
    texts: HelperTexts,
}

/// `.winnotch-update-<id>.tmp` beside the program (S3).
pub fn staged_path(program: &Path, id: &Id) -> Option<PathBuf> {
    Some(
        program
            .parent()?
            .join(format!(".winnotch-update-{}.tmp", id.0)),
    )
}
/// `.winnotch-previous-<id>.exe` beside the program (S3).
pub fn backup_path(program: &Path, id: &Id) -> Option<PathBuf> {
    Some(
        program
            .parent()?
            .join(format!(".winnotch-previous-{}.exe", id.0)),
    )
}
/// `.winnotch-write-<id>`, the write probe (C.6).
pub fn probe_path(program: &Path, id: &Id) -> Option<PathBuf> {
    Some(program.parent()?.join(format!(".winnotch-write-{}", id.0)))
}
/// `.winnotch-failed-<id>.exe`, which C.6 also refuses to find.
pub fn failed_path(program: &Path, id: &Id) -> Option<PathBuf> {
    Some(
        program
            .parent()?
            .join(format!(".winnotch-failed-{}.exe", id.0)),
    )
}
/// `<temp>/Holm-update-<id>/<id>/` (S3).
pub fn download_folder(temp: &Path, id: &Id) -> PathBuf {
    temp.join(format!("Holm-update-{}", id.0)).join(&id.0)
}

fn program_ok(program: &Path) -> bool {
    program.is_absolute()
        && program.to_str().is_some()
        && program.file_name().is_some()
        && program.parent().is_some()
}

fn hex32(s: &str) -> Option<[u8; 32]> {
    if s.len() != 64 || !s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
        return None;
    }
    let mut out = [0u8; 32];
    for (i, o) in out.iter_mut().enumerate() {
        *o = u8::from_str_radix(&s[2 * i..2 * i + 2], 16).ok()?;
    }
    Some(out)
}

impl Plan {
    /// The `Stage` job's constructor (S2): `T` and `B` are made from `program` and `id`, never given.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        id: Id,
        program: &Path,
        old_sha256: [u8; 32],
        new_sha256: [u8; 32],
        version: Version,
        parent_pid: u32,
        parent_start: u64,
        texts: HelperTexts,
    ) -> Option<Plan> {
        if !program_ok(program) {
            return None;
        }
        Some(Plan {
            staged: staged_path(program, &id)?,
            backup: backup_path(program, &id)?,
            program: program.to_owned(),
            id,
            old_sha256,
            new_sha256,
            version,
            parent_pid,
            parent_start,
            texts,
        })
    }

    pub fn id(&self) -> &Id {
        &self.id
    }
    pub fn program(&self) -> &Path {
        &self.program
    }
    pub fn staged(&self) -> &Path {
        &self.staged
    }
    pub fn backup(&self) -> &Path {
        &self.backup
    }
    pub fn old_sha256(&self) -> &[u8; 32] {
        &self.old_sha256
    }
    pub fn new_sha256(&self) -> &[u8; 32] {
        &self.new_sha256
    }
    pub fn version(&self) -> Version {
        self.version
    }
    pub fn parent_pid(&self) -> u32 {
        self.parent_pid
    }
    pub fn parent_start(&self) -> u64 {
        self.parent_start
    }
    pub fn texts(&self) -> &HelperTexts {
        &self.texts
    }

    /// `plan.json` (S5), default encoder.
    pub fn to_json(&self) -> String {
        let mut w = Writer::new(Encoder::Default);
        let t = &self.texts;
        let text = |p: &Path| p.to_str().unwrap_or_default().to_owned();
        w.begin_object()
            .name("Id")
            .text(&self.id.0)
            .name("Program")
            .text(&text(&self.program))
            .name("Staged")
            .text(&text(&self.staged))
            .name("Backup")
            .text(&text(&self.backup))
            .name("OldSha256")
            .text(&crate::hex(&self.old_sha256))
            .name("NewSha256")
            .text(&crate::hex(&self.new_sha256))
            .name("Version")
            .text(&format!(
                "{}.{}.{}.{}",
                self.version.0[0], self.version.0[1], self.version.0[2], self.version.0[3]
            ))
            .name("ParentPid")
            .int(self.parent_pid as i64)
            .name("ParentStart")
            .text(&self.parent_start.to_string());
        for (name, value) in [
            ("NotClosed", &t.not_closed),
            ("Changed", &t.changed),
            ("NoBackup", &t.no_backup),
            ("NotReplaced", &t.not_replaced),
            ("NotStarted", &t.not_started),
            ("Closed", &t.closed),
            ("Restored", &t.restored),
            ("AvailableAt", &t.available_at),
        ] {
            w.name(name).text(value);
        }
        w.end_object();
        w.finish()
    }

    /// D.1: reads `plan.json` from the helper's own folder `own_folder`; `None` is T4 row 1.
    pub fn read(bytes: &[u8], own_folder: &Path) -> Option<Plan> {
        if bytes.len() > MAX_PLAN {
            return None;
        }
        let node = json::parse(bytes, Source::Network).ok()?;
        let mut r = Record::root(&node).ok()??;
        let mut text = |name: &str| r.get(name, kind::text).flatten();
        let id = Id::parse(&text("Id")?)?;
        let program = PathBuf::from(text("Program")?);
        let staged = PathBuf::from(text("Staged")?);
        let backup = PathBuf::from(text("Backup")?);
        let old_sha256 = hex32(&text("OldSha256")?)?;
        let new_sha256 = hex32(&text("NewSha256")?)?;
        let version = Version::from_tag(&text("Version")?)?;
        let parent_start: u64 = text("ParentStart")?.parse().ok()?;
        let texts = HelperTexts {
            not_closed: text("NotClosed")?,
            changed: text("Changed")?,
            no_backup: text("NoBackup")?,
            not_replaced: text("NotReplaced")?,
            not_started: text("NotStarted")?,
            closed: text("Closed")?,
            restored: text("Restored")?,
            available_at: text("AvailableAt")?,
        };
        let parent_pid = u32::try_from(r.get("ParentPid", kind::int64)?).ok()?;
        let plan = Plan::new(
            id,
            &program,
            old_sha256,
            new_sha256,
            version,
            parent_pid,
            parent_start,
            texts,
        )?;
        // Every path of the exact form of S3; the work folder is the helper's own folder.
        let own_ok = own_folder.file_name().and_then(|n| n.to_str()) == Some(plan.id.as_str());
        (plan.staged == staged && plan.backup == backup && own_ok).then_some(plan)
    }
}

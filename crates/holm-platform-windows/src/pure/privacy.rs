//! Microphone and camera in use (WIN-033 to WIN-035, C.17): the registry record, names and the merge.

use holm_base::msg::Wall;
use holm_platform::InUse;

/// One subkey under `ConsentStore\microphone` or `\webcam`.
#[derive(Clone, Debug)]
pub struct Record {
    /// The subkey name: a package family name, or under `NonPackaged` a path with `#` for `\`.
    pub key: String,
    pub non_packaged: bool,
    /// Windows file times (100 ns since 1601).
    pub start: u64,
    pub stop: u64,
}

impl Record {
    pub fn in_use(&self) -> bool {
        self.start > 0 && self.stop == 0
    }
    /// The program path of a `NonPackaged` record.
    pub fn path(&self) -> Option<String> {
        self.non_packaged.then(|| self.key.replace('#', "\\"))
    }
    /// The package name: the family name up to its `_`.
    pub fn package(&self) -> Option<&str> {
        (!self.non_packaged).then(|| self.key.split('_').next().unwrap_or(""))
    }
}

/// File time to wall milliseconds.
pub fn wall_from_filetime(ft: u64) -> Wall {
    Wall((ft / 10_000) as i64 - 11_644_473_600_000)
}

const KNOWN: &[(&[&str], &str)] = &[
    (&["chrome"], "Chrome"),
    (&["msedge"], "Edge"),
    (&["firefox"], "Firefox"),
    (&["brave"], "Brave"),
    (&["opera"], "Opera"),
    (&["librewolf"], "LibreWolf"),
    (&["discord"], "Discord"),
    (&["teams", "ms-teams", "msteams", "microsoftteams"], "Teams"),
    (&["zoom"], "Zoom"),
    (&["slack"], "Slack"),
    (&["telegram"], "Telegram"),
    (&["signal"], "Signal"),
    (&["skype"], "Skype"),
    (&["whatsapp", "whatsappdesktop"], "WhatsApp"),
    (&["obs64", "obs32"], "OBS Studio"),
    (&["resolve"], "DaVinci Resolve"),
    (&["ciscocollabhost", "webexmta"], "Webex"),
    (&["windowscamera"], "Camera"),
    (&["windowssoundrecorder"], "Sound Recorder"),
];

fn known(word: &str) -> Option<&'static str> {
    KNOWN
        .iter()
        .find(|(ws, _)| ws.iter().any(|w| w.eq_ignore_ascii_case(word)))
        .map(|(_, n)| *n)
}

/// The shown name of a program: known name, else the file description up to 30 characters, else the file name.
pub fn program_label(program: &str, description: Option<&str>) -> String {
    if let Some(k) = known(program) {
        return k.to_string();
    }
    match description.map(str::trim) {
        Some(d) if !d.is_empty() && d.chars().count() <= 30 => d.to_string(),
        _ => program.to_string(),
    }
}

/// The shown name of a package: the known name of its last dotted part, else that part with a blank before each inner capital.
pub fn package_label(package: &str) -> String {
    let last = package.rsplit('.').next().unwrap_or(package);
    if let Some(k) = known(last) {
        return k.to_string();
    }
    let mut out = String::new();
    for (i, c) in last.chars().enumerate() {
        if i > 0 && c.is_uppercase() {
            out.push(' ');
        }
        out.push(c);
    }
    out
}

pub const PACKAGE_MAX_AGE_MS: i64 = 12 * 3600 * 1000;

/// Keeps the records that still count. `started` answers the creation time of a running process with that path.
pub fn live_records(
    records: &[Record],
    now: Wall,
    started: impl Fn(&str) -> Option<Wall>,
) -> Vec<&Record> {
    records
        .iter()
        .filter(|r| r.in_use())
        .filter(|r| {
            let since = wall_from_filetime(r.start);
            match r.path() {
                None => now.0 - since.0 <= PACKAGE_MAX_AGE_MS,
                Some(p) => started(&p).is_some_and(|t| t <= since),
            }
        })
        .collect()
}

/// One entry per `key`, with the earliest "since"; an entry still listed keeps its "since" from `last`.
pub fn merge(new: Vec<InUse>, last: &[InUse]) -> Vec<InUse> {
    let mut out: Vec<InUse> = Vec::new();
    for mut e in new {
        if let Some(prev) = last.iter().find(|l| l.key == e.key && l.name == e.name) {
            e.since = e.since.min(prev.since);
        }
        match out.iter_mut().find(|o| o.key == e.key && o.name == e.name) {
            Some(o) => o.since = o.since.min(e.since),
            None => out.push(e),
        }
    }
    out
}

/// The 5 s check runs only while anything is in use.
pub fn needs_timer(records: &[Record]) -> bool {
    records.iter().any(Record::in_use)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ft(wall_ms: i64) -> u64 {
        ((wall_ms + 11_644_473_600_000) * 10_000) as u64
    }

    #[test]
    fn recorded_tree() {
        let now = Wall(1_800_000_000_000);
        let recs = vec![
            Record {
                key: "C:#Program Files#Zoom#zoom.exe".into(),
                non_packaged: true,
                start: ft(now.0 - 1000),
                stop: 0,
            },
            Record {
                key: "C:#x#crashed.exe".into(),
                non_packaged: true,
                start: ft(now.0 - 1000),
                stop: 0,
            },
            Record {
                key: "Microsoft.WindowsCamera_8wekyb3d8bbwe".into(),
                non_packaged: false,
                start: ft(now.0 - 60_000),
                stop: 0,
            },
            Record {
                key: "Old.App_x".into(),
                non_packaged: false,
                start: ft(now.0 - PACKAGE_MAX_AGE_MS - 1),
                stop: 0,
            },
            Record {
                key: "Done.App_x".into(),
                non_packaged: false,
                start: ft(now.0 - 10),
                stop: ft(now.0),
            },
        ];
        let live = live_records(&recs, now, |p| {
            (p == "C:\\Program Files\\Zoom\\zoom.exe").then_some(Wall(now.0 - 5000))
        });
        let keys: Vec<_> = live.iter().map(|r| r.key.as_str()).collect();
        assert_eq!(
            keys,
            [
                "C:#Program Files#Zoom#zoom.exe",
                "Microsoft.WindowsCamera_8wekyb3d8bbwe"
            ]
        );
        assert_eq!(live[1].package(), Some("Microsoft.WindowsCamera"));
        assert_eq!(package_label("Microsoft.WindowsCamera"), "Camera");
        assert_eq!(
            package_label("Contoso.VideoRecorderPro"),
            "Video Recorder Pro"
        );
        assert!(needs_timer(&recs));
        assert!(!needs_timer(&recs[4..]));
        assert_eq!(wall_from_filetime(ft(now.0)), now);
    }

    #[test]
    fn labels() {
        assert_eq!(program_label("MS-Teams", None), "Teams");
        assert_eq!(program_label("foo", Some("Foo Recorder")), "Foo Recorder");
        assert_eq!(
            program_label("foo", Some("A description that is much longer than thirty")),
            "foo"
        );
    }

    #[test]
    fn same_program_twice_is_one_entry_with_the_earlier_since() {
        let e = |s| InUse {
            name: "Zoom".into(),
            key: "zoom".into(),
            since: Wall(s),
        };
        let m = merge(vec![e(20), e(10)], &[]);
        assert_eq!(m, vec![e(10)]);
        assert_eq!(merge(vec![e(30)], &m), vec![e(10)]);
    }
}

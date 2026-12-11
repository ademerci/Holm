use std::collections::BTreeMap;

/// One audio session as reported by the OS (an app may have several).
#[derive(Debug, Clone, PartialEq)]
pub struct AudioSessionInfo {
    pub process_id: i32,
    pub exe_path: String,
    pub name: String,
    pub state: i32,
    pub volume: f32,
    pub muted: bool,
    pub is_system_sounds: bool,
}

impl AudioSessionInfo {
    pub const INACTIVE: i32 = 0;
    pub const ACTIVE: i32 = 1;
    pub const EXPIRED: i32 = 2;
}

/// An app in the mixer: all its sessions under one slider.
#[derive(Debug, Clone, PartialEq)]
pub struct AppVolume {
    pub key: String,
    pub name: String,
    pub exe_path: String,
    pub volume: f32,
    pub muted: bool,
    pub playing: bool,
    pub sessions: Vec<usize>,
}

/// Turns OS audio sessions into mixer rows.
pub struct AppVolumeList;

impl AppVolumeList {
    pub const MAX_ROWS: usize = 6;

    /// One row per app (grouped case-insensitively by `key_of`), playing apps first,
    /// then alphabetical by name; system sounds, expired sessions, pid 0, and `own_process_id`
    /// are excluded, and the result is capped at `MAX_ROWS` (6).
    pub fn build(sessions: &[AudioSessionInfo], own_process_id: i32) -> Vec<AppVolume> {
        let mut groups: BTreeMap<String, Vec<(usize, &AudioSessionInfo)>> = BTreeMap::new();
        for (index, session) in sessions.iter().enumerate() {
            if session.is_system_sounds
                || session.state == AudioSessionInfo::EXPIRED
                || session.process_id == 0
                || session.process_id == own_process_id
            {
                continue;
            }
            let key = Self::key_of(session);
            groups.entry(key).or_default().push((index, session));
        }

        let mut rows: Vec<AppVolume> = groups
            .into_iter()
            .map(|(key, all)| {
                let first = all[0].1;
                let name = all
                    .iter()
                    .find_map(|(_, s)| {
                        let t = s.name.trim();
                        if t.is_empty() { None } else { Some(t.to_string()) }
                    })
                    .unwrap_or_else(|| Self::program_name(&first.exe_path));
                let volume = all
                    .iter()
                    .map(|(_, s)| s.volume)
                    .fold(f32::NEG_INFINITY, f32::max);
                let muted = all.iter().all(|(_, s)| s.muted);
                let playing = all.iter().any(|(_, s)| s.state == AudioSessionInfo::ACTIVE);
                let session_indices = all.into_iter().map(|(i, _)| i).collect();
                AppVolume {
                    key,
                    name,
                    exe_path: first.exe_path.clone(),
                    volume,
                    muted,
                    playing,
                    sessions: session_indices,
                }
            })
            .collect();

        rows.sort_by(|a, b| {
            b.playing
                .cmp(&a.playing)
                .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
                .then_with(|| a.name.cmp(&b.name))
        });
        rows.truncate(Self::MAX_ROWS);
        rows
    }

    fn program_name(exe_path: &str) -> String {
        let file = match exe_path.rfind(['\\', '/']) {
            Some(pos) => &exe_path[pos + 1..],
            None => exe_path,
        };
        if file.len() >= 4 && file[file.len() - 4..].eq_ignore_ascii_case(".exe") {
            file[..file.len() - 4].to_string()
        } else {
            file.to_string()
        }
    }

    /// Grouping key: lowercase `exe_path`, or `"pid:<pid>"` when `exe_path` is empty.
    pub fn key_of(session: &AudioSessionInfo) -> String {
        if !session.exe_path.is_empty() {
            session.exe_path.to_lowercase()
        } else {
            format!("pid:{}", session.process_id)
        }
    }

    /// `"62 %"`, or `"Muted"`.
    pub fn describe(volume: f32, muted: bool) -> String {
        if muted {
            "Muted".to_string()
        } else {
            format!("{} %", (volume * 100.0).round() as i32)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sess(
        pid: i32,
        exe: &str,
        name: &str,
        state: i32,
        vol: f32,
        muted: bool,
        sys: bool,
    ) -> AudioSessionInfo {
        AudioSessionInfo {
            process_id: pid,
            exe_path: exe.to_string(),
            name: name.to_string(),
            state,
            volume: vol,
            muted,
            is_system_sounds: sys,
        }
    }

    #[test]
    fn groups_sorts_and_describes_sessions() {
        let sessions = vec![
            sess(10, r"C:\Apps\Chrome.exe", "", AudioSessionInfo::INACTIVE, 0.4, true, false),
            sess(11, r"c:\apps\chrome.exe", "Google Chrome", AudioSessionInfo::ACTIVE, 0.8, false, false),
            sess(20, "/usr/bin/spotify", "Spotify", AudioSessionInfo::ACTIVE, 0.62, false, false),
            sess(30, r"C:\Apps\Discord.exe", "", AudioSessionInfo::INACTIVE, 0.5, true, false),
            sess(1, "", "System", AudioSessionInfo::ACTIVE, 1.0, false, true),
            sess(0, r"C:\Apps\Idle.exe", "Idle", AudioSessionInfo::ACTIVE, 1.0, false, false),
            sess(40, r"C:\Apps\Zoom.exe", "Zoom", AudioSessionInfo::EXPIRED, 1.0, false, false),
            sess(99, r"C:\Apps\Holm.exe", "Holm", AudioSessionInfo::ACTIVE, 1.0, false, false),
        ];
        let rows = AppVolumeList::build(&sessions, 99);
        assert_eq!(rows.len(), 3);
        // Playing apps first, alphabetical: Google Chrome, Spotify, then inactive Discord
        assert_eq!(rows[0].name, "Google Chrome");
        assert!(rows[0].playing);
        assert!(!rows[0].muted);
        assert!((rows[0].volume - 0.8).abs() < 1e-6);
        assert_eq!(rows[0].sessions, vec![0, 1]);

        assert_eq!(rows[1].name, "Spotify");
        assert_eq!(rows[2].name, "Discord");
        assert!(!rows[2].playing);
        assert!(rows[2].muted);

        assert_eq!(AppVolumeList::describe(0.62, false), "62 %");
        assert_eq!(AppVolumeList::describe(0.5, true), "Muted");
    }

    #[test]
    fn empty_exe_uses_pid_and_caps_at_six_rows() {
        let mut sessions = Vec::new();
        for i in 1..=10 {
            sessions.push(sess(i, "", &format!("App {i:02}"), AudioSessionInfo::ACTIVE, 0.5, false, false));
        }
        let rows = AppVolumeList::build(&sessions, 999);
        assert_eq!(rows.len(), AppVolumeList::MAX_ROWS);
        assert_eq!(rows[0].key, "pid:1");
    }
}

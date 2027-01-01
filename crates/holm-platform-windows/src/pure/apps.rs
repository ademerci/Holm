//! Mixer rows (WIN-019, C.6): Core Audio sessions to `AppRow`s.

use holm_platform::AppRow;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SessionState {
    Inactive,
    Active,
    Expired,
}

/// One audio session as Core Audio gives it.
#[derive(Clone, Debug)]
pub struct RawSession {
    /// The process image path, or `pid:<id>` without a known file.
    pub app: String,
    pub pid: u32,
    pub display_name: String,
    pub file_description: Option<String>,
    pub level: f32,
    pub muted: bool,
    pub state: SessionState,
    pub system_sounds: bool,
}

fn name_of(s: &RawSession) -> String {
    let d = s.display_name.trim();
    if !d.is_empty() && !d.starts_with('@') {
        return d.to_string();
    }
    if let Some(f) = s
        .file_description
        .as_deref()
        .map(str::trim)
        .filter(|f| !f.is_empty())
    {
        return f.to_string();
    }
    let file = s.app.rsplit(['\\', '/']).next().unwrap_or(&s.app);
    super::front::program_name(file)
}

/// Grouped by `app`, loudest level, muted only if all are; at most 6, playing first, then by name.
pub fn rows(sessions: &[RawSession], own_pid: u32) -> Vec<AppRow> {
    let mut rows: Vec<AppRow> = Vec::new();
    for s in sessions {
        if s.system_sounds || s.state == SessionState::Expired || s.pid == own_pid {
            continue;
        }
        let playing = s.state == SessionState::Active;
        match rows.iter_mut().find(|r| r.app == s.app) {
            Some(r) => {
                r.level = r.level.max(s.level);
                r.muted &= s.muted;
                r.playing |= playing;
            }
            None => rows.push(AppRow {
                app: s.app.clone(),
                name: name_of(s),
                level: s.level,
                muted: s.muted,
                playing,
                icon: None,
            }),
        }
    }
    rows.sort_by(|a, b| {
        b.playing
            .cmp(&a.playing)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    rows.truncate(6);
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(app: &str, pid: u32, level: f32, muted: bool, state: SessionState) -> RawSession {
        RawSession {
            app: app.into(),
            pid,
            display_name: String::new(),
            file_description: None,
            level,
            muted,
            state,
            system_sounds: false,
        }
    }

    #[test]
    fn three_sessions_of_one_program_are_one_row() {
        let list = [
            s("C:\\b\\chrome.exe", 1, 0.2, true, SessionState::Inactive),
            s("C:\\b\\chrome.exe", 2, 0.8, false, SessionState::Active),
            s("C:\\b\\chrome.exe", 3, 0.5, true, SessionState::Inactive),
        ];
        let r = rows(&list, 99);
        assert_eq!(r.len(), 1);
        assert_eq!(
            (r[0].name.as_str(), r[0].level, r[0].muted, r[0].playing),
            ("chrome", 0.8, false, true)
        );
    }

    #[test]
    fn left_out_names_and_order() {
        let mut sys = s("x", 5, 1.0, false, SessionState::Active);
        sys.system_sounds = true;
        let mut named = s("C:\\z\\zed.exe", 6, 0.1, false, SessionState::Inactive);
        named.display_name = "@%SystemRoot%\\x.dll,-1".into();
        named.file_description = Some("Zed Player".into());
        let mut list = vec![
            sys,
            s("C:\\h\\holm.exe", 99, 1.0, false, SessionState::Active),
            s("C:\\e\\gone.exe", 7, 1.0, false, SessionState::Expired),
            named,
        ];
        for i in 0..8 {
            list.push(s(
                &format!("pid:{i}0"),
                100 + i,
                0.5,
                false,
                if i == 7 {
                    SessionState::Active
                } else {
                    SessionState::Inactive
                },
            ));
        }
        let r = rows(&list, 99);
        assert_eq!(r.len(), 6);
        assert_eq!(r[0].app, "pid:70");
        assert!(
            r.iter()
                .all(|x| x.app != "C:\\h\\holm.exe" && x.app != "x" && x.app != "C:\\e\\gone.exe")
        );
        let all = rows(&list[..4], 99);
        assert_eq!(all[0].name, "Zed Player");
    }
}

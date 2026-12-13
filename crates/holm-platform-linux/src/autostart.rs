//! XDG autostart (`$XDG_CONFIG_HOME/autostart/holm.desktop`).

use std::fs;
use std::path::PathBuf;

use holm_core::security::SecurityGuards;
use holm_platform::{AppCommand, AutostartPlatform};

pub struct LinuxAutostartPlatform {
    file: PathBuf,
}

impl Default for LinuxAutostartPlatform {
    fn default() -> Self {
        Self::new()
    }
}

impl LinuxAutostartPlatform {
    pub fn new() -> Self {
        Self {
            file: Self::default_file(),
        }
    }

    pub fn with_file(file: PathBuf) -> Self {
        Self { file }
    }

    fn default_file() -> PathBuf {
        let config = std::env::var_os("XDG_CONFIG_HOME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                let home = std::env::var_os("HOME")
                    .filter(|v| !v.is_empty())
                    .map(PathBuf::from)
                    .unwrap_or_else(|| PathBuf::from("."));
                home.join(".config")
            });
        config.join("autostart").join("holm.desktop")
    }

    /// The desktop entry, or `None` when [`Self::exec_line`] refuses the command.
    pub fn entry(command: &[String]) -> Option<String> {
        Some(
            [
                "[Desktop Entry]".to_string(),
                "Type=Application".to_string(),
                "Name=Holm".to_string(),
                "Comment=The notch at the top of the screen".to_string(),
                format!("Exec={}", Self::exec_line(command)?),
                "Terminal=false".to_string(),
                "NoDisplay=true".to_string(),
                "X-GNOME-Autostart-enabled=true".to_string(),
                String::new(),
            ]
            .join("\n"),
        )
    }

    /// Formats the `Exec=` line, quoting each argument and escaping `\`, `"`, `` ` ``, `$` and
    /// `%` (a field code otherwise). `None` for an argument with a line break or NUL, which
    /// could add a line to the entry.
    pub fn exec_line(command: &[String]) -> Option<String> {
        let mut quoted = Vec::with_capacity(command.len());
        for a in command {
            if a.contains(['\r', '\n', '\0']) {
                return None;
            }
            let escaped = a
                .replace('\\', "\\\\")
                .replace('"', "\\\"")
                .replace('`', "\\`")
                .replace('$', "\\$")
                .replace('%', "%%");
            quoted.push(format!("\"{escaped}\""));
        }
        Some(quoted.join(" "))
    }
}

impl AutostartPlatform for LinuxAutostartPlatform {
    fn can_change(&self) -> bool {
        true
    }

    fn is_enabled(&self) -> bool {
        let Ok(content) = fs::read_to_string(&self.file) else {
            return false;
        };
        let Some(exec) = Self::exec_line(&AppCommand::current()) else {
            return false;
        };
        content.contains(&format!("Exec={exec}\n"))
    }

    fn set(&self, enabled: bool) {
        // A link in the entry's place is neither followed nor removed.
        if SecurityGuards::is_link(&self.file) {
            return;
        }
        if !enabled {
            let _ = fs::remove_file(&self.file);
            return;
        }
        if let Some(entry) = Self::entry(&AppCommand::current()) {
            let _ = SecurityGuards::write_private_file(&self.file, entry.as_bytes());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn linux_entry_is_written_recognised_and_removed() {
        let dir = TempDir::new().unwrap();
        let file = dir.path().join("autostart").join("holm.desktop");
        let autostart = LinuxAutostartPlatform::with_file(file);
        assert!(autostart.can_change());
        assert!(!autostart.is_enabled());
        autostart.set(true);
        assert!(autostart.is_enabled());
        autostart.set(false);
        assert!(!autostart.is_enabled());
        autostart.set(false);
    }

    #[test]
    fn linux_exec_line_quotes_and_escapes_each_argument() {
        let args = vec!["/opt/my apps/Holm".to_string(), "a\"b$c".to_string()];
        assert_eq!(
            LinuxAutostartPlatform::exec_line(&args).as_deref(),
            Some("\"/opt/my apps/Holm\" \"a\\\"b\\$c\"")
        );
    }

    #[test]
    fn linux_exec_line_escapes_percent_codes_and_rejects_newlines() {
        let exec = |args: &[&str]| {
            LinuxAutostartPlatform::exec_line(&args.iter().map(|a| a.to_string()).collect::<Vec<_>>())
        };
        assert_eq!(
            exec(&["/opt/100% safe/Holm", "--tag=%u"]).as_deref(),
            Some("\"/opt/100%% safe/Holm\" \"--tag=%%u\"")
        );
        assert_eq!(exec(&["/opt/Holm\nExec=evil"]), None);
        assert_eq!(exec(&["/opt/Holm\rExec=evil"]), None);
        assert_eq!(exec(&["/opt/Holm\0"]), None);
        assert_eq!(LinuxAutostartPlatform::entry(&["/opt/Holm\nExec=evil".to_string()]), None);
    }

    #[test]
    fn linux_entry_behind_a_link_is_left_alone() {
        let dir = TempDir::new().unwrap();
        let outside = dir.path().join("outside.txt");
        fs::write(&outside, "keep").unwrap();
        let file = dir.path().join("autostart").join("holm.desktop");
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::os::unix::fs::symlink(&outside, &file).unwrap();

        let autostart = LinuxAutostartPlatform::with_file(file.clone());
        autostart.set(true);
        assert_eq!(fs::read_to_string(&outside).unwrap(), "keep");
        autostart.set(false);
        assert!(fs::symlink_metadata(&file).is_ok(), "the link itself stays");
        assert_eq!(fs::read_to_string(&outside).unwrap(), "keep");
    }
}

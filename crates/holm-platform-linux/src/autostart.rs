//! XDG autostart (`$XDG_CONFIG_HOME/autostart/holm.desktop`).

use std::fs;
use std::path::PathBuf;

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

    pub fn entry(command: &[String]) -> String {
        [
            "[Desktop Entry]".to_string(),
            "Type=Application".to_string(),
            "Name=Holm".to_string(),
            "Comment=The notch at the top of the screen".to_string(),
            format!("Exec={}", Self::exec_line(command)),
            "Terminal=false".to_string(),
            "NoDisplay=true".to_string(),
            "X-GNOME-Autostart-enabled=true".to_string(),
            String::new(),
        ]
        .join("\n")
    }

    /// Formats the `Exec=` line, quoting each argument and escaping `\`, `"`, `` ` ``, `$`.
    pub fn exec_line(command: &[String]) -> String {
        command
            .iter()
            .map(|a| {
                let escaped = a
                    .replace('\\', "\\\\")
                    .replace('"', "\\\"")
                    .replace('`', "\\`")
                    .replace('$', "\\$");
                format!("\"{escaped}\"")
            })
            .collect::<Vec<_>>()
            .join(" ")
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
        let expected = format!("Exec={}\n", Self::exec_line(&AppCommand::current()));
        content.contains(&expected)
    }

    fn set(&self, enabled: bool) {
        if !enabled {
            let _ = fs::remove_file(&self.file);
            return;
        }
        if let Some(parent) = self.file.parent()
            && !parent.as_os_str().is_empty()
        {
            let _ = fs::create_dir_all(parent);
        }
        let _ = fs::write(&self.file, Self::entry(&AppCommand::current()));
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
            LinuxAutostartPlatform::exec_line(&args),
            "\"/opt/my apps/Holm\" \"a\\\"b\\$c\""
        );
    }
}

//! Start at sign-in (F.1, `formats-files.md` 11.3): where the file lives, its text and when the switch counts as on.

use std::path::{Path, PathBuf};

/// One argument in double quotes; `None` for CR, LF or NUL (nothing is written then).
fn quote(arg: &str) -> Option<String> {
    if arg.contains(['\r', '\n', '\0']) {
        return None;
    }
    let mut s = arg.to_string();
    for (from, to) in [
        ("\\", "\\\\"),
        ("\"", "\\\""),
        ("`", "\\`"),
        ("$", "\\$"),
        ("%", "%%"),
    ] {
        s = s.replace(from, to);
    }
    Some(format!("\"{s}\""))
}

/// `<command>`: each argument quoted, joined by one blank. Non-UTF-8 arguments are refused by the caller.
pub fn command(args: &[&str]) -> Option<String> {
    let parts: Option<Vec<String>> = args.iter().map(|a| quote(a)).collect();
    parts.map(|p| p.join(" "))
}

/// The whole file text, each line ending in LF.
pub fn entry(command: &str) -> String {
    format!(
        "[Desktop Entry]\nType=Application\nName=Holm\nComment=The notch at the top of the screen\nExec={command}\n\
         Terminal=false\nNoDisplay=true\nX-GNOME-Autostart-enabled=true\n"
    )
}

/// On when the file holds `Exec=<command>` followed by LF.
pub fn is_on(text: &str, command: &str) -> bool {
    text.contains(&format!("Exec={command}\n"))
}

/// `$XDG_CONFIG_HOME/autostart/holm.desktop` when that value is absolute, else `~/.config/autostart/holm.desktop`.
pub fn file(config_home: Option<&str>, home: &Path) -> PathBuf {
    let base = match config_home {
        Some(p) if p.starts_with('/') => PathBuf::from(p),
        _ => home.join(".config"),
    };
    base.join("autostart").join("holm.desktop")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn d1_exec_lines() {
        let c = command(&["/opt/Holm/Holm"]).unwrap();
        assert_eq!(format!("Exec={c}"), "Exec=\"/opt/Holm/Holm\"");
        let c = command(&["/home/a b/50%$x\""]).unwrap();
        assert_eq!(format!("Exec={c}"), "Exec=\"/home/a b/50%%\\$x\\\"\"");
        assert_eq!(command(&["/a\nb"]), None);
        assert_eq!(command(&["/a\rb"]), None);
        assert_eq!(command(&["/a\0b"]), None);
        assert_eq!(command(&["/a\\b`"]).unwrap(), "\"/a\\\\b\\`\"");
        assert_eq!(command(&["/d", "/p"]).unwrap(), "\"/d\" \"/p\"");
    }

    #[test]
    fn entry_text_and_on_check() {
        let c = command(&["/opt/Holm/Holm"]).unwrap();
        let t = entry(&c);
        assert!(
            t.starts_with("[Desktop Entry]\n") && t.ends_with("X-GNOME-Autostart-enabled=true\n")
        );
        assert!(is_on(&t, &c));
        assert!(!is_on(&t, &command(&["/opt/Holm/Other"]).unwrap()));
        assert!(!is_on(&format!("Exec={c}"), &c), "needs the LF");
    }

    #[test]
    fn file_place() {
        let home = Path::new("/home/a");
        let want = Path::new("/x/autostart/holm.desktop");
        assert_eq!(file(Some("/x"), home), want);
        assert_eq!(
            file(Some("rel"), home),
            home.join(".config/autostart/holm.desktop")
        );
        assert_eq!(
            file(Some(""), home),
            home.join(".config/autostart/holm.desktop")
        );
        assert_eq!(
            file(None, home),
            home.join(".config/autostart/holm.desktop")
        );
    }
}

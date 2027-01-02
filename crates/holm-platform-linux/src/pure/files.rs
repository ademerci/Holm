//! File and name rules: sticks (F.2, F.3), app ids (`storage.md` S11, N.2, N.4), icon names (N.5), the text file (C.3).

use std::path::Path;

/// Decodes a `/proc/self/mounts` field: `\040`, `\011`, `\012`, `\134` and every other octal escape (F.2).
pub fn mount_field(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let oct = b
            .get(i + 1..i + 4)
            .filter(|o| o.iter().all(|c| (b'0'..=b'7').contains(c)));
        match (b[i], oct) {
            (b'\\', Some(o)) => {
                let v = (o[0] - b'0') as u32 * 64 + (o[1] - b'0') as u32 * 8 + (o[2] - b'0') as u32;
                out.push(v as u8);
                i += 4;
            }
            (c, _) => {
                out.push(c);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// The sticks of a mount list (F.2): `(source, folder)` of every line whose folder lies directly inside one of the user
/// folders and whose source starts with `/dev/`.
pub fn stick_mounts(mounts: &str, user_folders: &[&str]) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    for l in mounts.lines() {
        let mut f = l.split(' ');
        let (Some(src), Some(dir)) = (f.next(), f.next()) else {
            continue;
        };
        let (src, dir) = (mount_field(src), mount_field(dir));
        let parent = Path::new(&dir)
            .parent()
            .and_then(|p| p.to_str())
            .unwrap_or("");
        if src.starts_with("/dev/")
            && user_folders.contains(&parent)
            && !out.iter().any(|(_, d)| *d == dir)
        {
            out.push((src, dir));
        }
    }
    out
}

/// Path rule of F.3: absolute, no control character.
pub fn eject_path_ok(p: &str) -> bool {
    p.starts_with('/') && !p.chars().any(char::is_control)
}

/// Device rule of F.3: starts with `/dev/`, no `..`, no blank.
pub fn device_ok(d: &str) -> bool {
    d.starts_with("/dev/") && !d.contains("..") && !d.chars().any(char::is_whitespace)
}

/// How one eject tool ended (F.3).
pub enum ToolEnd<'a> {
    NotFound,
    NotStarted,
    TimedOut,
    Exit { stderr: &'a str },
}

/// The reason text of a failed tool (F.3).
pub fn eject_reason(tool: &str, end: ToolEnd) -> String {
    match end {
        ToolEnd::NotFound => format!("{tool} isn't installed"),
        ToolEnd::NotStarted => format!("Couldn't start {tool}"),
        ToolEnd::TimedOut => format!("{tool} timed out"),
        ToolEnd::Exit { stderr } => {
            if stderr.contains("target is busy")
                || stderr.contains("org.freedesktop.UDisks2.Error.DeviceBusy")
            {
                "An app still uses it".into()
            } else {
                stderr
                    .lines()
                    .map(str::trim)
                    .find(|l| !l.is_empty())
                    .unwrap_or("It didn't let go")
                    .to_string()
            }
        }
    }
}

/// `power-off` failing after `unmount` (F.3).
pub fn power_off_reason(text: &str) -> String {
    format!("The drive was unmounted. Power off failed. {text}")
}

/// The Linux app id of `storage.md` S11: `[A-Za-z0-9][A-Za-z0-9._@-]{0,127}`, without `..`.
pub fn app_id_ok(id: &str) -> bool {
    let b = id.as_bytes();
    (1..=128).contains(&b.len())
        && b[0].is_ascii_alphanumeric()
        && b.iter()
            .all(|c| c.is_ascii_alphanumeric() || b"._@-".contains(c))
        && !id.contains("..")
}

/// The app id of a notification (N.2): the `desktop-entry` hint if it passes, else the app name if usable, else dropped.
pub fn notification_app_id(desktop_entry: Option<&str>, app_name: &str) -> Option<String> {
    if let Some(d) = desktop_entry.filter(|d| app_id_ok(d)) {
        return Some(d.to_string());
    }
    let bad = app_name.is_empty()
        || app_name.chars().count() > 256
        || app_name.starts_with('-')
        || app_name.contains("..")
        || app_name
            .chars()
            .any(|c| matches!(c, '/' | '\\' | '=') || c.is_control());
    (!bad).then(|| app_name.to_string())
}

/// Bounded badge state of N.4.
#[derive(Default)]
pub struct Badges {
    counts: Vec<(String, u32)>,
}

impl Badges {
    /// One `LauncherEntry.Update`; answers `Badge(app_id, count)` or none when refused.
    pub fn update(
        &mut self,
        app_uri: &str,
        count: Option<i64>,
        visible: Option<bool>,
    ) -> Option<(String, u32)> {
        let id = app_uri.strip_prefix("application://").unwrap_or(app_uri);
        let id = id.strip_suffix(".desktop").unwrap_or(id);
        if !app_id_ok(id) {
            return None;
        }
        let pos = self.counts.iter().position(|(a, _)| a == id);
        if pos.is_none() && self.counts.len() >= 256 {
            return None;
        }
        let last = pos.map(|p| self.counts[p].1).unwrap_or(0);
        let raw = count.map(|c| c.clamp(0, 9999) as u32).unwrap_or(last);
        let shown = if visible.unwrap_or(raw > 0) { raw } else { 0 };
        match pos {
            Some(p) => self.counts[p].1 = raw,
            None => self.counts.push((id.to_string(), raw)),
        }
        Some((id.to_string(), shown))
    }
    pub fn clear(&mut self) {
        self.counts.clear();
    }
}

/// Icon names with `/`, `\`, NUL or `..` are refused (N.5).
pub fn icon_name_ok(name: &str) -> bool {
    !name.is_empty() && !name.contains(['/', '\\', '\0']) && !name.contains("..")
}

/// The picture file of a notification's `app_icon` (N.5): `file://` without host, query or fragment, or a plain absolute
/// path; else none (then it is an icon name).
pub fn icon_file(app_icon: &str) -> Option<String> {
    if let Some(rest) = app_icon.strip_prefix("file://") {
        if !rest.starts_with('/') || rest.contains(['?', '#']) {
            return None;
        }
        let bytes = super::media::percent_decode(rest)?;
        return String::from_utf8(bytes).ok().filter(|s| !s.contains('\0'));
    }
    (app_icon.starts_with('/') && !app_icon.contains('\0')).then(|| app_icon.to_string())
}

/// The hicolor search order of N.5 below one icon root: sizes 48, 64, 32, 128, 256, 96, 24, PNG only.
pub fn hicolor_candidates(root: &Path, name: &str) -> Vec<std::path::PathBuf> {
    [48, 64, 32, 128, 256, 96, 24]
        .iter()
        .map(|s| {
            root.join("hicolor")
                .join(format!("{s}x{s}"))
                .join("apps")
                .join(format!("{name}.png"))
        })
        .collect()
}

/// The `Icon=` line of a desktop file (N.5); at most 64 KiB is read by the caller.
pub fn desktop_icon(text: &str) -> Option<&str> {
    let mut in_entry = false;
    for l in text.lines() {
        let l = l.trim();
        if l.starts_with('[') {
            in_entry = l == "[Desktop Entry]";
        } else if in_entry && let Some(v) = l.strip_prefix("Icon=") {
            return Some(v.trim());
        }
    }
    None
}

/// The `tesseract` file rule of C.3 on the text alone: absolute, no control character, at most 4096 characters.
pub fn text_file_ok(p: &str) -> bool {
    p.starts_with('/') && p.chars().count() <= 4096 && !p.chars().any(char::is_control)
}

/// Lines of `tesseract` output: trimmed, empty ones dropped (C.3).
pub fn text_lines(out: &str) -> Vec<String> {
    out.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(String::from)
        .collect()
}

/// F.4: on Linux `ms-settings:` is refused too (before the common check of `storage.md` S11).
pub fn linux_refuses(target: &str) -> bool {
    target
        .get(..12)
        .is_some_and(|s| s.eq_ignore_ascii_case("ms-settings:"))
}

/// One `Notify` call (N.2) as the core's toast; `None` drops it. Lengths are in characters: app name at most 256,
/// title and text at most 4096 each, `app_icon` at most 4096 (kept by the caller for N.5).
pub fn notify_toast(
    app_name: &str,
    replaces_id: u32,
    app_icon: &str,
    summary: &str,
    body: &str,
    desktop_entry: Option<&str>,
    ticks: i64,
) -> Option<holm_platform::SystemToast> {
    let n = |s: &str| s.chars().count();
    if n(app_name) > 256 || n(summary) > 4096 || n(body) > 4096 || n(app_icon) > 4096 {
        return None;
    }
    let app_id = notification_app_id(desktop_entry, app_name)?;
    let lines = std::iter::once(summary.to_string())
        .chain(body.split('\n').map(String::from))
        .collect();
    Some(holm_platform::SystemToast {
        id: replaces_id,
        app_id,
        app_name: app_name.to_string(),
        lines,
        ticks,
    })
}

/// K.9, K.11: the paths of a `text/uri-list` (or portal answer): `file://` without host, decoded, absolute, without NUL;
/// comment lines and anything else are left out.
pub fn uri_paths(list: &[u8]) -> Vec<std::path::PathBuf> {
    String::from_utf8_lossy(list)
        .split(['\r', '\n'])
        .filter(|l| !l.starts_with('#'))
        .filter_map(|l| match super::media::cover_address(l.trim()) {
            super::media::CoverAddress::File(p) => Some(p),
            _ => None,
        })
        .collect()
}

/// K.10: a path as a `file://` address, every byte outside the unreserved set and `/` as `%XX`.
pub fn path_uri(path: &str) -> String {
    let mut s = String::from("file://");
    for b in path.bytes() {
        if b.is_ascii_alphanumeric() || b"-._~/".contains(&b) {
            s.push(b as char);
        } else {
            s.push_str(&format!("%{b:02X}"));
        }
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lnx_023_notify_fields() {
        let t = notify_toast("Mail", 7, "", "Hi", "a\nb", Some("org.x.Mail"), 5).unwrap();
        assert_eq!(
            (t.id, t.app_id.as_str(), t.app_name.as_str()),
            (7, "org.x.Mail", "Mail")
        );
        assert_eq!(t.lines, ["Hi", "a", "b"]);
        // a bad hint falls back to the app name; embedded text stays one field
        let t = notify_toast("Chat", 0, "", "x: y", "", Some("../evil"), 0).unwrap();
        assert_eq!((t.app_id.as_str(), t.lines.len()), ("Chat", 2));
        assert!(notify_toast("-x", 0, "", "", "", None, 0).is_none());
        assert!(notify_toast("a/b", 0, "", "", "", None, 0).is_none());
        assert!(notify_toast("", 0, "", "", "", None, 0).is_none());
        assert!(notify_toast("A", 0, "", &"t".repeat(4097), "", None, 0).is_none());
        assert!(notify_toast(&"a".repeat(257), 0, "", "", "", Some("ok"), 0).is_none());
        assert!(notify_toast("A", 0, &"i".repeat(4097), "", "", None, 0).is_none());
        assert!(notify_toast("A", 0, "", &"t".repeat(4096), "", None, 0).is_some());
    }

    #[test]
    fn mount_list_and_escapes() {
        assert_eq!(
            mount_field(r"/run/media/u/My\040Stick"),
            "/run/media/u/My Stick"
        );
        assert_eq!(mount_field(r"a\134b\011c\012\101"), "a\\b\tc\nA");
        assert_eq!(mount_field(r"x\9y"), r"x\9y");
        let m = "/dev/sdb1 /run/media/u/My\\040Stick vfat rw 0 0\n\
                 tmpfs /run/media/u/t tmpfs rw 0 0\n\
                 /dev/sdc1 /media/u/a/b ext4 rw 0 0\n\
                 /dev/sdb1 /run/media/u/My\\040Stick vfat rw 0 0\n\
                 /dev/sdd1 /media/u/B ext4 rw 0 0\n";
        assert_eq!(
            stick_mounts(m, &["/run/media/u", "/media/u"]),
            vec![
                ("/dev/sdb1".into(), "/run/media/u/My Stick".into()),
                ("/dev/sdd1".into(), "/media/u/B".into())
            ]
        );
    }

    #[test]
    fn eject_texts_and_rules() {
        assert!(eject_path_ok("/media/u/x") && !eject_path_ok("media") && !eject_path_ok("/a\nb"));
        assert!(
            device_ok("/dev/sdb1")
                && !device_ok("/dev/../etc")
                && !device_ok("/dev/a b")
                && !device_ok("/etc/x")
        );
        // Busy is recognised in the C locale text whatever the system language was.
        assert_eq!(
            eject_reason(
                "udisksctl",
                ToolEnd::Exit {
                    stderr: "umount: /x: target is busy."
                }
            ),
            "An app still uses it"
        );
        assert_eq!(
            eject_reason(
                "udisksctl",
                ToolEnd::Exit {
                    stderr: "Error: GDBus.Error:org.freedesktop.UDisks2.Error.DeviceBusy: x"
                }
            ),
            "An app still uses it"
        );
        assert_eq!(
            eject_reason(
                "udisksctl",
                ToolEnd::Exit {
                    stderr: "\n  oops \nmore"
                }
            ),
            "oops"
        );
        assert_eq!(
            eject_reason("udisksctl", ToolEnd::Exit { stderr: "" }),
            "It didn't let go"
        );
        assert_eq!(
            eject_reason("gio", ToolEnd::NotFound),
            "gio isn't installed"
        );
        assert_eq!(
            eject_reason("gio", ToolEnd::NotStarted),
            "Couldn't start gio"
        );
        assert_eq!(
            eject_reason("udisksctl", ToolEnd::TimedOut),
            "udisksctl timed out"
        );
        assert_eq!(
            power_off_reason("x"),
            "The drive was unmounted. Power off failed. x"
        );
    }

    #[test]
    fn app_ids_and_notifications() {
        assert!(
            app_id_ok("org.gnome.Nautilus")
                && app_id_ok("a@b-c.d")
                && app_id_ok("a_b")
                && !app_id_ok("a b")
        );
        assert!(
            !app_id_ok("-x")
                && !app_id_ok("a..b")
                && !app_id_ok("a/b")
                && !app_id_ok(&"a".repeat(129))
        );
        assert_eq!(
            notification_app_id(Some("org.x.App"), "X"),
            Some("org.x.App".into())
        );
        assert_eq!(
            notification_app_id(Some("../x"), "Mail App"),
            Some("Mail App".into())
        );
        assert_eq!(notification_app_id(None, "a/b"), None);
        assert_eq!(notification_app_id(None, "-x"), None);
        assert_eq!(notification_app_id(None, ""), None);
    }

    #[test]
    fn badges_visible_and_bounded() {
        let mut b = Badges::default();
        assert_eq!(
            b.update("application://org.x.Mail.desktop", Some(3), None),
            Some(("org.x.Mail".into(), 3))
        );
        assert_eq!(
            b.update("application://org.x.Mail.desktop", None, Some(false)),
            Some(("org.x.Mail".into(), 0))
        );
        assert_eq!(
            b.update("application://org.x.Mail.desktop", None, None),
            Some(("org.x.Mail".into(), 3))
        );
        assert_eq!(
            b.update("application://a.desktop", Some(123456), None),
            Some(("a".into(), 9999))
        );
        assert_eq!(b.update("application://../x.desktop", Some(1), None), None);
        for i in 0..300 {
            b.update(&format!("application://n{i}.desktop"), Some(1), None);
        }
        assert_eq!(b.update("application://late.desktop", Some(1), None), None);
        assert!(b.update("application://a.desktop", Some(2), None).is_some());
    }

    #[test]
    fn icon_names_and_files() {
        assert!(
            icon_name_ok("firefox")
                && !icon_name_ok("../x")
                && !icon_name_ok("a/b")
                && !icon_name_ok("a\\b")
        );
        assert_eq!(
            icon_file("file:///usr/share/x%20y.png"),
            Some("/usr/share/x y.png".into())
        );
        assert_eq!(icon_file("file://host/x.png"), None);
        assert_eq!(icon_file("file:///x.png?a"), None);
        assert_eq!(icon_file("/opt/a.png"), Some("/opt/a.png".into()));
        assert_eq!(icon_file("mail-unread"), None);
        let c = hicolor_candidates(Path::new("/usr/share/icons"), "x");
        assert_eq!(c[0], Path::new("/usr/share/icons/hicolor/48x48/apps/x.png"));
        assert_eq!(c.len(), 7);
        assert_eq!(
            desktop_icon("[Desktop Action a]\nIcon=no\n[Desktop Entry]\nName=A\nIcon= yes \n"),
            Some("yes")
        );
    }

    #[test]
    fn text_rules_and_open() {
        assert!(text_file_ok("/tmp/a.png") && !text_file_ok("a.png") && !text_file_ok("/a\u{7}b"));
        assert!(!text_file_ok(&format!("/{}", "a".repeat(4096))));
        assert_eq!(text_lines("  a \n\n b\n"), vec!["a", "b"]);
        assert!(linux_refuses("MS-Settings:display") && !linux_refuses("https://x"));
    }

    #[test]
    fn uri_list_both_ways() {
        let list = b"# comment\r\nfile:///home/u/a%20b.txt\r\nfile://host/x\r\nhttps://e.org/y\r\nfile:///n%00ul\r\nfile:///c\r\n";
        assert_eq!(
            uri_paths(list),
            [
                std::path::PathBuf::from("/home/u/a b.txt"),
                std::path::PathBuf::from("/c")
            ]
        );
        assert_eq!(path_uri("/home/u/a b%.txt"), "file:///home/u/a%20b%25.txt");
        assert_eq!(
            uri_paths(path_uri("/x/ü #?").as_bytes()),
            [std::path::PathBuf::from("/x/ü #?")]
        );
    }
}

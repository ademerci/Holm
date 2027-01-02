//! Handy (WIN-041, WIN-042, C.20): where it is, whether its bar can be seen, which window means listening
//! (`formats-neighbours.md` 10.1 to 10.3).

use holm_base::json::{Source, Value, parse};

/// Surrounding white space and `"` removed.
fn strip(s: &str) -> &str {
    s.trim_matches(|c: char| c.is_whitespace() || c == '"')
}

/// The path to try from the uninstall entry (10.2): `InstallLocation` + `\handy.exe`; only if that value is empty,
/// `DisplayIcon` with a last `,<integer>` cut off, taken if it ends in `.exe`.
pub fn from_uninstall(
    install_location: Option<&str>,
    display_icon: Option<&str>,
) -> Option<String> {
    let loc = strip(install_location.unwrap_or(""));
    if !loc.is_empty() {
        return Some(format!("{}\\handy.exe", loc.trim_end_matches('\\')));
    }
    let mut icon = strip(display_icon.unwrap_or(""));
    if let Some(i) = icon.rfind(',')
        && i > 0
        && icon[i + 1..].trim().parse::<i64>().is_ok()
    {
        icon = strip(&icon[..i]);
    }
    (!icon.is_empty() && icon.to_ascii_lowercase().ends_with(".exe")).then(|| icon.to_string())
}

/// The order of 10.2: the uninstall path if it is a file and not a link (and `DisplayIcon` is not tried when the
/// `InstallLocation` path fails), else the `%LOCALAPPDATA%` one under the same conditions.
pub fn find(
    install_location: Option<&str>,
    display_icon: Option<&str>,
    local_app_data: Option<&str>,
    is_plain_file: impl Fn(&str) -> bool,
) -> Option<String> {
    if let Some(p) = from_uninstall(install_location, display_icon)
        && is_plain_file(&p)
    {
        return Some(p);
    }
    let fallback = format!(
        "{}\\Handy\\handy.exe",
        strip(local_app_data?).trim_end_matches('\\')
    );
    is_plain_file(&fallback).then_some(fallback)
}

/// `Some(true)` when Handy's settings say its bar is off (`settings.overlay_style` is `none`); `None` for a file that
/// is not JSON or of another shape (10.1).
pub fn overlay_off(settings_store: &[u8]) -> Option<bool> {
    let root = parse(settings_store, Source::File).ok()?;
    let member = |v: &Value, name: &str| match v {
        Value::Object(m) => m
            .iter()
            .find(|(n, _)| n.as_deref() == Ok(name))
            .map(|(_, n)| n.value.clone()),
        _ => None,
    };
    let settings = member(&root.value, "settings")?;
    match member(&settings, "overlay_style")? {
        Value::Text(Ok(s)) => Some(s == "none"),
        _ => None,
    }
}

/// A window counts if class and title are exactly `Tauri Window` and `Recording` (over at most 64 units) and its
/// process is `handy`, any case (10.1).
pub fn is_bar(class: &[u16], title: &[u16], program: &str) -> bool {
    let cut = |s: &[u16]| String::from_utf16_lossy(&s[..s.len().min(64)]);
    cut(class) == "Tauri Window"
        && cut(title) == "Recording"
        && program.eq_ignore_ascii_case("handy")
}

/// Start only if no `handy` runs and the path found again equals the one to start, ignoring case (10.3).
pub fn may_start(running: bool, found_again: Option<&str>, path: &str) -> bool {
    !running && found_again.is_some_and(|f| f.to_lowercase() == path.to_lowercase())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn u(s: &str) -> Vec<u16> {
        s.encode_utf16().collect()
    }

    #[test]
    fn uninstall_values() {
        assert_eq!(
            from_uninstall(Some("  \"C:\\Apps\\Handy\\\" "), Some("x.exe")).as_deref(),
            Some("C:\\Apps\\Handy\\handy.exe")
        );
        assert_eq!(
            from_uninstall(Some(""), Some("\"C:\\H\\handy.exe\",0")).as_deref(),
            Some("C:\\H\\handy.exe")
        );
        assert_eq!(from_uninstall(None, Some("C:\\H\\handy.ico,0")), None);
        assert_eq!(from_uninstall(None, Some(",0")), None);
        assert_eq!(
            from_uninstall(None, Some("C:\\H\\HANDY.EXE")).as_deref(),
            Some("C:\\H\\HANDY.EXE")
        );
        assert_eq!(from_uninstall(None, None), None);
    }

    #[test]
    fn find_order_and_links() {
        let files = ["C:\\L\\Handy\\handy.exe"];
        let f = |p: &str| files.contains(&p);
        // InstallLocation path missing: DisplayIcon is not tried, the local one is.
        assert_eq!(
            find(
                Some("C:\\Gone"),
                Some("C:\\L\\Handy\\handy.exe"),
                Some("C:\\L"),
                f
            )
            .as_deref(),
            Some("C:\\L\\Handy\\handy.exe")
        );
        // A link (not a plain file) is refused everywhere.
        assert_eq!(
            find(Some("C:\\Link"), None, Some("C:\\Other"), |_| false),
            None
        );
        assert_eq!(find(None, None, None, f), None);
    }

    #[test]
    fn settings() {
        assert_eq!(
            overlay_off(br#"{"settings":{"overlay_style":"none"}}"#),
            Some(true)
        );
        assert_eq!(
            overlay_off(br#"{"settings":{"overlay_style":"live"}}"#),
            Some(false)
        );
        assert_eq!(overlay_off(br#"{"settings":{"overlay_style":1}}"#), None);
        assert_eq!(overlay_off(b"not json"), None);
        assert_eq!(overlay_off(br#"[]"#), None);
    }

    #[test]
    fn bar_and_start() {
        assert!(is_bar(&u("Tauri Window"), &u("Recording"), "Handy"));
        assert!(!is_bar(&u("Tauri Window"), &u("Recording "), "handy"));
        assert!(!is_bar(&u("Tauri Window"), &u("Recording"), "handy2"));
        assert!(may_start(
            false,
            Some("C:\\H\\Handy.exe"),
            "c:\\h\\handy.exe"
        ));
        assert!(!may_start(
            true,
            Some("C:\\H\\handy.exe"),
            "C:\\H\\handy.exe"
        ));
        assert!(!may_start(false, None, "C:\\H\\handy.exe"));
        assert!(!may_start(
            false,
            Some("C:\\X\\handy.exe"),
            "C:\\H\\handy.exe"
        ));
    }
}

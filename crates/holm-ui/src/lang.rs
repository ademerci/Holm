//! Step 1: choosing the language at start (OVL-044, SET-027; test T1).

/// The six languages, in the order of the Settings list (step 3).
pub const LANGUAGES: [&str; 6] = ["en", "de", "es", "it", "fr", "gsw"];

/// The labels of the Settings list after "System default"; they are not looked up (step 3).
pub const LANGUAGE_LABELS: [&str; 6] = [
    "English",
    "Deutsch",
    "Español",
    "Italiano",
    "Français",
    "Schwiizerdütsch",
];

/// The two-letter language of a system value: the first part before `_`, `-`, `.` or `@`, lower case;
/// `C` and `POSIX` count as `en` (step 2).
pub fn system_part(system: &str) -> String {
    let part = system.split(['_', '-', '.', '@']).next().unwrap_or("");
    if part == "C" || part == "POSIX" {
        "en".into()
    } else {
        part.to_ascii_lowercase()
    }
}

/// The active language from the written `Language` setting and the platform's system language.
/// A written code is compared exactly; only `system` or a missing value asks the system.
pub fn resolve(written: Option<&str>, system: Option<&str>) -> &'static str {
    let code = match written {
        None | Some("system") => system.map(system_part).unwrap_or_default(),
        Some(w) => w.to_string(),
    };
    LANGUAGES
        .iter()
        .find(|l| **l == code)
        .copied()
        .unwrap_or("en")
}

#[cfg(test)]
mod tests {
    use super::resolve;

    #[test]
    fn t1_language_choice() {
        assert_eq!(resolve(Some("xx"), Some("de-CH")), "en");
        assert_eq!(resolve(Some("DE"), Some("de-CH")), "en");
        assert_eq!(resolve(Some("system"), Some("pt_BR.UTF-8")), "en");
        assert_eq!(resolve(Some("system"), Some("C")), "en");
        assert_eq!(resolve(Some("system"), Some("POSIX")), "en");
        assert_eq!(resolve(Some("system"), None), "en");
        assert_eq!(resolve(None, Some("de-CH")), "de");
        assert_eq!(resolve(Some("system"), Some("de_CH.UTF-8@euro")), "de");
        assert_eq!(resolve(Some("system"), Some("gsw-FR")), "gsw");
        assert_eq!(resolve(Some("de"), None), "de");
        assert_eq!(resolve(Some("gsw"), Some("en-US")), "gsw");
    }
}

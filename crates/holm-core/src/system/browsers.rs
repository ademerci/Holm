/// Browser process names used to hide the notch over full-screen / open browsers.
pub struct Browsers;

impl Browsers {
    const NAMES: &[&'static str] = &[
        "chrome",
        "msedge",
        "firefox",
        "brave",
        "opera",
        "opera_gx",
        "vivaldi",
        "librewolf",
        "waterfox",
        "floorp",
        "zen",
        "thorium",
        "chromium",
        "arc",
        "iexplore",
    ];

    pub fn is(process_name: &str) -> bool {
        !process_name.is_empty()
            && Self::NAMES
                .iter()
                .any(|n| n.eq_ignore_ascii_case(process_name))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_all_supported_browsers_case_insensitively() {
        for name in [
            "chrome",
            "msedge",
            "Firefox",
            "BRAVE",
            "opera",
            "opera_gx",
            "vivaldi",
            "librewolf",
            "waterfox",
            "floorp",
            "zen",
            "thorium",
            "chromium",
            "arc",
            "iexplore",
        ] {
            assert!(Browsers::is(name), "expected {name} to be a browser");
        }
    }

    #[test]
    fn rejects_non_browsers_and_empty() {
        for name in ["", "explorer", "Spotify", "chromedriver"] {
            assert!(!Browsers::is(name), "expected {name:?} not to be a browser");
        }
    }
}

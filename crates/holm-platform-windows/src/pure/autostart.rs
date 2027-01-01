//! Start with Windows (WIN-024, C.11).

pub const RUN_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
pub const APPROVED_KEY: &str =
    "Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\StartupApproved\\Run";
pub const VALUE: &str = "Holm";

/// The text written when the switch turns on: the quoted path.
pub fn run_value(exe: &str) -> String {
    format!("\"{exe}\"")
}

/// "On" only if the value contains the running program's full path (ignoring case) and Windows' own switch is not off
/// (first byte of the `StartupApproved` value odd means off; *proposal* for the bit, T24).
pub fn is_on(run: Option<&str>, approved: Option<&[u8]>, exe: &str) -> bool {
    let has = run.is_some_and(|r| r.to_lowercase().contains(&exe.to_lowercase()));
    let off = approved.and_then(|a| a.first()).is_some_and(|b| b & 1 == 1);
    has && !off
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values() {
        let exe = "C:\\Users\\u\\AppData\\Local\\Programs\\Holm\\Holm.exe";
        assert_eq!(run_value(exe), format!("\"{exe}\""));
        assert!(is_on(Some(&run_value(exe)), None, exe));
        // An entry written by an earlier Holm without quotes, other case.
        assert!(is_on(Some(&exe.to_uppercase()), Some(&[2, 0, 0]), exe));
        assert!(!is_on(Some(&run_value(exe)), Some(&[3, 0]), exe));
        assert!(!is_on(Some("\"C:\\other\\Holm.exe\""), None, exe));
        assert!(!is_on(None, None, exe));
    }
}

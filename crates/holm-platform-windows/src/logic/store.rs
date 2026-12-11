//! Microsoft Store package-family coexistence checks (`WindowsStoreInstance.cs`, `Program.cs:30`).

pub const STORE_PACKAGE_FAMILY: &str = "HolmTeam.HolmforWindows_2jmhnt2pkv2gj";

pub fn matches_store_package_family(candidate: &str) -> bool {
    candidate.eq_ignore_ascii_case(STORE_PACKAGE_FAMILY)
}

/// Returns `true` when checking for a Store instance should run (skipped when `HOLM_DATA` is set).
pub fn should_check_store_instance(holm_data: Option<&str>) -> bool {
    holm_data.is_none_or(|s| s.is_empty())
}

pub fn is_holm_process_name(exe_name: &str) -> bool {
    exe_name.eq_ignore_ascii_case("Holm.exe") || exe_name.eq_ignore_ascii_case("Holm")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn store_family_and_dev_folder_gating() {
        assert!(matches_store_package_family(STORE_PACKAGE_FAMILY));
        assert!(matches_store_package_family(
            "holmteam.holmforwindows_2jmhnt2pkv2gj"
        ));
        assert!(!matches_store_package_family("Other.App_12345"));

        assert!(should_check_store_instance(None));
        assert!(should_check_store_instance(Some("")));
        assert!(!should_check_store_instance(Some("/tmp/dev-holm")));

        assert!(is_holm_process_name("Holm.exe"));
        assert!(is_holm_process_name("holm.EXE"));
        assert!(is_holm_process_name("Holm"));
        assert!(!is_holm_process_name("Other.exe"));
    }
}

//! Explorer command-line formatting and system-drive normalization (`WindowsShellPlatform.cs`).

/// Formats Explorer's `/select,"<path>"` argument (quotes around the path only).
pub fn explorer_select_args(path: &str) -> String {
    format!("/select,\"{path}\"")
}

/// Formats `shell:AppsFolder\<app_id>` for launching Store/packaged apps via `explorer.exe`.
pub fn apps_folder_uri(app_id: &str) -> String {
    format!(r"shell:AppsFolder\{app_id}")
}

/// Resolves `<WindowsFolder>\explorer.exe`, rejecting blank folder values
/// (`WindowsShellPlatform.ResolveExplorer`).
pub fn resolve_explorer(windows_folder: &str) -> Result<String, &'static str> {
    if windows_folder.trim().is_empty() {
        return Err("The Windows folder is unavailable.");
    }
    let trimmed = windows_folder.trim_end_matches(['\\', '/']);
    if trimmed.is_empty() {
        return Ok(format!("{windows_folder}explorer.exe"));
    }
    Ok(format!(r"{trimmed}\explorer.exe"))
}

/// Extracts the `<Drive>:\` root from `GetSystemDirectoryW` (or an existing root string),
/// defaulting to `"C:\\"` if unavailable.
pub fn normalize_system_drive(root: Option<&str>) -> String {
    let Some(raw) = root.map(str::trim).filter(|s| !s.is_empty()) else {
        return r"C:\".to_string();
    };
    let bytes = raw.as_bytes();
    if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        let drive = (bytes[0] as char).to_ascii_uppercase();
        return format!(r"{drive}:\");
    }
    r"C:\".to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explorer_select_apps_uri_and_system_drive() {
        assert_eq!(
            explorer_select_args(r"C:\Users\me\Downloads\file.zip"),
            r#"/select,"C:\Users\me\Downloads\file.zip""#
        );
        assert_eq!(
            apps_folder_uri("Microsoft.WindowsCalculator_8wekyb3d8bbwe!App"),
            r"shell:AppsFolder\Microsoft.WindowsCalculator_8wekyb3d8bbwe!App"
        );
        assert_eq!(normalize_system_drive(None), r"C:\");
        assert_eq!(normalize_system_drive(Some("")), r"C:\");
        assert_eq!(normalize_system_drive(Some("   ")), r"C:\");
        assert_eq!(
            normalize_system_drive(Some(r"c:\Windows\System32")),
            r"C:\"
        );
        assert_eq!(
            normalize_system_drive(Some(r"d:\Windows\System32")),
            r"D:\"
        );
        assert_eq!(normalize_system_drive(Some(r"E:\")), r"E:\");
        assert_eq!(normalize_system_drive(Some("f:")), r"F:\");
        assert_eq!(normalize_system_drive(Some("/usr/bin")), r"C:\");
    }

    #[test]
    fn explorer_is_resolved_from_the_windows_directory() {
        assert_eq!(
            resolve_explorer(r"C:\Windows").as_deref(),
            Ok(r"C:\Windows\explorer.exe")
        );
        assert_eq!(
            resolve_explorer(r"D:\WinDir\").as_deref(),
            Ok(r"D:\WinDir\explorer.exe")
        );
        assert!(resolve_explorer("").is_err());
        assert!(resolve_explorer("   ").is_err());
    }
}

//! Windows `Run` registry autostart logic (`WindowsDevicePlatforms.cs`, `Settings.cs:316-346`).

pub const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
pub const VALUE_NAME: &str = "Holm";
pub const FORMER_VALUE_NAME: &str = "WinNotch";

pub fn format_run_command(exe_path: &str) -> String {
    format!("\"{exe_path}\"")
}

pub fn is_run_entry_for_exe(command: &str, exe_path: Option<&str>) -> bool {
    let Some(exe) = exe_path else {
        return false;
    };
    if exe.is_empty() {
        return false;
    }
    command.to_ascii_lowercase().contains(&exe.to_ascii_lowercase())
}

pub const fn can_change_autostart(read_only: bool) -> bool {
    !read_only
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TakeOverPlan {
    pub delete_former: bool,
    pub write_holm: bool,
}

/// Mirrors `Autostart.TakeOver`: if `"WinNotch"` exists in `Run`, remove it and set `"Holm"`
/// if `"Holm"` is not already present.
pub const fn take_over_plan(has_former: bool, has_holm: bool) -> TakeOverPlan {
    if has_former {
        TakeOverPlan {
            delete_former: true,
            write_holm: !has_holm,
        }
    } else {
        TakeOverPlan {
            delete_former: false,
            write_holm: false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn run_command_matching_and_take_over_plan() {
        assert_eq!(
            format_run_command(r"C:\Program Files\Holm\Holm.exe"),
            r#""C:\Program Files\Holm\Holm.exe""#
        );
        assert!(is_run_entry_for_exe(
            r#""C:\Apps\Holm.exe" --minimized"#,
            Some(r"c:\apps\holm.exe")
        ));
        assert!(!is_run_entry_for_exe(r#""C:\Apps\Holm.exe""#, None));
        assert!(!is_run_entry_for_exe(r#""C:\Apps\Holm.exe""#, Some("")));
        assert!(can_change_autostart(false));
        assert!(!can_change_autostart(true));

        assert_eq!(
            take_over_plan(true, false),
            TakeOverPlan {
                delete_former: true,
                write_holm: true
            }
        );
        assert_eq!(
            take_over_plan(true, true),
            TakeOverPlan {
                delete_former: true,
                write_holm: false
            }
        );
        assert_eq!(
            take_over_plan(false, false),
            TakeOverPlan {
                delete_former: false,
                write_holm: false
            }
        );
    }
}

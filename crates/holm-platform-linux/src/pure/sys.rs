//! System rules: helper lookup (S.4), battery (D.1), location (D.6), folders (F.5), names (F.7).

use std::path::{Path, PathBuf};

/// Finds a helper by S.4: only absolute `PATH` entries; the match must be a regular executable file.
pub fn find_helper(path_var: &str, name: &str) -> Option<PathBuf> {
    if name.is_empty() || name.contains('/') {
        return None;
    }
    path_var
        .split(':')
        .map(Path::new)
        .filter(|d| d.is_absolute() && d.has_root())
        .map(|d| d.join(name))
        .find(|p| is_executable_file(p))
}

fn is_executable_file(p: &Path) -> bool {
    let Ok(m) = std::fs::metadata(p) else {
        return false;
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        m.is_file() && m.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    m.is_file()
}

#[derive(Debug, PartialEq, Eq)]
pub struct PowerState {
    pub percent: Option<u8>,
    pub charging: bool,
    pub on_mains: bool,
}

/// Reads a `/sys/class/power_supply`-shaped folder by D.1.
pub fn battery(folder: &Path) -> PowerState {
    let read = |e: &Path, f: &str| {
        std::fs::read_to_string(e.join(f))
            .map(|s| s.trim().to_string())
            .ok()
    };
    let mut levels = Vec::new();
    let (mut charging, mut mains, mut discharging) = (false, None, false);
    let mut entries: Vec<_> = std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .collect();
    entries.sort();
    for e in entries {
        match read(&e, "type").as_deref() {
            Some("Battery") if read(&e, "scope").as_deref() != Some("Device") => {
                if let Some(c) = read(&e, "capacity").and_then(|c| c.parse::<u32>().ok()) {
                    levels.push(c.min(100));
                }
                match read(&e, "status").as_deref() {
                    Some("Charging") => charging = true,
                    Some("Discharging") => discharging = true,
                    _ => {}
                }
            }
            Some("Mains" | "USB" | "USB_C" | "USB_PD" | "Wireless") => {
                let on = read(&e, "online").as_deref() == Some("1");
                mains = Some(mains.unwrap_or(false) || on);
            }
            _ => {}
        }
    }
    let n = levels.len() as u32;
    PowerState {
        // Average, half rounded up.
        percent: (n > 0).then(|| ((levels.iter().sum::<u32>() * 2 + n) / (2 * n)) as u8),
        charging,
        on_mains: mains.unwrap_or(!discharging),
    }
}

/// A GeoClue position checked and rounded to 0.1° (D.6); none if out of range or not finite.
pub fn round_position(lat: f64, lon: f64) -> Option<(f64, f64)> {
    let ok = lat.is_finite()
        && lon.is_finite()
        && (-90.0..=90.0).contains(&lat)
        && (-180.0..=180.0).contains(&lon);
    ok.then(|| ((lat * 10.0).round() / 10.0, (lon * 10.0).round() / 10.0))
}

/// Downloads and pictures from `user-dirs.dirs` (F.5); relative values ignored, `$HOME/` expanded.
pub fn user_dirs(text: Option<&str>, home: &Path) -> (PathBuf, PathBuf) {
    let get = |key: &str| {
        text?.lines().find_map(|l| {
            let v = l
                .trim()
                .strip_prefix(key)?
                .strip_prefix('=')?
                .trim()
                .trim_matches('"');
            if let Some(rest) = v.strip_prefix("$HOME/") {
                Some(home.join(rest))
            } else if v == "$HOME" {
                Some(home.to_path_buf())
            } else {
                v.starts_with('/').then(|| PathBuf::from(v))
            }
        })
    };
    (
        get("XDG_DOWNLOAD_DIR").unwrap_or_else(|| home.join("Downloads")),
        get("XDG_PICTURES_DIR").unwrap_or_else(|| home.join("Pictures")),
    )
}

/// Suggested user name (F.7): the full name field up to the first `,`, else the login name.
pub fn user_name(gecos: &str, login: &str) -> String {
    let full = gecos.split(',').next().unwrap_or("").trim();
    if full.is_empty() {
        login.to_string()
    } else {
        full.to_string()
    }
}

/// `computer_name()` (F.7): the host name up to the first `.`.
pub fn computer_name(host: &str) -> Option<String> {
    let n = host.split('.').next().unwrap_or("");
    (!n.is_empty()).then(|| n.to_string())
}

#[cfg(test)]
pub(crate) fn temp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("holm-lnx-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn make_exe(p: &Path) {
        fs::write(p, b"#!/bin/sh\n").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(p, fs::Permissions::from_mode(0o755)).unwrap();
        }
    }

    #[test]
    fn path_walker_skips_relative_and_dot() {
        let d = temp("path");
        let bin = d.join("bin");
        fs::create_dir_all(&bin).unwrap();
        make_exe(&bin.join("gio"));
        fs::create_dir_all(bin.join("dir")).unwrap();
        // `gio` in the start folder: found only through `.`, an empty entry or a relative one, all skipped.
        let cwd = std::env::current_dir().unwrap();
        std::env::set_current_dir(&bin).unwrap();
        let none = find_helper(".::bin:./bin", "gio");
        std::env::set_current_dir(cwd).unwrap();
        assert_eq!(none, None);
        let abs = bin.to_str().unwrap();
        if Path::new(abs).has_root() && abs.starts_with('/') {
            assert_eq!(
                find_helper(&format!(".:{abs}"), "gio"),
                Some(bin.join("gio"))
            );
            assert_eq!(find_helper(abs, "dir"), None);
        }
        assert_eq!(find_helper("/usr/bin", "../x"), None);
        assert_eq!(find_helper("", "gio"), None);
        let _ = fs::remove_dir_all(d);
    }

    fn supply(root: &Path, name: &str, files: &[(&str, &str)]) {
        let e = root.join(name);
        fs::create_dir_all(&e).unwrap();
        for (f, v) in files {
            fs::write(e.join(f), format!("{v}\n")).unwrap();
        }
    }

    #[test]
    fn four_battery_cases() {
        let a = temp("bat-a");
        assert_eq!(
            battery(&a),
            PowerState {
                percent: None,
                charging: false,
                on_mains: true
            }
        );
        supply(
            &a,
            "BAT0",
            &[
                ("type", "Battery"),
                ("capacity", "50"),
                ("status", "Discharging"),
            ],
        );
        supply(
            &a,
            "BAT1",
            &[
                ("type", "Battery"),
                ("capacity", "51"),
                ("status", "Charging"),
            ],
        );
        supply(
            &a,
            "hidpp",
            &[("type", "Battery"), ("scope", "Device"), ("capacity", "5")],
        );
        assert_eq!(
            battery(&a),
            PowerState {
                percent: Some(51),
                charging: true,
                on_mains: false
            }
        );
        supply(&a, "AC", &[("type", "Mains"), ("online", "0")]);
        supply(&a, "ucsi", &[("type", "USB_C"), ("online", "1")]);
        assert!(battery(&a).on_mains);
        let b = temp("bat-b");
        supply(&b, "AC", &[("type", "Mains"), ("online", "0")]);
        supply(
            &b,
            "BAT0",
            &[("type", "Battery"), ("capacity", "100"), ("status", "Full")],
        );
        assert_eq!(
            battery(&b),
            PowerState {
                percent: Some(100),
                charging: false,
                on_mains: false
            }
        );
        let _ = (fs::remove_dir_all(a), fs::remove_dir_all(b));
    }

    #[test]
    fn location_rounding() {
        assert_eq!(round_position(47.3769, 8.5417), Some((47.4, 8.5)));
        assert_eq!(round_position(91.0, 0.0), None);
        assert_eq!(round_position(f64::NAN, 0.0), None);
        assert_eq!(round_position(0.0, -180.5), None);
    }

    #[test]
    fn user_dirs_and_names() {
        let home = Path::new("/home/u");
        let t = "# c\nXDG_DOWNLOAD_DIR=\"$HOME/Dl\"\nXDG_PICTURES_DIR=\"rel/pics\"\n";
        assert_eq!(
            user_dirs(Some(t), home),
            (home.join("Dl"), home.join("Pictures"))
        );
        assert_eq!(
            user_dirs(None, home),
            (home.join("Downloads"), home.join("Pictures"))
        );
        assert_eq!(user_name("Ada Lovelace,,,", "ada"), "Ada Lovelace");
        assert_eq!(user_name(",room", "ada"), "ada");
        assert_eq!(computer_name("box.local"), Some("box".into()));
        assert_eq!(computer_name(""), None);
    }
}

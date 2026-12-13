//! Embedded binary assets and compile-time release metadata (`Holm.App.csproj`).

/// Incoming file arrival notification sound (`Holm.App/Assets/incoming-file.wav`).
pub const INCOMING_FILE_WAV: &[u8] = include_bytes!("../../../Holm.App/Assets/incoming-file.wav");

/// Application icon (`Holm.App/Assets/notch.ico`).
pub const NOTCH_ICO: &[u8] = include_bytes!("../../../Holm.App/Assets/notch.ico");

/// Cargo package version (`x.y.z`).
pub const fn app_version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

/// Release island name injected by `build.rs` from `HOLM_RELEASE_ISLAND` or `Holm.App.csproj`.
pub fn release_island() -> &'static str {
    option_env!("HOLM_RELEASE_ISLAND").unwrap_or("").trim()
}

/// Sidebar version label matching `NotchWindow.Settings.cs` (`"{ver} • {island}"` when island is set).
pub fn version_label() -> String {
    let ver = app_version();
    let island = release_island();
    if island.is_empty() {
        ver.to_string()
    } else {
        format!("{ver} • {island}")
    }
}

/// Built-in GIPHY API key injected at build time from `GIPHY_API_KEY` or `giphy.key` (empty if unset).
pub fn builtin_giphy_key() -> &'static str {
    option_env!("HOLM_GIPHY_KEY").unwrap_or("").trim()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_assets_have_expected_headers_and_sizes() {
        assert_eq!(INCOMING_FILE_WAV.len(), 11_564);
        assert!(INCOMING_FILE_WAV.starts_with(b"RIFF"));
        assert_eq!(NOTCH_ICO.len(), 381_038);
        assert!(NOTCH_ICO.starts_with(&[0, 0, 1, 0]));
    }

    #[test]
    fn version_and_release_island_match_csproj() {
        // Holm.App.csproj is the one version source; the Rust build must follow it.
        let csproj = include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../Holm.App/Holm.App.csproj"
        ));
        assert!(csproj.contains(&format!("<Version>{}</Version>", app_version())));
        assert!(csproj.contains(&format!(
            "<ReleaseIsland>{}</ReleaseIsland>",
            release_island()
        )));
        assert_eq!(
            version_label(),
            format!("{} • {}", app_version(), release_island())
        );
    }
}

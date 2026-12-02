use std::env;
use std::fs;
use std::path::{Path, PathBuf};

fn main() {
    let manifest_dir = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap_or_default());

    emit_release_island(&manifest_dir);
    emit_giphy_key(&manifest_dir);

    configure_windows_resources(&manifest_dir);
}

fn emit_release_island(manifest_dir: &Path) {
    println!("cargo:rerun-if-env-changed=HOLM_RELEASE_ISLAND");
    let csproj_path = manifest_dir.join("../../Holm.App/Holm.App.csproj");
    println!("cargo:rerun-if-changed={}", csproj_path.display());

    let island = env::var("HOLM_RELEASE_ISLAND")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .or_else(|| {
            let xml = fs::read_to_string(&csproj_path).ok()?;
            extract_xml_tag(&xml, "ReleaseIsland")
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
        })
        .unwrap_or_default();

    println!("cargo:rustc-env=HOLM_RELEASE_ISLAND={island}");
}

fn emit_giphy_key(manifest_dir: &Path) {
    println!("cargo:rerun-if-env-changed=GIPHY_API_KEY");
    let key_path = manifest_dir.join("../../giphy.key");
    if key_path.exists() {
        println!("cargo:rerun-if-changed={}", key_path.display());
    }

    let key = env::var("GIPHY_API_KEY")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .or_else(|| {
            fs::read_to_string(&key_path)
                .ok()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
        })
        .unwrap_or_default();

    println!("cargo:rustc-env=HOLM_GIPHY_KEY={key}");
}

fn extract_xml_tag<'a>(xml: &'a str, tag: &str) -> Option<&'a str> {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let start = xml.find(&open)? + open.len();
    let end = start + xml[start..].find(&close)?;
    Some(&xml[start..end])
}

fn configure_windows_resources(manifest_dir: &Path) {
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let ver_str = env::var("CARGO_PKG_VERSION").unwrap_or_else(|_| "0.0.0".to_string());
    let file_ver_str = format!("{ver_str}.0");

    let major: u64 = env::var("CARGO_PKG_VERSION_MAJOR")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    let minor: u64 = env::var("CARGO_PKG_VERSION_MINOR")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    let patch: u64 = env::var("CARGO_PKG_VERSION_PATCH")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    let ver_u64 = (major << 48) | (minor << 32) | (patch << 16);

    let ico_path = manifest_dir.join("../../Holm.App/Assets/notch.ico");
    println!("cargo:rerun-if-changed={}", ico_path.display());
    let manifest_path = manifest_dir.join("app.manifest");
    println!("cargo:rerun-if-changed={}", manifest_path.display());

    let mut res = winresource::WindowsResource::new();
    res.set_language(0x0409)
        .set_version_info(winresource::VersionInfo::FILEVERSION, ver_u64)
        .set_version_info(winresource::VersionInfo::PRODUCTVERSION, ver_u64)
        .set("ProductName", "Holm")
        .set("FileDescription", "Holm")
        .set("FileVersion", &file_ver_str)
        .set("ProductVersion", &ver_str)
        .set("InternalName", "Holm.exe")
        .set("OriginalFilename", "Holm.exe")
        .set_manifest_file(&manifest_path.to_string_lossy());

    if ico_path.exists() {
        let canonical = ico_path.canonicalize().unwrap_or(ico_path);
        res.set_icon(&canonical.to_string_lossy());
    }

    if let Err(err) = res.compile() {
        panic!("failed to compile Windows resources: {err}");
    }
}

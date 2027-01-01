use std::fs;
use std::path::Path;

fn read_non_empty_env(name: &str) -> Option<String> {
    std::env::var(name)
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty() && !s.contains(['\r', '\n']))
}

fn main() {
    println!("cargo:rerun-if-env-changed=HOLM_GIPHY_KEY");
    println!("cargo:rerun-if-env-changed=GIPHY_API_KEY");
    println!("cargo:rerun-if-changed=../../giphy.key");

    let key = read_non_empty_env("HOLM_GIPHY_KEY")
        .or_else(|| read_non_empty_env("GIPHY_API_KEY"))
        .or_else(|| {
            let path = Path::new("../../giphy.key");
            fs::read_to_string(path)
                .ok()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty() && !s.contains(['\r', '\n']))
        });

    if let Some(val) = key {
        println!("cargo:rustc-env=HOLM_GIPHY_KEY={val}");
    }
}

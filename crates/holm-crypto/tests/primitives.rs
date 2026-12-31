//! CRY-034 (`crypto.md` *Tests*): no file outside `holm-crypto` names a primitive of the library.

use std::path::Path;

fn scan(dir: &Path, hits: &mut Vec<String>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        if path.is_dir() {
            if !["target", "holm-crypto", ".git"].contains(&name.as_str()) {
                scan(&path, hits);
            }
        } else if name.ends_with(".rs") {
            let text = std::fs::read_to_string(&path).unwrap();
            // `rustls::crypto::aws_lc_rs` is rustls choosing its provider (crates.md), not a primitive.
            let named = text
                .replace("rustls::crypto::aws_lc_rs", "")
                .contains("aws_lc_rs");
            if named {
                hits.push(path.display().to_string());
            }
        }
    }
}

#[test]
fn only_holm_crypto_names_the_library() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut hits = Vec::new();
    for dir in ["crates", "xtask"] {
        scan(&root.join(dir), &mut hits);
    }
    assert!(
        hits.is_empty(),
        "files outside holm-crypto name aws_lc_rs: {hits:?}"
    );
}

#[test]
fn the_scan_sees_holm_crypto() {
    // The check above must not pass because it reads nothing.
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/prim.rs");
    assert!(std::fs::read_to_string(src).unwrap().contains("aws_lc_rs"));
}

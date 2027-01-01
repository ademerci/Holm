//! The small database reader (C.24): its answer types, the read-only address and the value limit.

use std::path::Path;

/// One value of a row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Cell {
    Null,
    Integer(i64),
    Text(String),
    Bytes(Vec<u8>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ForeignError {
    /// No `winsqlite3.dll`, no file, or a link.
    Unavailable,
    Open,
    Query,
    TooLarge,
}

/// One value at most 64 KiB; larger is refused.
pub const MAX_VALUE: usize = 64 * 1024;

/// The `file:` address opening the file read only (`mode=ro`); `%`, `?` and `#` are escaped so a name cannot add
/// parameters.
pub fn read_only_uri(file: &Path) -> String {
    let mut s = String::from("file:///");
    for c in file.to_string_lossy().chars() {
        match c {
            '\\' => s.push('/'),
            '%' => s.push_str("%25"),
            '?' => s.push_str("%3f"),
            '#' => s.push_str("%23"),
            c => s.push(c),
        }
    }
    s.push_str("?mode=ro");
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uri() {
        assert_eq!(
            read_only_uri(Path::new("C:\\a b\\x%?#.db")),
            "file:///C:/a b/x%25%3f%23.db?mode=ro"
        );
    }
}

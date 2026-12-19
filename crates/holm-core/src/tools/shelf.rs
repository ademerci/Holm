use std::collections::HashSet;
use std::path::Path;

/// The shelf: files and folders parked in the notch to drag out again later.
/// Only their paths are kept (in the settings); nothing is copied or moved until dragged out.
pub struct Shelf;

impl Shelf {
    pub const MAX: usize = 30;

    /// Adds paths that exist and aren't on it yet; the oldest make room past `MAX`.
    /// Returns how many were added.
    pub fn add(shelf: &mut Vec<String>, paths: impl IntoIterator<Item = String>) -> usize {
        Self::add_with(shelf, paths, Self::exists)
    }

    pub fn add_with<F: FnMut(&str) -> bool>(
        shelf: &mut Vec<String>,
        paths: impl IntoIterator<Item = String>,
        mut exists: F,
    ) -> usize {
        let mut added = 0usize;
        for path in paths {
            if path.trim().is_empty() || !exists(&path) {
                continue;
            }
            let lower = path.to_lowercase();
            if shelf.iter().any(|existing| existing.to_lowercase() == lower) {
                continue;
            }
            shelf.push(path);
            added += 1;
        }
        if shelf.len() > Self::MAX {
            let excess = shelf.len() - Self::MAX;
            shelf.drain(0..excess);
        }
        added
    }

    /// Takes the paths off the shelf (case-insensitive). Returns how many were removed.
    pub fn remove<'a>(shelf: &mut Vec<String>, paths: impl IntoIterator<Item = &'a str>) -> usize {
        let gone: HashSet<String> = paths.into_iter().map(|p| p.to_lowercase()).collect();
        let before = shelf.len();
        shelf.retain(|p| !gone.contains(&p.to_lowercase()));
        before - shelf.len()
    }

    /// Forgets files that were moved or deleted meanwhile. Returns how many were removed.
    pub fn prune(shelf: &mut Vec<String>) -> usize {
        Self::prune_with(shelf, Self::exists)
    }

    pub fn prune_with<F: FnMut(&str) -> bool>(
        shelf: &mut Vec<String>,
        mut exists: F,
    ) -> usize {
        let before = shelf.len();
        shelf.retain(|p| exists(p));
        before - shelf.len()
    }

    pub fn exists(path: &str) -> bool {
        Path::new(path).exists()
    }

    /// `"Report.pdf"`, or `"D:\\"` for a drive. Splits on both `'\\'` and `'/'` regardless of host OS.
    pub fn display_name(path: &str) -> String {
        let trimmed = path.trim_end_matches(['\\', '/']);
        let mut name = match trimmed.rfind(['\\', '/']) {
            Some(idx) => &trimmed[idx + 1..],
            None => trimmed,
        };
        if name.len() == trimmed.len() {
            let mut chars = name.chars();
            if let (Some(_drive), Some(':')) = (chars.next(), chars.next()) {
                name = chars.as_str();
            }
        }
        if name.is_empty() {
            path.to_string()
        } else {
            name.to_string()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn all(_: &str) -> bool {
        true
    }

    #[test]
    fn adds_what_exists_once() {
        let mut shelf = vec![r"C:\a.txt".to_string()];
        let added = Shelf::add_with(
            &mut shelf,
            [
                r"C:\A.TXT".to_string(),
                r"C:\b.txt".to_string(),
                r"C:\gone.txt".to_string(),
                " ".to_string(),
            ],
            |p| p != r"C:\gone.txt",
        );
        assert_eq!(added, 1);
        assert_eq!(shelf, vec![r"C:\a.txt", r"C:\b.txt"]);
    }

    #[test]
    fn the_oldest_make_room() {
        let mut shelf: Vec<String> = (0..Shelf::MAX).map(|i| format!(r"C:\{i}.txt")).collect();
        let added = Shelf::add_with(
            &mut shelf,
            [r"C:\new1.txt".to_string(), r"C:\new2.txt".to_string()],
            all,
        );
        assert_eq!(added, 2);
        assert_eq!(shelf.len(), Shelf::MAX);
        assert_eq!(shelf[0], r"C:\2.txt");
        assert_eq!(shelf.last().unwrap(), r"C:\new2.txt");
    }

    #[test]
    fn removes_by_path_whatever_the_case() {
        let mut shelf = vec![r"C:\a.txt".to_string(), r"C:\b.txt".to_string()];
        assert_eq!(
            Shelf::remove(&mut shelf, [r"c:\A.txt", r"C:\other.txt"]),
            1
        );
        assert_eq!(shelf, vec![r"C:\b.txt"]);
    }

    #[test]
    fn forgets_files_that_are_gone() {
        let dir = std::env::temp_dir().join(format!(
            "holm-shelf-test-{}-{}",
            std::process::id(),
            rand::random::<u64>()
        ));
        fs::create_dir_all(&dir).unwrap();
        let kept = dir.join("kept.txt");
        fs::write(&kept, "x").unwrap();
        let kept_str = kept.to_string_lossy().into_owned();
        let moved_str = dir.join("moved.txt").to_string_lossy().into_owned();
        let dir_str = dir.to_string_lossy().into_owned();

        let mut shelf = vec![kept_str.clone(), moved_str, dir_str.clone()];
        assert_eq!(Shelf::prune(&mut shelf), 1);
        assert_eq!(shelf, vec![kept_str, dir_str]);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn shows_the_name() {
        assert_eq!(
            Shelf::display_name(r"C:\Users\me\Report.pdf"),
            "Report.pdf"
        );
        assert_eq!(Shelf::display_name(r"C:\Users\me\Photos\"), "Photos");
        assert_eq!(Shelf::display_name(r"D:\"), r"D:\");
        assert_eq!(Shelf::display_name("/home/me/Report.pdf"), "Report.pdf");
        assert_eq!(Shelf::display_name("/"), "/");
        assert_eq!(Shelf::display_name("D:file.txt"), "file.txt");
        assert_eq!(Shelf::display_name("/home/me/Übersicht.pdf"), "Übersicht.pdf");
    }

    #[test]
    fn add_deduplicates_within_same_batch() {
        let mut shelf = Vec::new();
        let added = Shelf::add_with(
            &mut shelf,
            [r"C:\dup.txt".to_string(), r"c:\DUP.TXT".to_string()],
            all,
        );
        assert_eq!(added, 1);
        assert_eq!(shelf, vec![r"C:\dup.txt"]);
    }
}

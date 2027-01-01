//! Drag and drop (C.27): the effect answered at once without asking the core, and the paths a finished drag took.

use std::path::{Path, PathBuf};

pub const DROPEFFECT_NONE: u32 = 0;
pub const DROPEFFECT_COPY: u32 = 1;

/// Copy if the data holds files and Holm's own drag is not running; never move or link, so a source never deletes its
/// file.
pub fn effect(has_files: bool, own_drag: bool) -> u32 {
    if has_files && !own_drag {
        DROPEFFECT_COPY
    } else {
        DROPEFFECT_NONE
    }
}

/// `taken` of `DropDone`: all paths if a target took them, else the paths that no longer exist.
pub fn taken(accepted: bool, paths: &[PathBuf], exists: impl Fn(&Path) -> bool) -> Vec<PathBuf> {
    paths
        .iter()
        .filter(|p| accepted || !exists(p))
        .cloned()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn effects() {
        assert_eq!(effect(true, false), DROPEFFECT_COPY);
        assert_eq!(effect(true, true), DROPEFFECT_NONE);
        assert_eq!(effect(false, false), DROPEFFECT_NONE);
    }

    #[test]
    fn taken_paths() {
        let p = vec![PathBuf::from("a"), PathBuf::from("b")];
        assert_eq!(taken(true, &p, |_| true), p);
        assert_eq!(
            taken(false, &p, |x| x == Path::new("a")),
            [PathBuf::from("b")]
        );
    }
}

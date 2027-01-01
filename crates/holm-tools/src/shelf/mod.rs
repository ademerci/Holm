//! The shelf (`tools.md` I1 to I4, TLA-028 to TLA-031): paths only, oldest first.

/// Items kept; chips shown.
pub const MAX_ITEMS: usize = 30;
pub const CHIPS: usize = 8;
pub const MAX_PATH: usize = 4096;

/// An answer of `PathExists` for one path.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Exists {
    Present { folder: bool },
    Missing,
    Unreachable,
}

/// Whether two paths are the same: on Windows each character by its simple upper-case form, on Linux exactly.
pub fn same(a: &str, b: &str, windows: bool) -> bool {
    if !windows {
        return a == b;
    }
    let up = |c: char| {
        let mut u = c.to_uppercase();
        match (u.next(), u.next()) {
            (Some(x), None) => x,
            _ => c, // no simple upper-case form
        }
    };
    a.chars().count() == b.chars().count() && a.chars().zip(b.chars()).all(|(x, y)| up(x) == up(y))
}

/// The line after an add (I1 step 3); the core writes the texts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AddLine {
    /// Nothing added, some path missing or blank.
    Missing,
    Already,
    /// "On the shelf" (n = 1) or "N items on the shelf", and whether old items left.
    Added {
        n: usize,
        oldest_left: bool,
    },
}

/// `ShelfAdd` once its `PathExists` answer is there (I1). Changes `shelf`; the total is `shelf.len()`.
pub fn add(shelf: &mut Vec<String>, checked: &[(String, Exists)], windows: bool) -> AddLine {
    let mut missing = false;
    let mut new: Vec<String> = Vec::new();
    for (p, e) in checked {
        if p.trim().is_empty() || *e == Exists::Missing {
            missing = true;
        } else if !shelf.iter().chain(&new).any(|q| same(p, q, windows)) {
            new.push(p.clone());
        }
    }
    if new.is_empty() {
        return if missing {
            AddLine::Missing
        } else {
            AddLine::Already
        };
    }
    let added = new.len();
    shelf.extend(new);
    let over = shelf.len().saturating_sub(MAX_ITEMS);
    shelf.drain(..over);
    AddLine::Added {
        n: added.min(shelf.len()),
        oldest_left: over > 0,
    }
}

/// The result of a check at start or after a refused drag: `Missing` items leave.
pub fn forget_missing(
    shelf: &mut Vec<String>,
    checked: &[(String, Exists)],
    windows: bool,
) -> bool {
    let before = shelf.len();
    shelf.retain(|p| {
        !checked
            .iter()
            .any(|(q, e)| *e == Exists::Missing && same(p, q, windows))
    });
    shelf.len() != before
}

/// An accepted drop removes exactly the dragged paths (I4).
pub fn remove(shelf: &mut Vec<String>, dragged: &[String], windows: bool) {
    shelf.retain(|p| !dragged.iter().any(|q| same(p, q, windows)));
}

/// The drag check (I4): `Missing` leave the shelf, `Unreachable` stay and are not dragged. Returns what to drag.
pub fn drag_check(
    shelf: &mut Vec<String>,
    checked: &[(String, Exists)],
    windows: bool,
) -> Vec<String> {
    forget_missing(shelf, checked, windows);
    checked
        .iter()
        .filter(|(p, e)| {
            matches!(e, Exists::Present { .. }) && shelf.iter().any(|q| same(p, q, windows))
        })
        .map(|(p, _)| p.clone())
        .collect()
}

/// The chip name (I2): trailing separators removed, the last part split at `\` and `/`; a drive shows as `D:\`.
pub fn name(path: &str) -> String {
    let t = path.trim_end_matches(['\\', '/']);
    let last = t.rsplit(['\\', '/']).next().unwrap_or(t);
    let b = last.as_bytes();
    if b.len() == 2 && b[0].is_ascii_alphabetic() && b[1] == b':' && !t.contains(['\\', '/']) {
        return format!("{last}\\");
    }
    if last.is_empty() {
        path.to_owned()
    } else {
        last.to_owned()
    }
}

/// The chips, newest first, and the number of items beyond them ("+N").
pub fn chips(shelf: &[String]) -> (Vec<&str>, usize) {
    let shown: Vec<&str> = shelf.iter().rev().take(CHIPS).map(String::as_str).collect();
    let more = shelf.len() - shown.len();
    (shown, more)
}

/// `ShelfOpen` refused at once (I3): a network path or one over 4096 characters.
pub fn refused_at_once(path: &str) -> bool {
    path.starts_with("\\\\") || path.chars().count() > MAX_PATH
}

#[cfg(test)]
mod tests {
    use super::*;

    fn here(p: &str) -> (String, Exists) {
        (p.into(), Exists::Present { folder: false })
    }

    #[test]
    fn thirty_plus_two_and_duplicates() {
        let mut s: Vec<String> = (0..30).map(|i| format!("/f{i}")).collect();
        let l = add(&mut s, &[here("/n1"), here("/n2")], false);
        assert_eq!(
            l,
            AddLine::Added {
                n: 2,
                oldest_left: true
            }
        );
        assert_eq!((s.len(), s[0].as_str(), s[29].as_str()), (30, "/f2", "/n2"));
        assert_eq!(add(&mut s, &[here("/n1")], false), AddLine::Already);
        assert_eq!(
            add(
                &mut s,
                &[
                    ("  ".into(), Exists::Missing),
                    ("/gone".into(), Exists::Missing)
                ],
                false
            ),
            AddLine::Missing
        );
        // Unreachable ones are kept; a path twice in one add counts once.
        let mut s = Vec::new();
        let l = add(
            &mut s,
            &[
                ("/usb/a".into(), Exists::Unreachable),
                here("/b"),
                here("/b"),
            ],
            false,
        );
        assert_eq!(
            (l, s.len()),
            (
                AddLine::Added {
                    n: 2,
                    oldest_left: false
                },
                2
            )
        );
    }

    #[test]
    fn letter_case_per_system() {
        let mut s = Vec::new();
        add(&mut s, &[here("/d/a.txt"), here("/d/A.txt")], false);
        assert_eq!(s.len(), 2);
        let mut w = vec![r"C:\a.txt".to_owned()];
        assert_eq!(add(&mut w, &[here(r"C:\A.TXT")], true), AddLine::Already);
        // Dropping `a.txt` out leaves `A.txt` on Linux.
        remove(&mut s, &["/d/a.txt".into()], false);
        assert_eq!(s, ["/d/A.txt"]);
        assert!(!same("straße", "STRASSE", true) && same("ä", "Ä", true));
    }

    #[test]
    fn row_names_and_start_check() {
        let s: Vec<String> = (0..10).map(|i| format!("/f{i}")).collect();
        let (shown, more) = chips(&s);
        assert_eq!((shown.len(), shown[0], more), (8, "/f9", 2));
        assert_eq!(name(r"C:\Users\me\Photos\"), "Photos");
        assert_eq!(name(r"D:\"), r"D:\");
        assert_eq!(name("/home/me/report.pdf"), "report.pdf");
        assert_eq!(name("a/b\\c"), "c");
        let mut s = vec!["/gone".to_owned(), "/usb/x".to_owned(), "/here".to_owned()];
        forget_missing(
            &mut s,
            &[
                ("/gone".into(), Exists::Missing),
                ("/usb/x".into(), Exists::Unreachable),
                here("/here"),
            ],
            false,
        );
        assert_eq!(s, ["/usb/x", "/here"]);
    }

    #[test]
    fn drag_off_keeps_unplugged() {
        let mut s = vec!["/usb/x".to_owned(), "/a".to_owned(), "/gone".to_owned()];
        let d = drag_check(
            &mut s,
            &[
                ("/usb/x".into(), Exists::Unreachable),
                here("/a"),
                ("/gone".into(), Exists::Missing),
            ],
            false,
        );
        assert_eq!(d, ["/a"]);
        remove(&mut s, &d, false);
        assert_eq!(s, ["/usb/x"]);
        assert!(refused_at_once(r"\\server\share\f.txt"));
        assert!(refused_at_once(&"a".repeat(4097)) && !refused_at_once(&"a".repeat(4096)));
    }
}

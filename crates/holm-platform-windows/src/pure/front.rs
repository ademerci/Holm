//! What is in front (WIN-005, WIN-011, C.3).

use std::collections::HashMap;

use holm_platform::Rect;

/// The program name: the file name without folder and without `.exe`, such as `chrome`.
pub fn program_name(image_path: &str) -> String {
    let file = image_path.rsplit(['\\', '/']).next().unwrap_or("");
    match file.len().checked_sub(4) {
        Some(n) if file.is_char_boundary(n) && file[n..].eq_ignore_ascii_case(".exe") => {
            file[..n].to_string()
        }
        _ => file.to_string(),
    }
}

/// `fullscreen` holds only if all three hold. `shell_state` is `SHQueryUserNotificationState`, `None` without an answer.
pub fn fullscreen(
    shell_state: Option<i32>,
    program: &str,
    window: Rect,
    notch_monitor: Rect,
    same_monitor: bool,
) -> bool {
    matches!(shell_state, Some(2..=4))
        && !program.eq_ignore_ascii_case("explorer")
        && same_monitor
        && window.x <= notch_monitor.x
        && window.y <= notch_monitor.y
        && window.x + window.width >= notch_monitor.x + notch_monitor.width
        && window.y + window.height >= notch_monitor.y + notch_monitor.height
}

pub fn overlaps(a: Rect, b: Rect) -> bool {
    a.x < b.x + b.width && b.x < a.x + a.width && a.y < b.y + b.height && b.y < a.y + a.height
}

/// One window above the notch in z-order, as the walk reads it.
#[derive(Clone, Copy, Debug)]
pub struct Above {
    pub visible: bool,
    pub cloaked: bool,
    pub own: bool,
    pub rect: Rect,
}

/// Covered: the first visible, uncloaked, foreign, overlapping window of at most 1000; an unreadable notch is covered.
pub fn covered(notch: Option<Rect>, above: impl IntoIterator<Item = Above>) -> bool {
    let Some(n) = notch else { return true };
    above
        .into_iter()
        .take(1000)
        .any(|w| w.visible && !w.cloaked && !w.own && overlaps(w.rect, n))
}

/// Program names by process id **and** creation time, so a reused id never gives an old name.
#[derive(Debug, Default)]
pub struct Names(HashMap<(u32, u64), String>);

impl Names {
    pub fn get(&mut self, pid: u32, created: u64, read: impl FnOnce() -> Option<String>) -> String {
        if self.0.len() > 512 {
            self.0.clear();
        }
        self.0
            .entry((pid, created))
            .or_insert_with(|| read().map(|p| program_name(&p)).unwrap_or_default())
            .clone()
    }
}

/// The last value sent; a value equal to it is not news (`FrontWindow`, `ReducedMotion`).
#[derive(Debug)]
pub struct Last<T>(Option<T>);

impl<T> Default for Last<T> {
    fn default() -> Self {
        Last(None)
    }
}

impl<T: PartialEq + Clone> Last<T> {
    pub fn changed(&mut self, v: T) -> Option<T> {
        (self.0.as_ref() != Some(&v)).then(|| {
            self.0 = Some(v.clone());
            v
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_changed_value_is_news() {
        let mut l = Last::default();
        assert_eq!(l.changed(true), Some(true));
        assert_eq!(l.changed(true), None);
        assert_eq!(l.changed(false), Some(false));
    }

    const MON: Rect = Rect {
        x: 0,
        y: 0,
        width: 1920,
        height: 1080,
    };

    #[test]
    fn names() {
        assert_eq!(
            program_name("C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe"),
            "chrome"
        );
        assert_eq!(program_name("C:\\x\\Game.EXE"), "Game");
        assert_eq!(program_name(""), "");
    }

    #[test]
    fn fullscreen_rule_table() {
        for state in [2, 3, 4] {
            assert!(fullscreen(Some(state), "game", MON, MON, true), "{state}");
            assert!(!fullscreen(Some(state), "explorer", MON, MON, true));
            assert!(!fullscreen(
                Some(state),
                "game",
                Rect { width: 1000, ..MON },
                MON,
                true
            ));
            assert!(!fullscreen(Some(state), "game", MON, MON, false));
        }
        for state in [1, 5, 6, 7, 0] {
            assert!(!fullscreen(Some(state), "game", MON, MON, true), "{state}");
        }
        assert!(!fullscreen(None, "game", MON, MON, true));
    }

    #[test]
    fn a_reused_process_id_gives_the_new_name() {
        let mut n = Names::default();
        assert_eq!(n.get(42, 1, || Some("C:\\a\\old.exe".into())), "old");
        assert_eq!(n.get(42, 1, || Some("C:\\a\\never.exe".into())), "old");
        assert_eq!(n.get(42, 2, || Some("C:\\a\\new.exe".into())), "new");
        assert_eq!(n.get(7, 1, || None), "");
    }

    #[test]
    fn cover_walk() {
        let n = Rect {
            x: 700,
            y: 0,
            width: 560,
            height: 200,
        };
        let w = |visible, cloaked, own, x| Above {
            visible,
            cloaked,
            own,
            rect: Rect {
                x,
                y: 0,
                width: 300,
                height: 300,
            },
        };
        assert!(!covered(
            Some(n),
            [
                w(false, false, false, 700),
                w(true, true, false, 700),
                w(true, false, true, 700),
                w(true, false, false, 0)
            ]
        ));
        assert!(covered(Some(n), [w(true, false, false, 800)]));
        assert!(covered(None, []));
    }
}

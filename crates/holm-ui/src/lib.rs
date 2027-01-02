//! `holm-ui`: the widget set of `docs/design/widgets-and-text.md` (package 3.3 of `docs/waves.md`).
//!
//! The state machines S1 (pointer), S2 (focus) and S3 (composition), the widget rules that take numbers from the
//! design (switch knob, battery, equaliser, slider), the password field, the UI deadlines, the language choice of
//! step 1, the drawing of the widgets with `vello_cpu`, the reader tree as `accesskit` data, menus and text field logic.
//! `reader` attaches `accesskit_winit` to the program's windows (6.1); text fields use `parley`'s `PlainEditor`
//! (`docs/findings-pkg-3-3.md`). `motion` holds the animations the UI runs itself (`motion.md` M7.4, M10).

pub mod a11y;
pub mod compose;
pub mod decor;
pub mod focus;
pub mod fonts;
pub mod hub;
pub mod lang;
pub mod look;
pub mod menu;
pub mod motion;
pub mod paint;
pub mod password;
pub mod pointer;
pub mod reader;
pub mod text;
pub mod widgets;

use std::time::{Duration, Instant};

/// Tooltip and submenu delay (Limits, *proposal*).
pub const REST_DELAY: Duration = Duration::from_millis(400);
/// Caret blink half period (Limits).
pub const CARET_BLINK: Duration = Duration::from_millis(500);

/// The three delays `holm-ui` owns (*UI deadlines*). Each is `None` while it does not run.
#[derive(Debug, Default, Clone, Copy)]
pub struct Deadlines {
    /// The pointer started to rest on a control with a tooltip.
    pub tooltip_rest: Option<Instant>,
    /// The pointer started to rest on a submenu entry.
    pub submenu_rest: Option<Instant>,
    /// The last caret toggle, key or click of a focused text field.
    pub caret: Option<Instant>,
}

impl Deadlines {
    /// The earliest moment the event loop must wake `holm-ui` again; `None` at rest.
    pub fn next_deadline(&self) -> Option<Instant> {
        [
            self.tooltip_rest.map(|t| t + REST_DELAY),
            self.submenu_rest.map(|t| t + REST_DELAY),
            self.caret.map(|t| t + CARET_BLINK),
        ]
        .into_iter()
        .flatten()
        .min()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_deadline_at_rest_and_earliest_wins() {
        assert_eq!(Deadlines::default().next_deadline(), None);
        let t = Instant::now();
        let d = Deadlines {
            tooltip_rest: Some(t),
            submenu_rest: None,
            caret: Some(t),
        };
        assert_eq!(d.next_deadline(), Some(t + REST_DELAY));
    }
}

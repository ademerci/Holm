//! Table S1: pointer state of a button, row, pill, switch, check box, choice, chip or slider (DSN-033, DSN-034).

/// Events E1..E8 of S1. E7 is split: the view update disables the widget, or enables it again.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ev {
    Enter,
    Leave,
    Press,
    ReleaseInside,
    ReleaseOutside,
    LostPointer,
    Disable,
    /// The view update enables a disabled widget; `inside` says where the pointer is.
    Enable {
        inside: bool,
    },
    OtherButton,
}

/// States of S1. `Pressed` remembers whether the pointer is inside (drawn pressed) or not (drawn as hover).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Idle,
    Hover,
    Pressed { inside: bool },
    Dragging,
    Disabled,
}

/// What a transition does besides changing the state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Out {
    None,
    /// The widget acts once (a click).
    Act,
    /// A press was cancelled: no intent.
    Cancel,
    /// A slider drag started: the press value is sent.
    DragStart,
    /// A slider drag ended: the value is sent as final.
    DragEnd,
}

/// One S1 transition. `slider` turns a press into a drag.
pub fn step(s: State, e: Ev, slider: bool) -> (State, Out) {
    use {Ev::*, State::*};
    match (s, e) {
        (Disabled, Enable { inside }) => (if inside { Hover } else { Idle }, Out::None),
        (Disabled, _) => (Disabled, Out::None),
        (_, Enable { .. }) => (s, Out::None),
        (Idle | Hover, Enter) => (Hover, Out::None),
        (Idle | Hover, Leave | LostPointer) => (Idle, Out::None),
        (Idle | Hover, Press) if slider => (Dragging, Out::DragStart),
        (Idle | Hover, Press) => (Pressed { inside: true }, Out::None),
        (Idle | Hover, ReleaseInside | ReleaseOutside | OtherButton) => (s, Out::None),
        (Idle | Hover, Disable) => (Disabled, Out::None),
        (Pressed { .. }, Enter) => (Pressed { inside: true }, Out::None),
        (Pressed { .. }, Leave) => (Pressed { inside: false }, Out::None),
        (Pressed { .. }, Press | OtherButton) => (s, Out::None),
        (Pressed { .. }, ReleaseInside) => (Hover, Out::Act),
        (Pressed { .. }, ReleaseOutside | LostPointer) => (Idle, Out::Cancel),
        (Pressed { .. }, Disable) => (Disabled, Out::Cancel),
        (Dragging, Enter | Leave | Press | OtherButton) => (Dragging, Out::None),
        (Dragging, ReleaseInside) => (Hover, Out::DragEnd),
        (Dragging, ReleaseOutside | LostPointer) => (Idle, Out::DragEnd),
        (Dragging, Disable) => (Disabled, Out::DragEnd),
    }
}

/// A report of a slider drag: the value, whether it is final, and (on the final one) whether the pointer moved.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Report {
    pub value: f32,
    pub is_final: bool,
    pub moved: bool,
}

/// A slider (DSN-034): S1 plus the drag's own value. A volume slider with `level: None` is created disabled.
#[derive(Debug, Clone)]
pub struct Slider {
    pub state: State,
    pub left: f32,
    pub width: f32,
    press_value: f32,
    last: f32,
    moved: bool,
}

impl Slider {
    pub fn new(left: f32, width: f32, enabled: bool) -> Self {
        let state = if enabled {
            State::Idle
        } else {
            State::Disabled
        };
        Self {
            state,
            left,
            width,
            press_value: 0.0,
            last: 0.0,
            moved: false,
        }
    }

    /// `clamp((x - left) / width, 0, 1)`.
    pub fn value_at(&self, x: f32) -> f32 {
        if self.width <= 0.0 {
            0.0
        } else {
            ((x - self.left) / self.width).clamp(0.0, 1.0)
        }
    }

    /// The value the bar shows: the drag's own while dragging, else the view's.
    pub fn shown(&self, view: f32) -> f32 {
        if self.state == State::Dragging {
            self.last
        } else {
            view
        }
    }

    /// An S1 event at pointer x; returns the report it sends, if any.
    pub fn event(&mut self, e: Ev, x: f32) -> Option<Report> {
        let (next, out) = step(self.state, e, true);
        self.state = next;
        match out {
            Out::DragStart => {
                let v = self.value_at(x);
                (self.press_value, self.last, self.moved) = (v, v, false);
                Some(Report {
                    value: v,
                    is_final: false,
                    moved: false,
                })
            }
            // Release reports where it was let go; a lost pointer or a disable sends the last value.
            Out::DragEnd => {
                if matches!(e, Ev::ReleaseInside | Ev::ReleaseOutside) {
                    self.track(x);
                }
                Some(Report {
                    value: self.last,
                    is_final: true,
                    moved: self.moved,
                })
            }
            _ => None,
        }
    }

    /// A pointer move; reports a changed value while dragging (the pointer is captured, so outside counts too).
    pub fn move_to(&mut self, x: f32) -> Option<Report> {
        if self.state != State::Dragging {
            return None;
        }
        let before = self.last;
        self.track(x);
        (self.last != before).then_some(Report {
            value: self.last,
            is_final: false,
            moved: false,
        })
    }

    fn track(&mut self, x: f32) {
        self.last = self.value_at(x);
        if self.last != self.press_value {
            self.moved = true;
        }
    }

    /// A reader's `SetValue`, `Increment` or `Decrement` (6.6): one final value, as a click without a move.
    pub fn reader_value(&self, v: f32) -> Option<Report> {
        (self.state != State::Disabled).then_some(Report {
            value: v.clamp(0.0, 1.0),
            is_final: true,
            moved: false,
        })
    }
}

/// Reader step of `Increment` and `Decrement`, and of Left and Right in the notch (6.6, 7.6).
pub const READER_STEP: f32 = 0.05;

#[cfg(test)]
mod tests {
    use super::{Ev::*, Out, State::*, *};

    const EVENTS: [Ev; 10] = [
        Enter,
        Leave,
        Press,
        ReleaseInside,
        ReleaseOutside,
        LostPointer,
        Disable,
        Enable { inside: true },
        Enable { inside: false },
        OtherButton,
    ];

    type Row = (State, bool, [(State, Out); 10]);

    /// T4: every cell of S1, written out as the table says it.
    #[test]
    fn t4_every_cell_of_s1() {
        let p = Pressed { inside: true };
        let rows: [Row; 6] = [
            (
                Idle,
                false,
                [
                    (Hover, Out::None),
                    (Idle, Out::None),
                    (p, Out::None),
                    (Idle, Out::None),
                    (Idle, Out::None),
                    (Idle, Out::None),
                    (Disabled, Out::None),
                    (Idle, Out::None),
                    (Idle, Out::None),
                    (Idle, Out::None),
                ],
            ),
            (
                Idle,
                true,
                [
                    (Hover, Out::None),
                    (Idle, Out::None),
                    (Dragging, Out::DragStart),
                    (Idle, Out::None),
                    (Idle, Out::None),
                    (Idle, Out::None),
                    (Disabled, Out::None),
                    (Idle, Out::None),
                    (Idle, Out::None),
                    (Idle, Out::None),
                ],
            ),
            (
                Hover,
                false,
                [
                    (Hover, Out::None),
                    (Idle, Out::None),
                    (p, Out::None),
                    (Hover, Out::None),
                    (Hover, Out::None),
                    (Idle, Out::None),
                    (Disabled, Out::None),
                    (Hover, Out::None),
                    (Hover, Out::None),
                    (Hover, Out::None),
                ],
            ),
            (
                p,
                false,
                [
                    (p, Out::None),
                    (Pressed { inside: false }, Out::None),
                    (p, Out::None),
                    (Hover, Out::Act),
                    (Idle, Out::Cancel),
                    (Idle, Out::Cancel),
                    (Disabled, Out::Cancel),
                    (p, Out::None),
                    (p, Out::None),
                    (p, Out::None),
                ],
            ),
            (
                Dragging,
                true,
                [
                    (Dragging, Out::None),
                    (Dragging, Out::None),
                    (Dragging, Out::None),
                    (Hover, Out::DragEnd),
                    (Idle, Out::DragEnd),
                    (Idle, Out::DragEnd),
                    (Disabled, Out::DragEnd),
                    (Dragging, Out::None),
                    (Dragging, Out::None),
                    (Dragging, Out::None),
                ],
            ),
            (
                Disabled,
                false,
                [
                    (Disabled, Out::None),
                    (Disabled, Out::None),
                    (Disabled, Out::None),
                    (Disabled, Out::None),
                    (Disabled, Out::None),
                    (Disabled, Out::None),
                    (Disabled, Out::None),
                    (Hover, Out::None),
                    (Idle, Out::None),
                    (Disabled, Out::None),
                ],
            ),
        ];
        for (s, slider, want) in rows {
            for (e, w) in EVENTS.iter().zip(want) {
                assert_eq!(step(s, *e, slider), w, "{s:?} {e:?} slider={slider}");
            }
        }
        // Hover with a slider starts a drag too.
        assert_eq!(step(Hover, Press, true), (Dragging, Out::DragStart));
    }

    #[test]
    fn t4_slider_drag_25_to_60() {
        let mut s = Slider::new(0.0, 100.0, true);
        assert_eq!(s.event(Enter, 25.0), None);
        assert_eq!(
            s.event(Press, 25.0),
            Some(Report {
                value: 0.25,
                is_final: false,
                moved: false
            })
        );
        let mut seen = vec![];
        for x in [30.0, 40.0, 40.0, 50.0, 60.0] {
            seen.extend(s.move_to(x).map(|r| r.value));
        }
        assert_eq!(seen, vec![0.30, 0.40, 0.50, 0.60]);
        assert_eq!(s.shown(0.9), 0.60);
        let end = s.event(ReleaseInside, 60.0).unwrap();
        assert_eq!(
            end,
            Report {
                value: 0.60,
                is_final: true,
                moved: true
            }
        );
        assert_eq!(s.shown(0.9), 0.9);
    }

    #[test]
    fn slider_click_without_move_and_lost_capture() {
        let mut s = Slider::new(10.0, 100.0, true);
        s.event(Press, 60.0);
        assert_eq!(
            s.event(ReleaseInside, 60.0),
            Some(Report {
                value: 0.5,
                is_final: true,
                moved: false
            })
        );
        s.event(Press, 60.0);
        s.move_to(500.0); // outside: clamped, drag goes on
        assert_eq!(
            s.event(LostPointer, 0.0),
            Some(Report {
                value: 1.0,
                is_final: true,
                moved: true
            })
        );
        assert!(Slider::new(0.0, 100.0, false).reader_value(0.3).is_none());
        assert_eq!(
            Slider::new(0.0, 100.0, true)
                .reader_value(1.4)
                .unwrap()
                .value,
            1.0
        );
    }

    #[test]
    fn t4_button_press_and_release_outside_sends_nothing() {
        let (s, o) = step(Hover, Press, false);
        assert_eq!(o, Out::None);
        let (s, o) = step(s, Leave, false);
        assert_eq!((s, o), (Pressed { inside: false }, Out::None));
        assert_eq!(step(s, ReleaseOutside, false), (Idle, Out::Cancel));
    }
}

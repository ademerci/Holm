//! Table S2: focus of a window (HUB-030, 7.1 to 7.6). Controls are ids in focus order; the caller passes the
//! current order of enabled, visible stops (7.1 skips the others).

/// Where the focus came from; the ring is drawn only for `Keyboard` (7.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Pointer,
    Keyboard,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Question {
    stops: Vec<u32>,
    card: u32,
    remembered: Option<(u32, Kind)>,
}

/// The focus of one window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Focus {
    pub current: Option<(u32, Kind)>,
    window_focused: bool,
    question: Option<Question>,
}

impl Default for Focus {
    fn default() -> Self {
        Self {
            current: None,
            window_focused: true,
            question: None,
        }
    }
}

fn neighbour(order: &[u32], c: Option<u32>, back: bool) -> Option<u32> {
    let n = order.len();
    let at = c.and_then(|c| order.iter().position(|x| *x == c));
    let i = match (at, back) {
        (None, false) => 0,
        (None, true) => n.checked_sub(1)?,
        (Some(i), false) => (i + 1) % n,
        (Some(i), true) => (i + n - 1) % n,
    };
    order.get(i).copied()
}

impl Focus {
    /// Whether the focus ring is drawn now (7.3, F7).
    pub fn ring_visible(&self) -> bool {
        self.window_focused && matches!(self.current, Some((_, Kind::Keyboard)))
    }

    /// Whether a question card holds the focus.
    pub fn in_question(&self) -> bool {
        self.question.is_some()
    }

    /// F1: Tab (`back` = Shift+Tab), wrapping. Inside a question it stays among the question's stops.
    pub fn tab(&mut self, order: &[u32], back: bool) {
        let scope = self.question.as_ref().map_or(order, |q| &q.stops);
        let c = self.current.map(|(c, _)| c);
        if let Some(n) = neighbour(scope, c, back) {
            self.current = Some((n, Kind::Keyboard));
        }
    }

    /// F2: a left press on focusable control `id`; outside an open question it is ignored.
    pub fn press(&mut self, id: u32) {
        if let Some(q) = &self.question
            && !q.stops.contains(&id)
            && q.card != id
        {
            return;
        }
        self.current = Some((id, Kind::Pointer));
    }

    /// F8: a press on empty space or on a control that takes no focus: the focus stays.
    pub fn press_elsewhere(&mut self) {}

    /// F3: the page changed; `start` is the control the page names, else the first of `order`.
    pub fn page_change(&mut self, order: &[u32], start: Option<u32>, by_key: bool) {
        if self.question.is_some() {
            return;
        }
        let kind = if by_key {
            Kind::Keyboard
        } else {
            Kind::Pointer
        };
        self.current = start.or_else(|| order.first().copied()).map(|c| (c, kind));
    }

    /// F4: a question opens with its buttons, its safe button (7.4) and the card's own id.
    pub fn open_question(&mut self, stops: Vec<u32>, safe: Option<u32>, card: u32) {
        if self.question.is_some() {
            return;
        }
        let kind = match self.current {
            Some((_, Kind::Keyboard)) => Kind::Keyboard,
            _ => Kind::Pointer,
        };
        let remembered = self.current;
        self.current = Some((safe.unwrap_or(card), kind));
        self.question = Some(Question {
            stops,
            card,
            remembered,
        });
    }

    /// F5: the question closes; the focus goes back to what was remembered, or to the first of the page.
    pub fn close_question(&mut self, order: &[u32]) {
        let Some(q) = self.question.take() else {
            return;
        };
        self.current = match q.remembered {
            Some((c, k)) if order.contains(&c) => Some((c, k)),
            _ => order.first().map(|c| (*c, Kind::Pointer)),
        };
    }

    /// F6: the focused control vanished. `old` is the order it stood in, `new` the order now; the focus goes to
    /// the next control after its place (inside a question: next inside the question).
    pub fn vanished(&mut self, old: &[u32], new: &[u32]) {
        let Some((c, kind)) = self.current else {
            return;
        };
        if new.contains(&c) {
            return;
        }
        let after = old
            .iter()
            .skip_while(|x| **x != c)
            .skip(1)
            .find(|x| new.contains(x));
        let next = after.or_else(|| new.first()).copied();
        if let Some(q) = &mut self.question {
            q.stops = new.to_vec();
        }
        self.current = next.map(|n| (n, kind));
    }

    /// F7: the window gains or loses system focus; the focus is kept, the ring hides while unfocused.
    pub fn window_focus(&mut self, focused: bool) {
        self.window_focused = focused;
    }
}

#[cfg(test)]
mod tests {
    use super::{Kind::*, *};

    const PAGE: [u32; 4] = [1, 2, 3, 4];

    fn at(c: u32, k: Kind) -> Focus {
        Focus {
            current: Some((c, k)),
            ..Focus::default()
        }
    }

    #[test]
    fn t4_s2_from_none() {
        let mut f = Focus::default();
        f.tab(&PAGE, false);
        assert_eq!(f.current, Some((1, Keyboard)));
        let mut f = Focus::default();
        f.tab(&PAGE, true);
        assert_eq!(f.current, Some((4, Keyboard)));
        let mut f = Focus::default();
        f.press(3);
        assert_eq!(f.current, Some((3, Pointer)));
        let mut f = Focus::default();
        f.page_change(&PAGE, None, false);
        assert_eq!(f.current, Some((1, Pointer)));
        let mut f = Focus::default();
        f.open_question(vec![10, 11], Some(11), 9);
        assert_eq!(f.current, Some((11, Pointer)));
        for ev in [0, 1, 2, 3] {
            let mut f = Focus::default();
            match ev {
                0 => f.close_question(&PAGE),
                1 => f.vanished(&PAGE, &PAGE[1..]),
                2 => f.window_focus(false),
                _ => f.press_elsewhere(),
            }
            assert_eq!(f.current, None);
        }
    }

    #[test]
    fn t4_s2_from_pointer_and_keyboard() {
        for k in [Pointer, Keyboard] {
            let mut f = at(4, k);
            f.tab(&PAGE, false);
            assert_eq!(f.current, Some((1, Keyboard)), "wraps");
            let mut f = at(2, k);
            f.press(3);
            assert_eq!(f.current, Some((3, Pointer)));
            let mut f = at(2, k);
            f.page_change(&PAGE, Some(4), true);
            assert_eq!(f.current, Some((4, Keyboard)));
            let mut f = at(2, k);
            f.open_question(vec![10, 11], None, 9);
            assert_eq!(f.current, Some((9, k)), "no safe button: the card");
            f.close_question(&PAGE);
            assert_eq!(f.current, Some((2, k)), "remembered");
            let mut f = at(2, k);
            f.close_question(&PAGE);
            assert_eq!(f.current, Some((2, k)), "F5 without a question: stays");
            let mut f = at(2, k);
            f.vanished(&PAGE, &[1, 3, 4]);
            assert_eq!(f.current, Some((3, k)));
            let mut f = at(2, k);
            f.window_focus(false);
            assert_eq!(f.current, Some((2, k)));
            assert!(!f.ring_visible());
            f.window_focus(true);
            assert_eq!(f.ring_visible(), k == Keyboard);
            let mut f = at(2, k);
            f.press_elsewhere();
            assert_eq!(f.current, Some((2, k)));
        }
    }

    #[test]
    fn t4_s2_inside_a_question() {
        let mut f = at(2, Keyboard);
        f.open_question(vec![10, 11, 12], Some(12), 9);
        f.tab(&PAGE, false);
        assert_eq!(f.current, Some((10, Keyboard)), "wraps inside");
        f.press(3);
        assert_eq!(f.current, Some((10, Keyboard)), "outside ignored");
        f.press(11);
        assert_eq!(f.current, Some((11, Pointer)));
        f.page_change(&PAGE, None, true);
        assert_eq!(f.current, Some((11, Pointer)), "F3 ignored");
        f.open_question(vec![20], None, 19);
        assert_eq!(f.current, Some((11, Pointer)), "one question at a time");
        f.vanished(&[10, 11, 12], &[10, 12]);
        assert_eq!(f.current, Some((12, Pointer)));
        f.window_focus(false);
        assert_eq!(f.current, Some((12, Pointer)));
        f.window_focus(true);
        // Remembered control gone: first of page.
        f.close_question(&[1, 3]);
        assert_eq!(f.current, Some((1, Pointer)));
        // Card focused, Tab goes to the first button.
        let mut f = Focus::default();
        f.open_question(vec![10, 11], None, 9);
        f.tab(&PAGE, false);
        assert_eq!(f.current, Some((10, Keyboard)));
    }

    /// T10 (as data): Tab through a hub order reaches every sidebar entry.
    #[test]
    fn t10_tab_reaches_every_stop() {
        let order: Vec<u32> = (100..112).collect();
        let mut f = Focus::default();
        let mut seen = vec![];
        for _ in 0..order.len() {
            f.tab(&order, false);
            seen.push(f.current.unwrap().0);
        }
        assert_eq!(seen, order);
    }
}

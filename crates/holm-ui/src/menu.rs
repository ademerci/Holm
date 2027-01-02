//! Menus (step 4, *Menus*): the `Popups` trait the program implements, and walking a menu by keys.

/// What kind of popup window is wanted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PopupKind {
    Menu,
    Panel,
    Tooltip,
}

/// Rectangle of the anchor in screen coordinates: x, y, width, height.
pub type Anchor = (f32, f32, f32, f32);

/// `holm-ui` cannot make windows; the program does. `open` returns the new window still hidden, or `None` when it
/// cannot be made (then nothing opens; the program logs `HM-UI-POPUP`).
pub trait Popups {
    type Id: Copy + Eq;
    fn open(
        &mut self,
        kind: PopupKind,
        owner: Self::Id,
        anchor: Anchor,
        size: (f32, f32),
    ) -> Option<Self::Id>;
    fn show(&mut self, id: Self::Id);
    fn close(&mut self, id: Self::Id);
}

/// One entry of a menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Entry {
    Item {
        label: String,
        enabled: bool,
        sub: Vec<Entry>,
    },
    Separator,
}

impl Entry {
    pub fn item(label: &str) -> Self {
        Entry::Item {
            label: label.into(),
            enabled: true,
            sub: Vec::new(),
        }
    }
    fn takes_focus(&self) -> bool {
        matches!(self, Entry::Item { enabled: true, .. })
    }
    fn sub(&self) -> &[Entry] {
        match self {
            Entry::Item { sub, .. } => sub,
            Entry::Separator => &[],
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    Up,
    Down,
    Home,
    End,
    Left,
    Right,
    Enter,
    Space,
    Escape,
}

/// What a key did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Out {
    None,
    /// A submenu at this depth opens (the program is asked through `Popups::open`).
    Opened(usize),
    /// The menu at this depth closes (Escape closes one level).
    Closed(usize),
    /// The entry at this path was picked; every menu closes.
    Picked(Vec<usize>),
}

/// The open menu and its open submenus; keys go to the deepest (step 4).
#[derive(Debug, Clone)]
pub struct MenuWalk {
    root: Vec<Entry>,
    /// Highlighted index per open level.
    path: Vec<Option<usize>>,
}

fn step(entries: &[Entry], from: Option<usize>, back: bool) -> Option<usize> {
    let n = entries.len();
    let start = from.unwrap_or(if back { 0 } else { n.wrapping_sub(1) });
    (1..=n)
        .map(|k| {
            if back {
                (start + n * 2 - k) % n
            } else {
                (start + k) % n
            }
        })
        .find(|&i| entries[i].takes_focus())
}

impl MenuWalk {
    pub fn new(root: Vec<Entry>) -> Self {
        Self {
            root,
            path: vec![None],
        }
    }

    fn level(&self, depth: usize) -> &[Entry] {
        let mut e: &[Entry] = &self.root;
        for i in self.path[..depth].iter() {
            e = e[i.expect("an open submenu has a highlighted parent")].sub();
        }
        e
    }

    /// Depth of the deepest open menu (0 = the menu itself).
    pub fn depth(&self) -> usize {
        self.path.len() - 1
    }

    pub fn highlighted(&self) -> Option<usize> {
        *self.path.last().unwrap()
    }

    pub fn key(&mut self, k: Key) -> Out {
        let d = self.depth();
        let entries = self.level(d);
        let at = self.highlighted();
        let first = step(entries, None, false);
        let last = step(entries, None, true);
        let has_sub = at.is_some_and(|i| entries[i].takes_focus() && !entries[i].sub().is_empty());
        match k {
            Key::Down => self.path[d] = step(entries, at, false),
            Key::Up => self.path[d] = step(entries, at, true),
            Key::Home => self.path[d] = first,
            Key::End => self.path[d] = last,
            Key::Right | Key::Enter if has_sub => {
                let sub_first = step(entries[at.unwrap()].sub(), None, false);
                self.path.push(sub_first);
                return Out::Opened(d + 1);
            }
            Key::Enter | Key::Space => {
                if let Some(i) = at.filter(|&i| entries[i].takes_focus()) {
                    let mut p: Vec<usize> = self.path[..d].iter().map(|x| x.unwrap()).collect();
                    p.push(i);
                    self.path.truncate(1);
                    return Out::Picked(p);
                }
            }
            Key::Left if d > 0 => {
                self.path.pop();
                return Out::Closed(d);
            }
            Key::Escape => {
                if d > 0 {
                    self.path.pop();
                }
                return Out::Closed(d);
            }
            Key::Left | Key::Right => {}
        }
        Out::None
    }
}

/// The program's `close_menus()` for the effect `CloseMenu`: closes every open popup, deepest first.
pub fn close_menus<P: Popups>(popups: &mut P, open: &mut Vec<P::Id>) {
    while let Some(id) = open.pop() {
        popups.close(id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn menu() -> Vec<Entry> {
        vec![
            Entry::item("Copy"),
            Entry::Separator,
            Entry::Item {
                label: "Heart".into(),
                enabled: false,
                sub: vec![],
            },
            Entry::Item {
                label: "React".into(),
                enabled: true,
                sub: vec![Entry::item("Like"), Entry::item("Laugh")],
            },
            Entry::item("Delete"),
        ]
    }

    #[test]
    fn t16_menu_walked_by_keys() {
        let mut m = MenuWalk::new(menu());
        m.key(Key::Down);
        assert_eq!(m.highlighted(), Some(0));
        m.key(Key::Down);
        assert_eq!(
            m.highlighted(),
            Some(3),
            "separator and disabled entry are skipped"
        );
        m.key(Key::Down);
        m.key(Key::Down);
        assert_eq!(m.highlighted(), Some(0), "wraps");
        m.key(Key::Up);
        assert_eq!(m.highlighted(), Some(4), "wraps back");
        m.key(Key::Home);
        assert_eq!(m.highlighted(), Some(0));
        m.key(Key::End);
        assert_eq!(m.highlighted(), Some(4));
        m.key(Key::Up);
        assert_eq!(m.key(Key::Right), Out::Opened(1));
        assert_eq!(m.highlighted(), Some(0));
        m.key(Key::Down);
        assert_eq!(m.key(Key::Left), Out::Closed(1));
        assert_eq!((m.depth(), m.highlighted()), (0, Some(3)));
        assert_eq!(m.key(Key::Enter), Out::Opened(1));
        m.key(Key::Down);
        assert_eq!(m.key(Key::Space), Out::Picked(vec![3, 1]));
        let mut m = MenuWalk::new(menu());
        m.key(Key::Down);
        assert_eq!(m.key(Key::Enter), Out::Picked(vec![0]));
        assert_eq!(MenuWalk::new(menu()).key(Key::Escape), Out::Closed(0));
    }

    struct Fake(Vec<String>, u32);
    impl Popups for Fake {
        type Id = u32;
        fn open(&mut self, k: PopupKind, owner: u32, _: Anchor, _: (f32, f32)) -> Option<u32> {
            self.1 += 1;
            self.0.push(format!("open {k:?} of {owner} as {}", self.1));
            Some(self.1)
        }
        fn show(&mut self, id: u32) {
            self.0.push(format!("show {id}"));
        }
        fn close(&mut self, id: u32) {
            self.0.push(format!("close {id}"));
        }
    }

    #[test]
    fn close_menus_closes_all_deepest_first() {
        let mut p = Fake(vec![], 0);
        let a = p
            .open(PopupKind::Menu, 0, (0., 0., 1., 1.), (10., 10.))
            .unwrap();
        p.show(a);
        let b = p
            .open(PopupKind::Menu, a, (0., 0., 1., 1.), (10., 10.))
            .unwrap();
        p.show(b);
        let mut open = vec![a, b];
        close_menus(&mut p, &mut open);
        assert!(open.is_empty());
        assert_eq!(&p.0[4..], ["close 2", "close 1"]);
    }
}
